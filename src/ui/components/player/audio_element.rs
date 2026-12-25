//! Dioxus `<audio>` host for the playback session.
//!
//! [`AudioElementBridge`] owns the request/source gate and the conversion to
//! [`PlaybackEngineEvent`].  This component only provides the WebView DOM
//! adapter: it mounts one audio element, forwards [`SessionEffect`] commands,
//! and sends browser media events back through the typed bridge.  The host is
//! intentionally silent about queue selection, URL resolution, effects-chain
//! policy, and media-session metadata; those remain session/UI contracts.
//! Dioxus' document evaluator supplies the same element bridge on Desktop and
//! Web. Desktop playback relies on URLs the WebView can access; Web playback
//! requires browser-accessible URLs and this element grants no local-file
//! access. Both hosts retain their own autoplay and CORS policies. This
//! component does not provide native audio-device routing.

use dioxus::{document, prelude::*};

use crate::playback::session::SessionEffect;

use super::audio_element_bridge::{
    AudioElementBridge, AudioElementEvent, AudioHostCommand, AudioHostEvent, BridgeDispatch,
    BridgeEventResult,
};

/// Stable DOM id used by the single player host in the shell.
pub const AUDIO_ELEMENT_ID: &str = "sollin-audio-element";

const AUDIO_HOST_SCRIPT: &str = r#"
const audio = document.getElementById("sollin-audio-element");
if (!audio) {
    throw new Error("sollin audio element is not mounted");
}

let activeRequestId = 0;
let activeSource = "";
let detachMediaListeners = () => {};
let detachDeferredSeek = () => {};
// Keep the requested URL as the event identity.  `HTMLMediaElement.currentSrc`
// may normalize relative URLs, while the runtime's source gate compares the
// URL supplied by the resolver.
const source = (expectedSource) => expectedSource || audio.currentSrc || audio.src || "";
const send = (requestId, event) => dioxus.send({ requestId, event });
const mediaEvent = (kind, requestId, expectedSource) => {
    // Every listener closes over the request that installed it.  A queued DOM
    // event from a previous resource is therefore discarded even if the
    // element has already moved on to a new source.
    if (requestId !== activeRequestId) return;
    if (kind === "timeUpdate") {
        send(requestId, { kind, currentSrc: source(expectedSource), currentTime: Number.isFinite(audio.currentTime) ? audio.currentTime : 0 });
        return;
    }
    if (kind === "durationChange") {
        send(requestId, { kind, currentSrc: source(expectedSource), duration: Number.isFinite(audio.duration) ? audio.duration : 0 });
        return;
    }
    if (kind === "error") {
        const mediaError = audio.error;
        const code = mediaError?.code;
        const names = {
            1: "AbortError",
            2: "NetworkError",
            3: "DecodeError",
            4: "NotSupportedError",
        };
        send(requestId, {
            kind,
            currentSrc: source(expectedSource),
            errorName: names[code] || "MediaError",
            message: mediaError?.message || (code ? `media error code ${code}` : "audio element error"),
        });
        return;
    }
    send(requestId, { kind, currentSrc: source(expectedSource) });
};

const bindMediaListeners = (requestId, expectedSource) => {
    const listeners = [];
    for (const kind of ["loadStart", "loadedData", "canPlay", "playing", "pause", "waiting", "emptied", "ended", "timeUpdate", "durationChange", "error"]) {
        const domName = kind === "loadStart"
            ? "loadstart"
            : kind === "loadedData"
                ? "loadeddata"
                : kind === "canPlay"
                    ? "canplay"
                    : kind === "timeUpdate"
                        ? "timeupdate"
                        : kind === "durationChange"
                            ? "durationchange"
                            : kind;
        const listener = () => mediaEvent(kind, requestId, expectedSource);
        listeners.push([domName, listener]);
        audio.addEventListener(domName, listener);
    }
    detachMediaListeners = () => {
        for (const [domName, listener] of listeners) audio.removeEventListener(domName, listener);
    };
};

const apply = (command) => {
    if (command.requestId < activeRequestId) return;
    if (command.kind === "load") {
        detachMediaListeners();
        detachDeferredSeek();
        activeRequestId = command.requestId;
        activeSource = command.url || "";
        audio.preload = "auto";
        audio.crossOrigin = "anonymous";
        bindMediaListeners(activeRequestId, activeSource);
        if (Number.isFinite(command.startTime) && command.startTime > 0) {
            const requestId = activeRequestId;
            const expectedSource = activeSource;
            const seek = () => {
                if (requestId !== activeRequestId || expectedSource !== activeSource) return;
                detachDeferredSeek();
                audio.currentTime = Math.min(command.startTime, audio.duration);
            };
            audio.addEventListener("loadedmetadata", seek);
            audio.addEventListener("canplay", seek);
            detachDeferredSeek = () => {
                audio.removeEventListener("loadedmetadata", seek);
                audio.removeEventListener("canplay", seek);
            };
        }
        audio.src = activeSource;
        audio.load();
        if (command.autoplay) {
            audio.play().catch((error) => {
                send(command.requestId, {
                    kind: "error",
                    currentSrc: source(command.url),
                    errorName: error?.name || "Error",
                    message: error?.message || String(error),
                });
            });
        }
        return;
    }
    if (command.requestId !== activeRequestId) return;
    if (command.kind === "pause") {
        audio.pause();
        return;
    }
    if (command.kind === "stop") {
        detachMediaListeners();
        detachDeferredSeek();
        audio.pause();
        activeSource = "";
        audio.removeAttribute("src");
        audio.load();
        return;
    }
    if (command.kind === "seek") {
        audio.currentTime = command.time;
        return;
    }
    if (command.kind === "setVolume") {
        audio.volume = command.volume;
        audio.muted = command.muted;
        return;
    }
    if (command.kind === "setPlaybackRate") {
        audio.playbackRate = command.rate;
    }
};

