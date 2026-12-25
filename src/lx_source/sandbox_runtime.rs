//! In-WebView LX sandbox runtime.
//!
//! The legacy app executed user LX scripts in a hidden Electron
//! `BrowserWindow`.  The Rust port executes them inside a hidden sandboxed
//! `iframe` (`sandbox="allow-scripts"`, never `allow-same-origin`) in the
//! single Dioxus WebView.  This module owns the JS bridge document and the
//! Rust-side request/response state machine, independent of the DOM; the
//! shell evaluates [`sandbox_bootstrap_script`] and forwards the
//! `postMessage` payloads to [`SandboxRuntime::handle_message`].

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::lx_source::bridge::{
    LxBridgeError, LxMusicUrlRequest, LxSandboxHost, normalize_music_url_result,
};
use crate::lx_source::library::{LxSourceLibrary, LxSourceUpdateAlert};
use crate::model::song::AudioQuality;

pub const SANDBOX_FRAME_ID: &str = "sollin-lx-sandbox";
/// Timeout after which a pending script request fails instead of hanging.
pub const REQUEST_TIMEOUT_MS: u64 = 15_000;

/// Status of one in-flight RPC call to the sandbox.
#[derive(Clone, Debug, PartialEq)]
pub enum PendingRequestState {
    /// Request was queued for the sandbox; not yet dispatched.
    Queued,
    /// Request was dispatched and awaits the script's response.
    Waiting { sent_at_ms: u64 },
    /// Response arrived.
    Completed { result: Value },
    /// Request failed (script error, invalid result or timeout).
    Failed { message: String },
}

#[derive(Clone, Debug)]
struct PendingRequest {
    state: PendingRequestState,
    failure: Option<LxBridgeError>,
    source_id: Option<String>,
    quality: AudioQuality,
}

/// Events emitted by the sandbox runtime for the shell to act on.
#[derive(Clone, Debug, PartialEq)]
pub enum SandboxEvent {
    /// The sandbox iframe finished loading and reported `inited`.
    Initialized { sources: Value },
    /// An update alert message arrived from the script.
    UpdateAlert(LxSourceUpdateAlert),
    /// A request completed with a normalized `(url, quality)`.
    Resolved { request_key: String },
    /// A request failed.
    Failed {
        request_key: String,
        message: String,
    },
}

/// Sandbox lifecycle/script identity.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SandboxPhase {
    /// No sandbox document has been created.
    Detached,
    /// The sandbox iframe was created and is loading the script.
    Loading { source_id: Option<String> },
    /// Handshake complete (`inited` received) and requests may be sent.
    Ready { source_id: Option<String> },
    /// The script reported an init error; requests fail until reload.
    ScriptError { message: String },
}

impl SandboxPhase {
    pub fn is_ready(&self) -> bool {
        matches!(self, Self::Ready { .. })
    }

    pub fn source_id(&self) -> Option<&str> {
        match self {
            Self::Loading { source_id } | Self::Ready { source_id } => source_id.as_deref(),
            Self::Detached | Self::ScriptError { .. } => None,
        }
    }
}

/// Runtime that drives the sandbox iframe.  It owns request IDs and the
/// handshake state; JS messages are fed in by the host.
#[derive(Clone, Debug)]
pub struct SandboxRuntime {
    phase: SandboxPhase,
    next_request_id: u64,
    pending: HashMap<String, PendingRequest>,
    last_error: Option<String>,
    loaded_script: Option<String>,
}

impl Default for SandboxRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl SandboxRuntime {
    pub fn new() -> Self {
        Self {
            phase: SandboxPhase::Detached,
            next_request_id: 1,
            pending: HashMap::new(),
            last_error: None,
            loaded_script: None,
        }
    }

    pub fn phase(&self) -> &SandboxPhase {
        &self.phase
    }

