//! LX source sandbox bridge contract.
//!
//! The legacy app runs user-supplied LX JS scripts inside a hidden Electron
//! window.  The Rust port keeps the same behavioural boundary but moves script
//! execution into a sandboxed `iframe` inside the single Dioxus WebView, so no
//! second UI event loop is created.  This module owns:
//!
//! * script metadata parsing (`@name`, `@description`, `@version`, ...);
//! * the `musicUrl` request/response payloads forwarded to the sandbox;
//! * URL/quality normalisation of script results;
//! * the sandbox document builder (`sandbox` attribute without
//!   `allow-same-origin`, so script globals and DOM are isolated from the host).
//!
//! Transport/execution is supplied by the host through [`LxSandboxHost`];
//! the bridge never evaluates script text itself.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{AppError, AppResult};
use crate::model::song::{AudioQuality, Song, SongPlatform};

/// RPC action kinds allowed across the sandbox boundary.
pub const ACTION_MUSIC_URL: &str = "musicUrl";

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LxScriptInfo {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub homepage: String,
    #[serde(default)]
    pub version: String,
}

/// Parse LX script metadata from the leading comment block.
///
/// LX scripts declare metadata as `@name`, `@description`, `@version`,
/// `@author`, `@homepage` lines inside a comment block.  A missing `@name`
/// is invalid because the library requires a script name.
pub fn parse_script_info(script: &str) -> AppResult<LxScriptInfo> {
    let mut info = LxScriptInfo::default();
    for line in script.lines().take(200) {
        let line = line.trim();
        let Some(rest) = line
            .strip_prefix("/*")
            .or_else(|| line.strip_prefix("//"))
            .or_else(|| line.strip_prefix('*'))
            .map(str::trim)
        else {
            continue;
        };
        let Some((key, value)) = rest.split_once(char::is_whitespace) else {
            continue;
        };
        let value = value.trim().to_owned();
        match key {
            "@name" => info.name = value,
            "@description" => info.description = value,
            "@author" => info.author = value,
            "@homepage" => info.homepage = value,
            "@version" => info.version = value,
            _ => {}
        }
    }
    if info.name.trim().is_empty() {
        return Err(AppError::Parse("LX 音源脚本缺少 @name 元数据".to_owned()));
    }
    Ok(info)
}

/// Platform mapping between the app model and LX script source codes.
pub fn map_platform_to_lx(platform: &SongPlatform) -> Option<&'static str> {
    match platform {
        SongPlatform::Netease => Some("wy"),
        SongPlatform::Qq => Some("tx"),
        SongPlatform::Kuwo => Some("kw"),
        SongPlatform::Kugou => Some("kg"),
        SongPlatform::Migu => Some("mg"),
        SongPlatform::Local => None,
    }
}