while (true) {
    await apply(await dioxus.recv());
}
"#;

/// Render and bind the single shared audio element.
///
/// `effects` are consumed in order when the list, `effect_sequence`, or
/// `request_id` changes. Callers increment `effect_sequence` for each batch
/// and `request_id` for each new resource; effects from older requests are
/// ignored before they reach the WebView.
#[component]
pub fn AudioElement(
    request_id: u64,
    #[props(default)] effect_sequence: u64,
    #[props(default)] effects: Vec<SessionEffect>,
    on_event: EventHandler<AudioElementEvent>,
) -> Element {
    let mut evaluator = use_signal(|| None::<document::Eval>);
    let bridge = use_signal(AudioElementBridge::new);

    // The eval task stays alive for the lifetime of the mounted element.  It
    // owns DOM listeners and receives commands over dioxus.recv().
    use_effect(move || {
        if evaluator.read().is_some() {
            return;
        }
        let mut eval = document::eval(AUDIO_HOST_SCRIPT);
        let bridge = bridge;
        let on_event = on_event;
        spawn(async move {
            loop {
                let event = match eval.recv::<AudioHostEvent>().await {
                    Ok(event) => event,
                    Err(_) => break,
                };
                let result = bridge.read().accept_event(event);
                if let BridgeEventResult::Accepted(event) = result {
                    on_event.call(event);
                }
            }
        });
        evaluator.set(Some(eval));
    });

    // Dispatch one session batch in order so a load followed by a volume or
    // rate update cannot be collapsed into a single latest effect.
    let effects_for_dispatch = effects.clone();
    let evaluator_for_dispatch = evaluator;
    let mut bridge_for_dispatch = bridge;
    use_effect(use_reactive!(|effects_for_dispatch,
                              effect_sequence,
                              request_id| {
        let _ = effect_sequence;
        let _ = request_id;
        let Some(eval) = *evaluator_for_dispatch.read() else {
            return;
        };
        for effect in effects_for_dispatch {
            let dispatch = bridge_for_dispatch
                .write()
                .apply_effect(request_id, Some(&effect));
            if let BridgeDispatch::Commands(commands) = dispatch {
                for command in commands {
                    let _ = eval.send(command);
                }
            }
        }
    }));

    rsx! {
        audio {
            id: AUDIO_ELEMENT_ID,
            preload: "auto",
            crossorigin: "anonymous",
        }
    }
}

/// Convert one command into the JSON shape consumed by the WebView script.
/// This helper is useful to hosts that use a different Dioxus evaluator while
/// preserving the exact command contract of [`AudioElement`].
pub fn command_json(command: &AudioHostCommand) -> serde_json::Value {
    serde_json::to_value(command).expect("audio host commands are serializable")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playback::session::SessionEffect;

    #[test]
    fn host_script_contains_required_media_events_and_commands() {
        for token in [
            "timeupdate",
            "ended",
            "durationchange",
            "error",
            "AbortError",
            "audio.play()",
            "audio.pause()",
            "audio.currentTime",
            "audio.volume",
            "audio.playbackRate",
        ] {
            assert!(AUDIO_HOST_SCRIPT.contains(token), "missing {token}");
        }
        assert!(AUDIO_HOST_SCRIPT.contains("audio.play().catch("));
        assert!(!AUDIO_HOST_SCRIPT.contains("await audio.play()"));
    }

    #[test]
    fn command_json_keeps_request_id_and_camel_case_fields() {
        let value = command_json(&AudioHostCommand::SetVolume {
            request_id: 9,
            volume: 0.4,
            muted: false,
        });
        assert_eq!(value["kind"], "setVolume");
        assert_eq!(value["requestId"], 9);
        assert_eq!(value["volume"], 0.4);
    }

    #[test]
    fn component_contract_uses_session_effect_values() {
        let mut bridge = AudioElementBridge::new();
        let dispatch = bridge.apply_effect(1, Some(&SessionEffect::Pause));
        // No request has been started by the component, so a pause is stale.
        assert_eq!(
            dispatch,
            BridgeDispatch::Ignored(
                super::super::audio_element_bridge::BridgeDropReason::ExpiredRequest
            )
        );
    }
}