    pub fn is_ready(&self) -> bool {
        self.phase.is_ready()
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    pub fn pending_count(&self) -> usize {
        self.pending
            .values()
            .filter(|pending| {
                matches!(
                    &pending.state,
                    PendingRequestState::Queued | PendingRequestState::Waiting { .. }
                )
            })
            .count()
    }

    /// Mark the sandbox document as loading for `source_id`, returning the
    /// iframe bootstrap script to evaluate in the host document.  Loading a
    /// new script cancels every pending request.
    pub fn load_script(&mut self, source_id: Option<String>, script: &str) -> String {
        self.fail_all_pending(LxBridgeError::Cancelled(
            "LX 音源已切换，请求已取消".to_owned(),
        ));
        let bootstrap = sandbox_bootstrap_script(source_id.as_deref(), script);
        self.phase = SandboxPhase::Loading { source_id };
        self.last_error = None;
        self.loaded_script = Some(script.to_owned());
        bootstrap
    }

    /// Destroy the iframe and fail every pending request.  Returns the JS
    /// cleanup snippet to evaluate in the host document.
    pub fn destroy(&mut self) -> String {
        self.fail_all_pending(LxBridgeError::Cancelled("LX 音源运行时已关闭".to_owned()));
        self.phase = SandboxPhase::Detached;
        self.loaded_script = None;
        sandbox_destroy_script()
    }

    /// Handle one `postMessage` payload from the sandbox iframe.  Unknown or
    /// malformed messages are ignored without error.
    pub fn handle_message(&mut self, message: &Value) -> Option<SandboxEvent> {
        if message.get("channel").and_then(Value::as_str) != Some("lx-source") {
            return None;
        }
        if matches!(
            &self.phase,
            SandboxPhase::Detached | SandboxPhase::ScriptError { .. }
        ) {
            return None;
        }
        if let (Some(message_source_id), Some(active_source_id)) = (
            message.get("sourceId").and_then(Value::as_str),
            self.phase.source_id(),
        ) && message_source_id != active_source_id
        {
            return None;
        }
        let kind = message.get("type").and_then(Value::as_str)?;
        match kind {
            "inited" => {
                let sources = message.get("data").cloned().unwrap_or(Value::Null);
                let source_id = self.phase.source_id().map(str::to_owned);
                self.phase = SandboxPhase::Ready { source_id };
                self.last_error = None;
                Some(SandboxEvent::Initialized { sources })
            }
            "init-error" => {
                let text = message
                    .get("error")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .unwrap_or_else(|| "LX 音源脚本初始化失败".to_owned());
                self.last_error = Some(text.clone());
                self.phase = SandboxPhase::ScriptError {
                    message: text.clone(),
                };
                self.fail_all_pending(LxBridgeError::ScriptError(text));
                None
            }
            "update-alert" => {
                let fallback_source = self.phase.source_id().map(str::to_owned);
                let alert = crate::lx_source::bridge::LxBridge::parse_update_alert(
                    message,
                    fallback_source.as_deref(),
                )?;
                Some(SandboxEvent::UpdateAlert(alert))
            }
            "response" => {
                let request_id = message.get("requestId").and_then(Value::as_str)?.to_owned();
                let pending = self.pending.get_mut(&request_id)?;
                if !matches!(&pending.state, PendingRequestState::Waiting { .. }) {
                    return None;
                }
                if let Some(error) = message.get("error").and_then(Value::as_str) {
                    pending.state = PendingRequestState::Failed {
                        message: error.to_owned(),
                    };
                    pending.failure = Some(LxBridgeError::ScriptError(error.to_owned()));
                    self.last_error = Some(error.to_owned());
                    return Some(SandboxEvent::Failed {
                        request_key: request_id,
                        message: error.to_owned(),
                    });
                }
                let result = message.get("result").cloned().unwrap_or(Value::Null);
                if normalize_music_url_result(&result, pending.quality.clone()).is_none() {
                    let error = "LX 音源未返回有效播放链接".to_owned();
                    pending.state = PendingRequestState::Failed {
                        message: error.clone(),
                    };
                    pending.failure = Some(LxBridgeError::InvalidResult);
                    self.last_error = Some(error.clone());
                    return Some(SandboxEvent::Failed {
                        request_key: request_id,
                        message: error,
                    });
                }
                pending.state = PendingRequestState::Completed { result };
                self.last_error = None;
                Some(SandboxEvent::Resolved {
                    request_key: request_id,
                })
            }
            _ => None,
        }
    }

    /// Queue a `musicUrl` request.  Returns `(request_id, js dispatch snippet)`.
    /// When the sandbox is not ready the request is recorded as failed and no
    /// snippet is returned.
    pub fn request_music_url(
        &mut self,
        request: &LxMusicUrlRequest,
        now_ms: u64,
    ) -> Result<(String, String), LxBridgeError> {
        if let SandboxPhase::ScriptError { message } = &self.phase {
            return Err(LxBridgeError::ScriptError(message.clone()));
        }
        if !self.is_ready() {
            return Err(LxBridgeError::ScriptNotLoaded);
        }
        let id = format!("lx-req-{}", self.next_request_id);
        self.next_request_id += 1;
        let state = PendingRequestState::Waiting { sent_at_ms: now_ms };
        self.pending.insert(
            id.clone(),
            PendingRequest {
                state,
                failure: None,
                source_id: request.source_id.clone(),
                quality: request.info.quality.clone(),
            },
        );
        let payload = serde_json::to_value(request).unwrap_or(Value::Null);
        let snippet = sandbox_dispatch_script(&id, &payload);
        Ok((id, snippet))
    }

    /// Look up the final state of a request.
    pub fn request_state(&self, request_id: &str) -> Option<&PendingRequestState> {
        self.pending.get(request_id).map(|item| &item.state)
    }

    /// Return the normalized `(url, quality)` for a completed request.
    pub fn resolved_url(&self, request_id: &str) -> Option<(String, AudioQuality)> {
        match &self.request_state(request_id)? {
            PendingRequestState::Completed { result } => {
                let pending = self.pending.get(request_id)?;
                normalize_music_url_result(result, pending.quality.clone())
            }
            _ => None,
        }
    }

    pub fn pending_source_id(&self, request_id: &str) -> Option<&str> {
        self.pending
            .get(request_id)
            .and_then(|pending| pending.source_id.as_deref())
    }

    /// Fail requests that have been waiting past [`REQUEST_TIMEOUT_MS`].
    pub fn expire_timed_out(&mut self, now_ms: u64) -> Vec<String> {
        let mut expired = Vec::new();
        for (id, pending) in &mut self.pending {
            if let PendingRequestState::Waiting { sent_at_ms } = pending.state
                && now_ms.saturating_sub(sent_at_ms) >= REQUEST_TIMEOUT_MS
            {
                let message = "LX 音源请求超时".to_owned();
                pending.state = PendingRequestState::Failed {
                    message: message.clone(),
                };
                pending.failure = Some(LxBridgeError::RequestTimeout);
                self.last_error = Some(message);
                expired.push(id.clone());
            }
        }
        expired
    }

    fn fail_all_pending(&mut self, failure: LxBridgeError) {
        for pending in self.pending.values_mut() {
            if matches!(
                &pending.state,
                PendingRequestState::Queued | PendingRequestState::Waiting { .. }
            ) {
                pending.state = PendingRequestState::Failed {
                    message: failure.to_string(),
                };
                pending.failure = Some(failure.clone());
            }
        }
    }

    /// Build the payload that will be posted to the sandbox for a request.
    pub fn sandbox_messages(&self) -> Vec<Value> {
        self.pending
            .iter()
            .filter_map(|(id, pending)| match &pending.state {
                PendingRequestState::Waiting { .. } => Some(json!({
                    "channel": "lx-source-host",
                    "requestId": id,
                    "sourceId": pending.source_id,
                })),
                _ => None,
            })
            .collect()
    }
}

/// Host-side JS bootstrap that creates the hidden sandbox iframe, forwards
/// `postMessage` handshake/response/alert messages to a sink callback and
/// exposes `window.__sollinLxSandbox` for dispatching requests.  The script
/// never runs in the host origin: the iframe has `sandbox="allow-scripts"`
/// and no `allow-same-origin`, so it cannot read host storage or DOM.
pub fn sandbox_bootstrap_script(source_id: Option<&str>, script: &str) -> String {
    let document = sandbox_document_with_prelude(script);
    let encoded = js_string_literal(&document);
    let source = js_string_literal(source_id.unwrap_or_default());
    format!(
        r#"(function() {{
  const previous = window.__sollinLxSandbox;
  if (previous) previous.destroy();
  const previousFrame = document.getElementById("{frame}");
  if (previousFrame) previousFrame.remove();
  const frame = document.createElement('iframe');
  frame.id = "{frame}";
  frame.setAttribute('sandbox', 'allow-scripts');
  frame.setAttribute('aria-hidden', 'true');
  frame.style.display = 'none';
  frame.srcdoc = {document};
  const sink = (window.__sollinLxSink = window.__sollinLxSink || ((message) => {{
    if (window.__sollinLxSend) window.__sollinLxSend(message);
  }}));
  const onMessage = (event) => {{
    if (event.source !== frame.contentWindow) return;
    const data = event.data;
    if (!data || data.channel !== 'lx-source') return;
    sink(Object.assign({{}}, data, {{ sourceId: {source} || null }}));
  }};
  window.addEventListener('message', onMessage);
  window.__sollinLxSandbox = {{
    frame,
    sourceId: {source} || null,
    destroy() {{
      window.removeEventListener('message', onMessage);
      frame.remove();
      delete window.__sollinLxSandbox;
    }},
    dispatch(requestId, payload) {{
      frame.contentWindow.postMessage({{
        channel: 'lx-source-host',
        action: 'musicUrl',
        requestId,
        source: payload && payload.source,
        info: payload && payload.info ? payload.info : payload,
      }}, '*');
    }},
    inited(data) {{
      sink({{ channel: 'lx-source', type: 'inited', data: data || null }});
    }},
    reportError(message) {{
      sink({{ channel: 'lx-source', type: 'init-error', error: String(message || '') }});
    }},
  }};
}})();"#,
        frame = SANDBOX_FRAME_ID,
        document = encoded,
        source = source,
    )
}