/// Build the `musicInfo` payload passed to the script, matching
/// `buildMusicInfo` in `src/services/lxSource.ts`.
pub fn build_music_info(song: &Song) -> Value {
    let meta = song.lx.as_ref();
    let source = map_platform_to_lx(&song.platform).unwrap_or_default();
    let interval = meta
        .and_then(|meta| meta.interval.clone())
        .unwrap_or_else(|| format_duration(song.duration));
    let types = meta
        .and_then(|meta| meta.types.clone())
        .map(|types| {
            types
                .into_iter()
                .map(|quality| {
                    serde_json::json!({
                        "type": quality.quality,
                        "size": quality.size,
                        "hash": quality.hash,
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let types_map = meta
        .and_then(|meta| meta.quality_details.clone())
        .map(|details| {
            details
                .into_iter()
                .map(|(key, value)| {
                    (
                        key,
                        serde_json::json!({"size": value.size, "hash": value.hash}),
                    )
                })
                .collect::<serde_json::Map<_, _>>()
        })
        .unwrap_or_default();
    serde_json::json!({
        "name": song.name,
        "singer": song.artist,
        "source": source,
        "songmid": meta.and_then(|meta| meta.songmid.clone()).unwrap_or_else(|| song.id.clone()),
        "songId": meta.and_then(|meta| meta.song_id.clone()),
        "interval": interval,
        "albumName": meta.and_then(|meta| meta.album_name.clone()).filter(|value| !value.is_empty()).unwrap_or_else(|| song.album.clone()),
        "albumId": meta.and_then(|meta| meta.album_id.clone()).or_else(|| song.album_id.clone()).unwrap_or_default(),
        "albumMid": meta.and_then(|meta| meta.album_mid.clone()),
        "strMediaMid": meta.and_then(|meta| meta.str_media_mid.clone()),
        "hash": meta.and_then(|meta| meta.hash.clone()),
        "copyrightId": meta.and_then(|meta| meta.copyright_id.clone()),
        "img": meta.and_then(|meta| meta.img.clone()).or_else(|| song.cover.clone()).unwrap_or_default(),
        "lrcUrl": meta.and_then(|meta| meta.lrc_url.clone()),
        "mrcUrl": meta.and_then(|meta| meta.mrc_url.clone()),
        "trcUrl": meta.and_then(|meta| meta.trc_url.clone()),
        "types": types,
        "_types": types_map,
        "typeUrl": {},
    })
}

fn format_duration(seconds: f64) -> String {
    if !seconds.is_finite() || seconds <= 0.0 {
        return "0:00".to_owned();
    }
    let total = seconds.floor() as u64;
    format!("{}:{:02}", total / 60, total % 60)
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LxMusicUrlRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
    pub source: String,
    pub action: String,
    pub info: LxMusicUrlInfo,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LxMusicUrlInfo {
    #[serde(rename = "type")]
    pub quality: AudioQuality,
    pub music_info: Value,
}

impl LxMusicUrlRequest {
    pub fn music_url(
        song: &Song,
        quality: AudioQuality,
        source_id: Option<String>,
    ) -> AppResult<Self> {
        let source = map_platform_to_lx(&song.platform)
            .ok_or_else(|| AppError::InvalidInput("LX_SOURCE_UNSUPPORTED_PLATFORM".to_owned()))?;
        Ok(Self {
            source_id,
            source: source.to_owned(),
            action: ACTION_MUSIC_URL.to_owned(),
            info: LxMusicUrlInfo {
                quality,
                music_info: build_music_info(song),
            },
        })
    }
}

/// Normalise a script response (`{ data: { url, type } }`, `{ url }` or
/// `{ body: { data: {...} } }`) into the resolved URL and quality.  Only
/// `http(s)` URLs are accepted.
pub fn normalize_music_url_result(
    result: &Value,
    fallback_quality: AudioQuality,
) -> Option<(String, AudioQuality)> {
    if let Some(url) = result.as_str() {
        let is_http_url = url
            .get(..7)
            .is_some_and(|scheme| scheme.eq_ignore_ascii_case("http://"))
            || url
                .get(..8)
                .is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"));
        return is_http_url.then(|| (url.to_owned(), fallback_quality));
    }
    let data = result
        .get("data")
        .or_else(|| result.get("body").and_then(|body| body.get("data")))
        .unwrap_or(result);
    let url = data.get("url").and_then(Value::as_str).filter(|url| {
        url.get(..7)
            .is_some_and(|scheme| scheme.eq_ignore_ascii_case("http://"))
            || url
                .get(..8)
                .is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"))
    })?;
    let quality = data
        .get("type")
        .and_then(Value::as_str)
        .and_then(parse_quality)
        .unwrap_or(fallback_quality);
    Some((url.to_owned(), quality))
}

fn parse_quality(value: &str) -> Option<AudioQuality> {
    match value {
        "128k" => Some(AudioQuality::K128),
        "320k" => Some(AudioQuality::K320),
        "flac" => Some(AudioQuality::Flac),
        "flac24bit" => Some(AudioQuality::Flac24Bit),
        "hires" => Some(AudioQuality::Hires),
        "atmos" => Some(AudioQuality::Atmos),
        "master" => Some(AudioQuality::Master),
        _ => None,
    }
}

/// Error reported by the script runtime, mapped into the app error type.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LxBridgeError {
    Unavailable,
    ScriptNotLoaded,
    ScriptError(String),
    InvalidResult,
    RequestTimeout,
    Cancelled(String),
}

impl std::fmt::Display for LxBridgeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable => formatter.write_str("LX_SOURCE_UNAVAILABLE"),
            Self::ScriptNotLoaded => formatter.write_str("LX 音源脚本尚未加载"),
            Self::ScriptError(message) => formatter.write_str(message),
            Self::InvalidResult => formatter.write_str("LX 音源未返回有效播放链接"),
            Self::RequestTimeout => formatter.write_str("LX 音源请求超时"),
            Self::Cancelled(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for LxBridgeError {}

/// Host boundary for executing the script in the sandbox iframe.
pub trait LxSandboxHost {
    /// Whether the sandbox iframe has completed its handshake and loaded the
    /// active script.
    fn is_ready(&self) -> bool;
    /// Forward a `musicUrl` request and return the raw decoded JSON result.
    fn request_music_url(&mut self, request: &LxMusicUrlRequest) -> Result<Value, LxBridgeError>;
}

/// Bridge between the app and the sandbox host.  Tracks readiness and maps
/// host errors to user-facing errors without inventing a URL.
#[derive(Clone, Debug, Default)]
pub struct LxBridge {
    last_error: Option<String>,
}

impl LxBridge {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    pub fn clear_error(&mut self) {
        self.last_error = None;
    }

    /// Resolve a playable URL through the sandbox host.
    pub fn resolve_music_url(
        &mut self,
        host: &mut dyn LxSandboxHost,
        request: &LxMusicUrlRequest,
    ) -> AppResult<(String, AudioQuality)> {
        if !host.is_ready() {
            self.last_error = Some(LxBridgeError::ScriptNotLoaded.to_string());
            return Err(AppError::Platform(
                LxBridgeError::ScriptNotLoaded.to_string(),
            ));
        }
        let result = host.request_music_url(request).map_err(|error| {
            let message = error.to_string();
            self.last_error = Some(message.clone());
            AppError::Platform(message)
        })?;
        match normalize_music_url_result(&result, request.info.quality.clone()) {
            Some(resolved) => {
                self.last_error = None;
                Ok(resolved)
            }
            None => {
                let message = LxBridgeError::InvalidResult.to_string();
                self.last_error = Some(message.clone());
                Err(AppError::Platform(message))
            }
        }
    }

    /// A script update alert received from the sandbox, converted to the
    /// library alert type so the source preference rules apply.
    pub fn parse_update_alert(
        payload: &Value,
        fallback_source_id: Option<&str>,
    ) -> Option<crate::lx_source::library::LxSourceUpdateAlert> {
        let log = payload.get("log")?.as_str()?.trim().to_owned();
        if log.is_empty() {
            return None;
        }
        let text = |key: &str| {
            payload
                .get(key)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .unwrap_or_default()
        };
        let source_id = payload
            .get("sourceId")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
            .map(str::to_owned)
            .or_else(|| fallback_source_id.map(str::to_owned));
        let update_url = payload
            .get("updateUrl")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
            .map(str::to_owned);
        let script_url = payload
            .get("scriptUrl")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
            .map(str::to_owned);
        Some(crate::lx_source::library::LxSourceUpdateAlert {
            source_id,
            name: if text("name").is_empty() {
                "LX 音源".to_owned()
            } else {
                text("name")
            },
            description: text("description"),
            version: text("version"),
            script_url,
            update_url,
            log,
        })
    }
}

/// Build the sandbox iframe document.  The iframe gets `sandbox="allow-scripts"`
/// (no `allow-same-origin`) so user scripts can neither touch the host DOM nor
/// read host storage; only the `postMessage` RPC channel crosses the boundary.
pub fn sandbox_document(script: &str) -> String {
    crate::lx_source::sandbox_runtime::sandbox_document_with_prelude(script)
}

/// Build the `<iframe>` element markup used by the Dioxus runtime component.
pub fn sandbox_iframe_markup(document_url: &str) -> String {
    format!(
        "<iframe class=\"lx-sandbox\" sandbox=\"allow-scripts\" src=\"{document_url}\" title=\"LX Source Sandbox\" aria-hidden=\"true\"></iframe>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::song::{LxSongMeta, LxSourcePlatform, SongPlatform};

    struct ReadyHost {
        response: Result<Value, LxBridgeError>,
        requests: Vec<LxMusicUrlRequest>,
    }

    impl LxSandboxHost for ReadyHost {
        fn is_ready(&self) -> bool {
            true
        }

        fn request_music_url(
            &mut self,
            request: &LxMusicUrlRequest,
        ) -> Result<Value, LxBridgeError> {
            self.requests.push(request.clone());
            self.response.clone()
        }
    }

    struct NotReadyHost;

    impl LxSandboxHost for NotReadyHost {
        fn is_ready(&self) -> bool {
            false
        }

        fn request_music_url(
            &mut self,
            _request: &LxMusicUrlRequest,
        ) -> Result<Value, LxBridgeError> {
            panic!("must not call the host before it is ready");
        }
    }

    fn song() -> Song {
        Song {
            id: "123".to_owned(),
            name: "Song".to_owned(),
            artist: "Artist".to_owned(),
            artists: None,
            album: "Album".to_owned(),
            album_id: Some("9".to_owned()),
            duration: 215.0,
            cover: Some("https://example.test/cover.jpg".to_owned()),
            url: None,
            lrc: None,
            platform: SongPlatform::Netease,
            quality: None,
            lx: Some(LxSongMeta {
                source: LxSourcePlatform::Wy,
                songmid: Some("123".to_owned()),
                song_id: Some("123".to_owned()),
                album_id: Some("9".to_owned()),
                album_mid: None,
                str_media_mid: None,
                hash: None,
                copyright_id: None,
                lrc_url: None,
                mrc_url: None,
                trc_url: None,
                interval: None,
                album_name: Some("Album".to_owned()),
                img: None,
                types: None,
                quality_details: None,
            }),
            local_path: None,
            local_folder: None,
            local_file_size: None,
            local_modified_at: None,
            local_track_no: None,
            local_disc_no: None,
            replay_gain: None,
        }
    }

    #[test]
    fn script_metadata_is_parsed_from_leading_comments() {
        let script = "/**\n * @name 测试音源\n * @description 描述\n * @version 2.1.0\n * @author someone\n * @homepage https://example.test\n */\nconst x = 1";
        let info = parse_script_info(script).unwrap();
        assert_eq!(info.name, "测试音源");
        assert_eq!(info.description, "描述");
        assert_eq!(info.version, "2.1.0");
        assert_eq!(info.author, "someone");
        assert_eq!(info.homepage, "https://example.test");
        assert!(parse_script_info("const x = 1").is_err());
    }

    #[test]
    fn music_url_request_matches_the_legacy_wire_shape() {
        let request = LxMusicUrlRequest::music_url(&song(), AudioQuality::K320, None).unwrap();
        assert_eq!(request.action, "musicUrl");
        assert_eq!(request.source, "wy");
        let value = serde_json::to_value(&request).unwrap();
        assert_eq!(value["info"]["type"], "320k");
        assert_eq!(value["info"]["musicInfo"]["name"], "Song");
        assert_eq!(value["info"]["musicInfo"]["singer"], "Artist");
        assert_eq!(value["info"]["musicInfo"]["source"], "wy");
        assert_eq!(value["info"]["musicInfo"]["songmid"], "123");
        assert_eq!(value["info"]["musicInfo"]["albumId"], "9");
        assert_eq!(value["info"]["musicInfo"]["interval"], "3:35");
        assert!(value["info"]["musicInfo"]["typeUrl"].is_object());
    }

    #[test]
    fn local_song_is_rejected_for_lx_requests() {
        let mut local = song();
        local.platform = SongPlatform::Local;
        assert!(LxMusicUrlRequest::music_url(&local, AudioQuality::K128, None).is_err());
    }

    #[test]
    fn result_normalisation_accepts_all_legacy_shapes_and_rejects_invalid_urls() {
        let fallback = AudioQuality::K320;
        assert_eq!(
            normalize_music_url_result(
                &serde_json::json!({"data": {"url": "https://example.test/a.mp3", "type": "flac"}}),
                fallback.clone()
            ),
            Some(("https://example.test/a.mp3".to_owned(), AudioQuality::Flac))
        );
        assert_eq!(
            normalize_music_url_result(
                &serde_json::json!({"url": "http://example.test/b.mp3"}),
                fallback.clone()
            ),
            Some(("http://example.test/b.mp3".to_owned(), fallback.clone()))
        );
        assert!(
            normalize_music_url_result(
                &serde_json::json!({"body": {"data": {"url": "https://example.test/c.mp3"}}}),
                fallback.clone()
            )
            .is_some()
        );
        assert!(
            normalize_music_url_result(
                &serde_json::json!({"url": "javascript:alert(1)"}),
                fallback
            )
            .is_none()
        );
        assert!(normalize_music_url_result(&serde_json::json!({}), AudioQuality::K128).is_none());
        assert_eq!(
            normalize_music_url_result(
                &serde_json::json!("https://example.test/direct.mp3"),
                AudioQuality::K128
            ),
            Some((
                "https://example.test/direct.mp3".to_owned(),
                AudioQuality::K128
            ))
        );
    }

    #[test]
    fn bridge_reports_readiness_host_errors_and_invalid_results() {
        let mut bridge = LxBridge::new();
        let request = LxMusicUrlRequest::music_url(&song(), AudioQuality::K320, None).unwrap();
        let mut not_ready = NotReadyHost;
        let error = bridge
            .resolve_music_url(&mut not_ready, &request)
            .unwrap_err();
        assert!(matches!(error, AppError::Platform(message) if message.contains("尚未加载")));

        let mut failing = ReadyHost {
            response: Err(LxBridgeError::ScriptError("boom".to_owned())),
            requests: Vec::new(),
        };
        let error = bridge
            .resolve_music_url(&mut failing, &request)
            .unwrap_err();
        assert_eq!(error.to_string(), "boom");
        assert_eq!(bridge.last_error(), Some("boom"));

        let mut empty = ReadyHost {
            response: Ok(serde_json::json!({"data": {}})),
            requests: Vec::new(),
        };
        let error = bridge.resolve_music_url(&mut empty, &request).unwrap_err();
        assert!(matches!(error, AppError::Platform(_)));
        assert!(bridge.last_error().is_some());

        let mut ok = ReadyHost {
            response: Ok(
                serde_json::json!({"data": {"url": "https://example.test/a.mp3", "type": "128k"}}),
            ),
            requests: Vec::new(),
        };
        let (url, quality) = bridge.resolve_music_url(&mut ok, &request).unwrap();
        assert_eq!(url, "https://example.test/a.mp3");
        assert_eq!(quality, AudioQuality::K128);
        assert_eq!(ok.requests.len(), 1);
        assert!(bridge.last_error().is_none());
    }

    #[test]
    fn update_alert_payload_is_normalised() {
        let alert = LxBridge::parse_update_alert(
            &serde_json::json!({"name": "src", "version": "2", "log": "  new release  ", "updateUrl": "https://example.test/rel"}),
            Some("source-1"),
        )
        .unwrap();
        assert_eq!(alert.source_id.as_deref(), Some("source-1"));
        assert_eq!(alert.log, "new release");
        assert_eq!(
            alert.update_url.as_deref(),
            Some("https://example.test/rel")
        );
        assert!(LxBridge::parse_update_alert(&serde_json::json!({"log": "   "}), None).is_none());
    }

    #[test]
    fn sandbox_document_keeps_scripts_isolated_and_escapes_terminators() {
        let document =
            sandbox_document("window.__lxHandlers = { musicUrl: () => ({}) }; // </script>");
        assert!(document.contains("window.__lxHandlers"));
        assert!(!document.contains("</script> // </script>"));
        assert!(document.contains("<\\/script>"));
        let iframe = sandbox_iframe_markup("about:blank");
        assert!(iframe.contains("sandbox=\"allow-scripts\""));
        assert!(!iframe.contains("allow-same-origin"));
    }

    #[test]
    fn sandbox_document_injects_lx_prelude_before_the_user_script() {
        let document = sandbox_document("/* @name Fixture */\nlx.send(lx.EVENT_NAMES.inited, {});");
        let prelude = document.find("window.lx = lx;").unwrap();
        let script = document.rfind("/* @name Fixture */").unwrap();
        assert!(prelude < script);
        assert!(document.contains("window.__lxHandlers.musicUrl"));
        assert!(document.contains("lx.EVENT_NAMES.inited"));
        assert!(document.contains("currentScriptInfo: window.__lxScriptInfo"));
        assert!(document.contains("\"rawScript\":\"/* @name Fixture */"));
    }
}