/// Host-side JS to dispatch one queued `musicUrl` request to the sandbox.
pub fn sandbox_dispatch_script(request_id: &str, request_payload: &Value) -> String {
    let payload = serde_json::to_string(request_payload).unwrap_or_else(|_| "null".to_owned());
    format!(
        "window.__sollinLxSandbox && window.__sollinLxSandbox.dispatch({}, {});",
        js_string_literal(request_id),
        payload
    )
}

/// Host-side JS to tear the iframe down.
pub fn sandbox_destroy_script() -> String {
    "window.__sollinLxSandbox && window.__sollinLxSandbox.destroy();".to_owned()
}

/// In-sandbox bootstrap injected before the user script.  Exposes `lx`,
/// `lx.on`, `lx.send` and `lx.request` to scripts that use the LX contract.
pub fn script_prelude() -> &'static str {
    r#"(function () {
  const EVENT_NAMES = { request: 'request', inited: 'inited', updateAlert: 'updateAlert' };
  const post = (message) => {
    try { parent.postMessage(message, '*'); } catch (_) {}
  };
  let requestHandler = null;
  let initReported = false;
  const lx = {
    EVENT_NAMES,
    currentScriptInfo: window.__lxScriptInfo || {},
    version: '2.0.0',
    env: 'desktop',
    on(name, handler) {
      if (name !== EVENT_NAMES.request) return Promise.reject(new Error(`Unsupported event: ${name}`));
      requestHandler = handler;
      return Promise.resolve();
    },
    send(name, data) {
      if (name === EVENT_NAMES.inited) {
        if (initReported) return Promise.reject(new Error('Script is inited'));
        initReported = true;
        window.__lxInitReported = true;
        post({ channel: 'lx-source', type: 'inited', data: data || null });
      } else if (name === EVENT_NAMES.updateAlert) {
        post(Object.assign({ channel: 'lx-source', type: 'update-alert' }, data || {}));
      } else {
        return Promise.reject(new Error(`Unsupported event: ${name}`));
      }
      return Promise.resolve();
    },
    request: (url, options, callback) => {
      const timeoutMs = typeof options?.timeout === 'number' && options.timeout > 0 ? options.timeout : 20000;
      const controller = new AbortController();
      let cancelled = false;
      let timedOut = false;
      const timer = setTimeout(() => {
        timedOut = true;
        controller.abort();
      }, timeoutMs);
      let body = options?.body;
      const headers = { ...(options?.headers || {}) };
      if (options?.form && !headers['content-type'] && !headers['Content-Type']) {
        headers['content-type'] = 'application/x-www-form-urlencoded;charset=UTF-8';
        body = typeof options.form === 'string'
          ? options.form
          : new URLSearchParams(Object.entries(options.form).map(([key, value]) => [key, value == null ? '' : String(value)])).toString();
      } else if (options?.formData && body == null) {
        body = options.formData;
      }
      const requestOptions = { ...(options || {}) };
      delete requestOptions.timeout;
      delete requestOptions.follow_max;
      delete requestOptions.form;
      delete requestOptions.formData;
      try {
        fetch(url, { ...requestOptions, headers, body, signal: controller.signal })
          .then(async (response) => {
            const text = await response.text();
            const parsed = (() => { try { return JSON.parse(text); } catch (_) { return text; } })();
            const raw = new Uint8Array(new TextEncoder().encode(text));
            return {
              statusCode: response.status,
              statusMessage: response.statusText,
              headers: Object.fromEntries(response.headers.entries()),
              bytes: raw.byteLength,
              raw,
              body: parsed,
            };
          })
          .then((response) => {
            if (!cancelled && typeof callback === 'function') callback.call(lx, null, response, response.body);
          }, (error) => {
            if (!cancelled && typeof callback === 'function') {
              const requestError = timedOut ? new Error(`Request timeout after ${timeoutMs}ms`) : error;
              callback.call(lx, requestError, null, null);
            }
          })
          .finally(() => clearTimeout(timer));
      } catch (error) {
        clearTimeout(timer);
        if (typeof callback === 'function') callback.call(lx, error, null, null);
      }
      return () => {
        cancelled = true;
        clearTimeout(timer);
        controller.abort();
      };
    },
    utils: {},
  };
  window.lx = lx;
  window.__lxHandlers = {
    musicUrl(info) {
      return new Promise((resolve, reject) => {
        if (typeof requestHandler !== 'function') {
          reject(new Error('Request event is not defined'));
          return;
        }
        try {
          const result = requestHandler({ source: info.source, action: 'musicUrl', info: info.info || info });
          Promise.resolve(result).then(resolve, reject);
        } catch (error) {
          reject(error);
        }
      });
    },
  };
})();"#
}

/// Serialize a Rust string into a JS string literal.
pub fn js_string_literal(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

/// Build the full sandbox document with the prelude + script and post the
/// response channel to the parent.
pub fn sandbox_document_with_prelude(script: &str) -> String {
    let escaped = script
        .replace("</script", "<\\/script")
        .replace("<!--", "<\\!--");
    let prelude = script_prelude();
    let mut script_info = serde_json::to_value(
        crate::lx_source::bridge::parse_script_info(script).unwrap_or_default(),
    )
    .unwrap_or_else(|_| json!({}));
    if let Value::Object(info) = &mut script_info {
        info.insert("rawScript".to_owned(), Value::String(script.to_owned()));
    }
    let script_info = serde_json::to_string(&script_info)
        .unwrap_or_else(|_| "{}".to_owned())
        .replace("</script", "<\\/script")
        .replace("<!--", "<\\!--");
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>LX Sandbox</title></head><body><script>\n\
         window.__lxScriptInfo = {script_info};\n\
         window.addEventListener('error', function(event) {{ if (!window.__lxInitReported) parent.postMessage({{ channel: 'lx-source', type: 'init-error', error: String(event.message || '') }}, '*'); }});\n\
         window.addEventListener('unhandledrejection', function(event) {{ if (!window.__lxInitReported) parent.postMessage({{ channel: 'lx-source', type: 'init-error', error: String(event.reason && event.reason.message || event.reason || '') }}, '*'); }});\n\
         window.addEventListener('message', async function(event) {{\n\
           const data = event.data;\n\
           if (!data || data.channel !== 'lx-source-host' || data.action !== 'musicUrl') return;\n\
           try {{\n\
             const result = await window.__lxHandlers.musicUrl({{ source: data.source || null, info: data.info }});\n\
             parent.postMessage({{ channel: 'lx-source', type: 'response', requestId: data.requestId, result }}, '*');\n\
           }} catch (error) {{\n\
             parent.postMessage({{ channel: 'lx-source', type: 'response', requestId: data.requestId, error: String(error && error.message || error) }}, '*');\n\
           }}\n\
         }});\n\
         {prelude}\n\
         {script}\n\
         </script></body></html>",
        prelude = prelude,
        script_info = script_info,
        script = escaped,
    )
}

/// Map a timestamp in milliseconds for request deadlines.
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

/// Implement [`LxSandboxHost`] synchronously over a completed runtime state;
/// used by tests and by synchronous orchestration paths.
pub struct ReadySandboxHost<'a> {
    runtime: &'a SandboxRuntime,
    request_id: String,
}

impl<'a> ReadySandboxHost<'a> {
    pub fn new(runtime: &'a SandboxRuntime, request_id: impl Into<String>) -> Self {
        Self {
            runtime,
            request_id: request_id.into(),
        }
    }
}

impl LxSandboxHost for ReadySandboxHost<'_> {
    fn is_ready(&self) -> bool {
        self.runtime.is_ready()
    }

    fn request_music_url(&mut self, _request: &LxMusicUrlRequest) -> Result<Value, LxBridgeError> {
        match self.runtime.pending.get(&self.request_id) {
            Some(PendingRequest {
                state: PendingRequestState::Completed { result },
                ..
            }) => Ok(result.clone()),
            Some(PendingRequest {
                state: PendingRequestState::Failed { message },
                failure,
                ..
            }) => Err(failure
                .clone()
                .unwrap_or_else(|| LxBridgeError::ScriptError(message.clone()))),
            _ => Err(LxBridgeError::Unavailable),
        }
    }
}

/// Delivery abstraction so the shell can `eval` scripts on desktop/web without
/// this module depending on the renderer.
pub trait SandboxJsSink {
    fn eval(&mut self, script: &str);
}

/// Recorded evaluator for tests and for hosts without a JS runtime.
#[derive(Clone, Debug, Default)]
pub struct RecordingJsSink {
    pub scripts: Vec<String>,
}

impl SandboxJsSink for RecordingJsSink {
    fn eval(&mut self, script: &str) {
        self.scripts.push(script.to_owned());
    }
}

/// High-level controller that connects [`LxSourceLibrary`], the sandbox
/// runtime, the bridge and the JS sink.  The shell constructs it, calls
/// [`SandboxController::sync_active_source`] at startup and after every
/// source change, and forwards messages/timing from the DOM.
#[derive(Clone, Debug)]
pub struct SandboxController {
    pub runtime: SandboxRuntime,
    bridge: crate::lx_source::bridge::LxBridge,
    last_synced_source_id: Option<String>,
}

impl Default for SandboxController {
    fn default() -> Self {
        Self::new()
    }
}

impl SandboxController {
    pub fn new() -> Self {
        Self {
            runtime: SandboxRuntime::new(),
            bridge: crate::lx_source::bridge::LxBridge::new(),
            last_synced_source_id: None,
        }
    }

    /// Ensure the sandbox executes the library's active script.  Returns the
    /// JS the host must evaluate when a (re)load or teardown is needed.
    pub fn sync_active_source(
        &mut self,
        library: &LxSourceLibrary,
        sink: &mut dyn SandboxJsSink,
    ) -> bool {
        let active = library.active_source_id().map(str::to_owned);
        let active_source = active
            .as_deref()
            .and_then(|id| library.sources().iter().find(|source| source.id == id));
        let script = active_source.and_then(read_source_script);
        match (active.clone(), script) {
            (Some(id), Some(script)) => {
                if self.last_synced_source_id.as_deref() != Some(id.as_str())
                    || matches!(self.runtime.phase(), SandboxPhase::Detached)
                    || self.runtime.loaded_script.as_deref() != Some(script.as_str())
                {
                    let js = self.runtime.load_script(Some(id.clone()), &script);
                    sink.eval(&js);
                    self.last_synced_source_id = Some(id);
                    return true;
                }
                false
            }
            _ => {
                if !matches!(self.runtime.phase(), SandboxPhase::Detached) {
                    let js = self.runtime.destroy();
                    sink.eval(&js);
                    self.last_synced_source_id = None;
                    return true;
                }
                false
            }
        }
    }

    pub fn clear(&mut self, sink: &mut dyn SandboxJsSink) {
        let js = self.runtime.destroy();
        sink.eval(&js);
        self.last_synced_source_id = None;
    }

    /// Forward one sandbox message; update alerts go to the library, responses
    /// resolve pending requests and initialization updates the runtime phase.
    pub fn handle_message(
        &mut self,
        message: &Value,
        library: &mut LxSourceLibrary,
    ) -> Option<SandboxEvent> {
        let event = self.runtime.handle_message(message);
        if let Some(SandboxEvent::UpdateAlert(alert)) = &event {
            library.receive_update_alert(alert.clone());
        }
        event
    }

    /// Queue a `musicUrl` request and emit the dispatch JS through the sink.
    pub fn request_music_url(
        &mut self,
        request: &LxMusicUrlRequest,
        now: u64,
        sink: &mut dyn SandboxJsSink,
    ) -> Result<String, LxBridgeError> {
        let (request_id, snippet) = self.runtime.request_music_url(request, now)?;
        sink.eval(&snippet);
        Ok(request_id)
    }

    /// Resolve a queued request through the bridge once its response arrived.
    pub fn resolved_result(&mut self, request_id: &str) -> Option<(String, AudioQuality)> {
        self.runtime.resolved_url(request_id)
    }

    pub fn bridge(&self) -> &crate::lx_source::bridge::LxBridge {
        &self.bridge
    }

    pub fn bridge_mut(&mut self) -> &mut crate::lx_source::bridge::LxBridge {
        &mut self.bridge
    }
}

fn read_source_script(source: &crate::lx_source::library::LxManagedSource) -> Option<String> {
    if let Some(raw) = source
        .raw_script
        .as_deref()
        .filter(|raw| !raw.trim().is_empty())
    {
        return Some(raw.to_owned());
    }
    let path = source.path.trim();
    if path.is_empty() || path.starts_with("http://") || path.starts_with("https://") {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lx_source::library::LxManagedSource;
    use crate::lx_source::library::LxSourceScriptInfo;
    use crate::model::song::Song;

    fn song() -> Song {
        serde_json::from_value(json!({
            "id": "123", "name": "Song", "artist": "Artist", "album": "Album",
            "duration": 215.0, "platform": "netease"
        }))
        .unwrap()
    }

    fn request() -> LxMusicUrlRequest {
        LxMusicUrlRequest::music_url(&song(), AudioQuality::K320, Some("src-1".to_owned())).unwrap()
    }

    fn script_info(name: &str) -> LxSourceScriptInfo {
        LxSourceScriptInfo {
            name: name.to_owned(),
            description: String::new(),
            author: String::new(),
            homepage: String::new(),
            version: "1.0.0".to_owned(),
        }
    }

    #[test]
    fn load_script_builds_sandboxed_iframe_bootstrap_and_destroys_previous() {
        let script = include_str!("../../tests/fixtures/lx-source-runtime.js");
        let mut runtime = SandboxRuntime::new();
        let js = runtime.load_script(Some("s1".to_owned()), script);
        assert_eq!(
            runtime.phase(),
            &SandboxPhase::Loading {
                source_id: Some("s1".to_owned())
            }
        );
        assert!(js.contains("sollin-lx-sandbox"));
        assert!(js.contains("sandbox', 'allow-scripts'"));
        assert!(!js.contains("allow-same-origin"));
        assert!(js.contains("srcdoc"));
        assert!(js.contains("window.lx = lx;"));
        assert!(js.contains("lx-source-host"));
        assert!(js.contains("lx-source-runtime-fixture"));
        assert!(runtime.request_music_url(&request(), 1).is_err());
        let destroy = runtime.destroy();
        assert!(destroy.contains("__sollinLxSandbox"));
        assert_eq!(runtime.phase(), &SandboxPhase::Detached);
    }

    #[test]
    fn handshake_initialization_unlocks_requests_and_dispatch_script_is_emitted() {
        let mut runtime = SandboxRuntime::new();
        runtime.load_script(Some("s1".to_owned()), "script");
        assert_eq!(
            runtime.handle_message(&json!({"channel": "lx-source", "type": "inited", "data": {"wy": {"actions": ["musicUrl"]}}})),
            Some(SandboxEvent::Initialized {
                sources: json!({"wy": {"actions": ["musicUrl"]}})
            })
        );
        assert!(runtime.is_ready());
        let (request_id, snippet) = runtime.request_music_url(&request(), 1_000).unwrap();
        assert_eq!(request_id, "lx-req-1");
        assert!(snippet.contains("__sollinLxSandbox.dispatch"));
        assert!(snippet.contains("lx-req-1"));
        assert!(matches!(
            runtime.request_state(&request_id),
            Some(PendingRequestState::Waiting { sent_at_ms: 1_000 })
        ));
        assert_eq!(runtime.sandbox_messages().len(), 1);
    }

    #[test]
    fn response_is_normalized_and_reported_through_events() {
        let mut runtime = SandboxRuntime::new();
        runtime.load_script(Some("s1".to_owned()), "script");
        runtime.handle_message(&json!({"channel": "lx-source", "type": "inited"}));
        let (request_id, _) = runtime.request_music_url(&request(), 1_000).unwrap();
        let event = runtime.handle_message(&json!({
            "channel": "lx-source",
            "type": "response",
            "requestId": request_id,
            "result": {"data": {"url": "https://example.test/song.mp3", "type": "flac"}}
        }));
        assert_eq!(
            event,
            Some(SandboxEvent::Resolved {
                request_key: "lx-req-1".to_owned()
            })
        );
        assert_eq!(
            runtime.resolved_url("lx-req-1"),
            Some((
                "https://example.test/song.mp3".to_owned(),
                AudioQuality::Flac
            ))
        );
        let mut host = ReadySandboxHost::new(&runtime, "lx-req-1");
        assert!(host.request_music_url(&request()).is_ok());
        assert_eq!(runtime.pending_count(), 0);
        assert_eq!(
            runtime.handle_message(&json!({
                "channel": "lx-source",
                "type": "response",
                "requestId": "lx-req-1",
                "error": "late duplicate"
            })),
            None
        );
        assert_eq!(
            runtime.resolved_url("lx-req-1"),
            Some((
                "https://example.test/song.mp3".to_owned(),
                AudioQuality::Flac
            ))
        );
    }

    #[test]
    fn script_error_and_invalid_result_fail_requests_without_faking_urls() {
        let mut runtime = SandboxRuntime::new();
        runtime.load_script(Some("s1".to_owned()), "script");
        runtime.handle_message(&json!({"channel": "lx-source", "type": "inited"}));
        let (request_id, _) = runtime.request_music_url(&request(), 1_000).unwrap();
        let event = runtime.handle_message(&json!({
            "channel": "lx-source",
            "type": "response",
            "requestId": request_id,
            "result": {"data": {"url": "ftp://bad", "type": "320k"}}
        }));
        assert!(matches!(event, Some(SandboxEvent::Failed { .. })));
        assert!(runtime.resolved_url("lx-req-1").is_none());
        assert!(runtime.last_error().is_some());

        let (second, _) = runtime.request_music_url(&request(), 2_000).unwrap();
        let event = runtime.handle_message(&json!({
            "channel": "lx-source",
            "type": "response",
            "requestId": second,
            "error": "source failed"
        }));
        assert_eq!(
            event,
            Some(SandboxEvent::Failed {
                request_key: "lx-req-2".to_owned(),
                message: "source failed".to_owned()
            })
        );
        let mut host = ReadySandboxHost::new(&runtime, "lx-req-2");
        assert_eq!(
            host.request_music_url(&request()),
            Err(LxBridgeError::ScriptError("source failed".to_owned()))
        );
    }

    #[test]
    fn init_error_blocks_requests_and_loading_another_script_recovers() {
        let mut runtime = SandboxRuntime::new();
        runtime.load_script(Some("s1".to_owned()), "script");
        runtime.handle_message(&json!({
            "channel": "lx-source",
            "type": "init-error",
            "error": "boom"
        }));
        assert_eq!(
            runtime.phase(),
            &SandboxPhase::ScriptError {
                message: "boom".to_owned()
            }
        );
        assert!(matches!(
            runtime.request_music_url(&request(), 1),
            Err(LxBridgeError::ScriptError(_))
        ));
        runtime.load_script(Some("s2".to_owned()), "script2");
        runtime.handle_message(&json!({"channel": "lx-source", "type": "inited"}));
        assert!(runtime.is_ready());
    }

    #[test]
    fn timed_out_requests_fail_and_switching_source_cancels_inflight() {
        let mut runtime = SandboxRuntime::new();
        runtime.load_script(Some("s1".to_owned()), "script");
        runtime.handle_message(&json!({"channel": "lx-source", "type": "inited"}));
        let (request_id, _) = runtime.request_music_url(&request(), 1_000).unwrap();
        assert!(
            runtime
                .expire_timed_out(1_000 + REQUEST_TIMEOUT_MS - 1)
                .is_empty()
        );
        let expired = runtime.expire_timed_out(1_000 + REQUEST_TIMEOUT_MS);
        assert_eq!(expired, vec![request_id]);
        assert!(matches!(
            runtime.request_state("lx-req-1"),
            Some(PendingRequestState::Failed { .. })
        ));
        assert_eq!(runtime.pending_count(), 0);
        let mut timeout_host = ReadySandboxHost::new(&runtime, "lx-req-1");
        assert_eq!(
            timeout_host.request_music_url(&request()),
            Err(LxBridgeError::RequestTimeout)
        );
        assert_eq!(
            runtime.handle_message(&json!({
                "channel": "lx-source",
                "type": "response",
                "requestId": "lx-req-1",
                "result": {"url": "https://example.test/late.mp3"}
            })),
            None
        );
        assert!(runtime.resolved_url("lx-req-1").is_none());

        let (second, _) = runtime.request_music_url(&request(), 40_000).unwrap();
        runtime.load_script(Some("s2".to_owned()), "script2");
        assert!(matches!(
            runtime.request_state(&second),
            Some(PendingRequestState::Failed { .. })
        ));
        assert_eq!(runtime.pending_count(), 0);
    }

    #[test]
    fn reimporting_an_active_source_reloads_changed_script_content() {
        let mut library = LxSourceLibrary::new();
        library
            .add_source(LxManagedSource::new_url(
                "source",
                "https://example.test/source.js",
                "/imports/source.js",
                script_info("source"),
                1,
                "old script",
            ))
            .unwrap();
        let mut controller = SandboxController::new();
        let mut sink = RecordingJsSink::default();
        assert!(controller.sync_active_source(&library, &mut sink));
        assert!(!controller.sync_active_source(&library, &mut sink));

        library
            .import_source(LxManagedSource::new_url(
                "replacement",
                "https://example.test/source.js",
                "/imports/source.js",
                script_info("updated source"),
                2,
                "new script",
            ))
            .unwrap();
        assert!(controller.sync_active_source(&library, &mut sink));
        assert_eq!(sink.scripts.len(), 2);
        assert!(sink.scripts[1].contains("new script"));
        assert!(matches!(
            controller.runtime.phase(),
            SandboxPhase::Loading { source_id: Some(id) } if id == "source"
        ));
    }

    #[test]
    fn restored_url_source_starts_from_persisted_raw_script() {
        let mut library = LxSourceLibrary::new();
        library
            .add_source(LxManagedSource::new_url(
                "restored",
                "https://example.test/fixture.js",
                "/missing/import/fixture.js",
                script_info("Fixture"),
                1,
                include_str!("../../tests/fixtures/lx-source-runtime.js"),
            ))
            .unwrap();
        let persisted = library.to_persisted();
        let restored = LxSourceLibrary::from_persisted(&persisted);
        let mut controller = SandboxController::new();
        let mut sink = RecordingJsSink::default();

        assert!(controller.sync_active_source(&restored, &mut sink));
        assert!(sink.scripts[0].contains("lx-source-runtime-fixture"));
        assert!(sink.scripts[0].contains("window.lx = lx;"));
    }

    #[test]
    fn update_alert_messages_are_parsed_and_forwarded_to_library() {
        let mut runtime = SandboxRuntime::new();
        runtime.load_script(Some("s1".to_owned()), "script");
        runtime.handle_message(&json!({"channel": "lx-source", "type": "inited"}));
        let event = runtime
            .handle_message(&json!({
                "channel": "lx-source",
                "type": "update-alert",
                "log": "new version available",
                "version": "2.0.0",
                "updateUrl": "https://example.test/source.js"
            }))
            .unwrap();
        match event {
            SandboxEvent::UpdateAlert(alert) => {
                assert_eq!(alert.source_id.as_deref(), Some("s1"));
                assert_eq!(alert.log, "new version available");
                assert_eq!(alert.version, "2.0.0");
            }
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(
            runtime.handle_message(&json!({"channel": "other", "type": "inited"})),
            None
        );
    }

    #[test]
    fn js_string_literal_escapes_script_close_and_quotes() {
        let literal = js_string_literal("a\"b</script>");
        assert!(literal.starts_with('"'));
        assert!(literal.contains("\\\""));
        assert!(literal.contains("</script>"));
        assert_eq!(js_string_literal("plain"), "\"plain\"");
    }

    #[test]
    fn sandbox_document_includes_prelude_and_escapes_closing_tags() {
        let document = sandbox_document_with_prelude(
            "/* @name Test */\nlx.on(lx.EVENT_NAMES.request, info => ({ type: info.info.type, url: 'https://x' }));",
        );
        assert!(document.contains("window.__lxHandlers"));
        assert!(document.contains("lx-source-host"));
        assert!(sandbox_document_with_prelude("x = '</script>'").contains("<\\/script>"));
        assert!(sandbox_document_with_prelude("<!-- comment").contains("<\\!--"));
        assert!(document.contains("statusCode: response.status"));
        assert!(document.contains("Request timeout after"));
        assert!(document.contains("cancelled = true"));
    }

    #[test]
    fn dispatch_preserves_source_and_music_url_info_for_the_lx_callback() {
        let mut runtime = SandboxRuntime::new();
        runtime.load_script(Some("s1".to_owned()), "script");
        runtime.handle_message(&json!({"channel": "lx-source", "type": "inited"}));
        let (_, dispatch) = runtime.request_music_url(&request(), 1_000).unwrap();
        assert!(dispatch.contains("\"source\":\"wy\""));
        assert!(dispatch.contains("\"action\":\"musicUrl\""));
        assert!(dispatch.contains("\"musicInfo\""));
    }

    #[test]
    fn reload_and_destroy_cancel_waiting_requests_and_ignore_late_messages() {
        let mut runtime = SandboxRuntime::new();
        runtime.load_script(Some("s1".to_owned()), "script");
        runtime.handle_message(&json!({"channel": "lx-source", "type": "inited"}));
        let (request_id, _) = runtime.request_music_url(&request(), 1_000).unwrap();

        runtime.load_script(Some("s2".to_owned()), "next script");
        assert!(matches!(
            runtime.request_state(&request_id),
            Some(PendingRequestState::Failed { message }) if message.contains("已切换")
        ));
        assert_eq!(
            runtime.handle_message(&json!({
                "channel": "lx-source",
                "type": "response",
                "requestId": request_id,
                "result": {"url": "https://example.test/stale.mp3"}
            })),
            None
        );
        assert!(!runtime.is_ready());
        let mut cancelled_host = ReadySandboxHost::new(&runtime, &request_id);
        assert_eq!(
            cancelled_host.request_music_url(&request()),
            Err(LxBridgeError::Cancelled(
                "LX 音源已切换，请求已取消".to_owned()
            ))
        );

        runtime.handle_message(&json!({"channel": "lx-source", "type": "inited"}));
        let (destroyed_request, _) = runtime.request_music_url(&request(), 2_000).unwrap();
        runtime.destroy();
        let mut destroyed_host = ReadySandboxHost::new(&runtime, &destroyed_request);
        assert_eq!(
            destroyed_host.request_music_url(&request()),
            Err(LxBridgeError::Cancelled("LX 音源运行时已关闭".to_owned()))
        );
        assert_eq!(runtime.phase(), &SandboxPhase::Detached);
        assert_eq!(
            runtime.handle_message(&json!({
                "channel": "lx-source",
                "type": "inited",
                "data": {}
            })),
            None
        );
        assert_eq!(runtime.phase(), &SandboxPhase::Detached);
    }

    #[test]
    fn controller_syncs_active_source_and_forwards_messages() {
        let mut library = LxSourceLibrary::new();
        let source = LxManagedSource::new_local("src-1", "/tmp/src-1.js", script_info("Test"), 1);
        let mut source = source;
        source.raw_script = Some("lx.on(lx.EVENT_NAMES.request, () => ({}));".to_owned());
        library.add_source(source).unwrap();
        let mut controller = SandboxController::new();
        let mut sink = RecordingJsSink::default();
        assert!(controller.sync_active_source(&library, &mut sink));
        assert_eq!(sink.scripts.len(), 1);
        assert!(!controller.sync_active_source(&library, &mut sink));
        let event = controller.handle_message(
            &json!({"channel": "lx-source", "type": "inited"}),
            &mut library,
        );
        assert!(matches!(event, Some(SandboxEvent::Initialized { .. })));
        let request_id = controller
            .request_music_url(&request(), 1_000, &mut sink)
            .unwrap();
        assert_eq!(sink.scripts.len(), 2);
        assert_eq!(request_id, "lx-req-1");
        let resolved = controller.handle_message(
            &json!({
                "channel": "lx-source",
                "type": "response",
                "requestId": "lx-req-1",
                "result": {"url": "https://example.test/a.mp3", "type": "128k"}
            }),
            &mut library,
        );
        assert!(matches!(resolved, Some(SandboxEvent::Resolved { .. })));
        assert_eq!(
            controller.resolved_result("lx-req-1"),
            Some(("https://example.test/a.mp3".to_owned(), AudioQuality::K128))
        );
        let event = controller
            .handle_message(
                &json!({"channel": "lx-source", "type": "update-alert", "log": "update!", "version": "1.2"}),
                &mut library,
            )
            .unwrap();
        assert!(matches!(event, SandboxEvent::UpdateAlert(_)));
        assert_eq!(library.pending_update_alerts().len(), 1);
        controller.clear(&mut sink);
        assert_eq!(sink.scripts.len(), 3);
        assert_eq!(controller.runtime.phase(), &SandboxPhase::Detached);
    }

    #[test]
    fn controller_teardown_when_library_has_no_active_source() {
        let library = LxSourceLibrary::new();
        let mut controller = SandboxController::new();
        let mut sink = RecordingJsSink::default();
        assert!(!controller.sync_active_source(&library, &mut sink));
        controller
            .runtime
            .load_script(Some("s1".to_owned()), "script");
        assert!(controller.sync_active_source(&library, &mut sink));
        assert_eq!(controller.runtime.phase(), &SandboxPhase::Detached);
        let _ = library.export_backup_state();
    }

    #[test]
    fn ready_sandbox_host_exposes_results_to_bridge() {
        let mut runtime = SandboxRuntime::new();
        runtime.load_script(Some("s1".to_owned()), "script");
        runtime.handle_message(&json!({"channel": "lx-source", "type": "inited"}));
        let (request_id, _) = runtime.request_music_url(&request(), 1_000).unwrap();
        runtime.handle_message(&json!({
            "channel": "lx-source",
            "type": "response",
            "requestId": request_id,
            "result": {"data": {"url": "https://example.test/song.mp3", "type": "320k"}}
        }));
        let mut host = ReadySandboxHost::new(&runtime, "lx-req-1");
        let mut bridge = crate::lx_source::bridge::LxBridge::new();
        let resolved = bridge.resolve_music_url(&mut host, &request()).unwrap();
        assert_eq!(resolved.0, "https://example.test/song.mp3");
    }
}
