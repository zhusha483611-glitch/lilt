//! Deterministic contract between [`SessionEffect`] and the WebView audio
//! element.
//!
//! The bridge deliberately has no DOM dependency.  It owns the request-id
//! boundary used by the real host and turns DOM-shaped events back into the
//! existing [`PlaybackEngineEvent`] values.  A later request invalidates all
//! commands and events belonging to an older request; this is what prevents a
//! late `timeupdate`, `ended`, or `error` from an interrupted song from
//! changing the new song's session.

use serde::{Deserialize, Serialize};

use crate::playback::engine::PlaybackEngineEvent;
use crate::playback::session::SessionEffect;

/// A command sent to the mounted `<audio>` element.
///
/// `request_id` is included in every command rather than being implicit in a
/// JS closure.  This keeps the command stream inspectable and lets a host
/// discard a command after a component has been replaced.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "kind"
)]
pub enum AudioHostCommand {
    Load {
        request_id: u64,
        url: String,
        autoplay: bool,
        start_time: f64,
    },
    Pause {
        request_id: u64,
    },
    Stop {
        request_id: u64,
    },
    Seek {
        request_id: u64,
        time: f64,
    },
    SetVolume {
        request_id: u64,
        volume: f64,
        muted: bool,
    },
    SetPlaybackRate {
        request_id: u64,
        rate: f64,
    },
}

impl AudioHostCommand {
    pub fn request_id(&self) -> u64 {
        match self {
            Self::Load { request_id, .. }
            | Self::Pause { request_id }
            | Self::Stop { request_id }
            | Self::Seek { request_id, .. }
            | Self::SetVolume { request_id, .. }
            | Self::SetPlaybackRate { request_id, .. } => *request_id,
        }
    }
}

/// The browser events the JS side sends back to Rust.
///
/// The enum is serde-tagged so the event loop can forward the payload from
/// `dioxus.send(...)` without a renderer-specific event type.  `current_src`
/// is included on every event because a browser can still dispatch an event
/// while a new source is being installed.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "kind"
)]
pub enum AudioHostEventKind {
    LoadStart {
        current_src: String,
    },
    LoadedData {
        current_src: String,
    },
    CanPlay {
        current_src: String,
    },
    Playing {
        current_src: String,
    },
    Pause {
        current_src: String,
    },
    Waiting {
        current_src: String,
    },
    Emptied {
        current_src: String,
    },
    Ended {
        current_src: String,
    },
    TimeUpdate {
        current_src: String,
        current_time: f64,
    },
    DurationChange {
        current_src: String,
        duration: f64,
    },
    Error {
        current_src: String,
        error_name: String,
        message: String,
    },
}

impl AudioHostEventKind {
    fn current_src(&self) -> &str {
        match self {
            Self::LoadStart { current_src }
            | Self::LoadedData { current_src }
            | Self::CanPlay { current_src }
            | Self::Playing { current_src }
            | Self::Pause { current_src }
            | Self::Waiting { current_src }
            | Self::Emptied { current_src }
            | Self::Ended { current_src }
            | Self::TimeUpdate { current_src, .. }
            | Self::DurationChange { current_src, .. }
            | Self::Error { current_src, .. } => current_src,
        }
    }
}

/// A raw event received from the WebView event loop.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioHostEvent {
    pub request_id: u64,
    pub event: AudioHostEventKind,
}

/// An event accepted by the bridge and adapted to the playback runtime's
/// existing event contract.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioElementEvent {
    pub request_id: u64,
    pub event: PlaybackEngineEvent,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BridgeDropReason {
    /// The event/command belongs to a request superseded by a newer request.
    ExpiredRequest,
    /// The browser rejected `play()` because another request interrupted it.
    AbortError,
    /// The event came from a different resource than the current request.
    SourceMismatch,
}

/// Result of translating one session effect.
#[derive(Clone, Debug, PartialEq)]
pub enum BridgeDispatch {
    Commands(Vec<AudioHostCommand>),
    /// `ApplyEffects` and `Notice` are handled by their respective owners and
    /// intentionally produce no DOM command.
    Noop,
    Ignored(BridgeDropReason),
}

/// Result of accepting a browser event.
#[derive(Clone, Debug, PartialEq)]
pub enum BridgeEventResult {
    Accepted(AudioElementEvent),
    Ignored(BridgeDropReason),
}

/// Request/source gate for the audio host.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AudioElementBridge {
    active_request_id: Option<u64>,
    latest_request_id: Option<u64>,
    active_source: Option<String>,
}

impl AudioElementBridge {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn active_request_id(&self) -> Option<u64> {
        self.active_request_id
    }

    pub fn active_source(&self) -> Option<&str> {
        self.active_source.as_deref()
    }

    /// Start a request before a host begins sending events.  Lower request
    /// IDs are expired; equal IDs are idempotent.
    pub fn begin_request(&mut self, request_id: u64) -> bool {
        if self
            .latest_request_id
            .is_some_and(|latest| request_id < latest)
        {
            return false;
        }
        if self.active_request_id != Some(request_id) {
            self.active_request_id = Some(request_id);
            self.latest_request_id = Some(request_id);
            self.active_source = None;
        }
        true
    }

    /// Translate a session effect into one or more DOM commands.  A
    /// `SetResource` starts a newer request and sets the source gate; all
    /// other effects must target the currently active request.
    pub fn apply_effect(
        &mut self,
        request_id: u64,
        effect: Option<&SessionEffect>,
    ) -> BridgeDispatch {
        let Some(effect) = effect else {
            return BridgeDispatch::Noop;
        };

        if self
            .latest_request_id
            .is_some_and(|latest| request_id < latest)
        {
            return BridgeDispatch::Ignored(BridgeDropReason::ExpiredRequest);
        }

        if let SessionEffect::SetResource { url, autoplay } = effect {
            if !self.begin_request(request_id) {
                return BridgeDispatch::Ignored(BridgeDropReason::ExpiredRequest);
            }
            self.active_source = Some(url.clone());
            return BridgeDispatch::Commands(vec![AudioHostCommand::Load {
                request_id,
                url: url.clone(),
                autoplay: *autoplay,
                start_time: 0.0,
            }]);
        }

        if self.active_request_id != Some(request_id) {
            return BridgeDispatch::Ignored(BridgeDropReason::ExpiredRequest);
        }

        let command = match effect {
            SessionEffect::Pause => AudioHostCommand::Pause { request_id },
            SessionEffect::Stop => {
                self.active_source = None;
                self.active_request_id = None;
                AudioHostCommand::Stop { request_id }
            }
            SessionEffect::Seek(time) if time.is_finite() && *time >= 0.0 => {
                AudioHostCommand::Seek {
                    request_id,
                    time: *time,
                }
            }
            SessionEffect::Seek(_) => return BridgeDispatch::Noop,
            SessionEffect::SetVolume { volume, muted } => AudioHostCommand::SetVolume {
                request_id,
                volume: normalize_volume(*volume),
                muted: *muted,
            },
            SessionEffect::SetPlaybackRate(rate) => AudioHostCommand::SetPlaybackRate {
                request_id,
                rate: normalize_playback_rate(*rate),
            },
            SessionEffect::ApplyEffects(_) | SessionEffect::Notice(_) => {
                return BridgeDispatch::Noop;
            }
            SessionEffect::SetResource { .. } => unreachable!("handled above"),
        };
        BridgeDispatch::Commands(vec![command])
    }

    /// Convert a browser event, dropping stale request IDs, AbortError
    /// rejections, and events from an old source.
    pub fn accept_event(&self, event: AudioHostEvent) -> BridgeEventResult {
        if self.active_request_id != Some(event.request_id) {
            return BridgeEventResult::Ignored(BridgeDropReason::ExpiredRequest);
        }

        if let AudioHostEventKind::Error { error_name, .. } = &event.event
            && error_name.eq_ignore_ascii_case("AbortError")
        {
            return BridgeEventResult::Ignored(BridgeDropReason::AbortError);
        }

        let source = event.event.current_src();
        if let Some(active_source) = self.active_source.as_deref()
            && !source.is_empty()
            && !same_source(active_source, source)
        {
            return BridgeEventResult::Ignored(BridgeDropReason::SourceMismatch);
        }

        BridgeEventResult::Accepted(AudioElementEvent {
            request_id: event.request_id,
            event: to_playback_event(event.event),
        })
    }
}

fn to_playback_event(event: AudioHostEventKind) -> PlaybackEngineEvent {
    match event {
        AudioHostEventKind::LoadStart { current_src } => {
            PlaybackEngineEvent::LoadStart { current_src }
        }
        AudioHostEventKind::LoadedData { current_src } => {
            PlaybackEngineEvent::LoadedData { current_src }
        }
        AudioHostEventKind::CanPlay { current_src } => PlaybackEngineEvent::CanPlay { current_src },
        AudioHostEventKind::Playing { current_src } => PlaybackEngineEvent::Playing { current_src },
        AudioHostEventKind::Pause { current_src } => PlaybackEngineEvent::Pause { current_src },
        AudioHostEventKind::Waiting { current_src } => PlaybackEngineEvent::Waiting { current_src },
        AudioHostEventKind::Emptied { current_src } => PlaybackEngineEvent::Emptied { current_src },
        AudioHostEventKind::Ended { current_src } => PlaybackEngineEvent::Ended { current_src },
        AudioHostEventKind::TimeUpdate {
            current_src,
            current_time,
        } => PlaybackEngineEvent::TimeUpdate {
            current_src,
            current_time: normalize_time(current_time),
        },
        AudioHostEventKind::DurationChange {
            current_src,
            duration,
        } => PlaybackEngineEvent::DurationChange {
            current_src,
            duration: normalize_time(duration),
        },
        AudioHostEventKind::Error {
            current_src,
            error_name,
            message,
        } => PlaybackEngineEvent::Error {
            current_src,
            message: format_error_message(&error_name, &message),
        },
    }
}

fn format_error_message(name: &str, message: &str) -> String {
    if name.trim().is_empty() {
        return message.to_owned();
    }
    if message.trim().is_empty() {
        return name.to_owned();
    }
    format!("{name}: {message}")
}

fn normalize_time(value: f64) -> f64 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

fn normalize_volume(value: f64) -> f64 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn normalize_playback_rate(value: f64) -> f64 {
    if value.is_finite() {
        value.clamp(0.5, 1.5)
    } else {
        1.0
    }
}

fn same_source(left: &str, right: &str) -> bool {
    left.trim() == right.trim()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(url: &str, request_id: u64) -> AudioHostEvent {
        AudioHostEvent {
            request_id,
            event: AudioHostEventKind::Playing {
                current_src: url.to_owned(),
            },
        }
    }

    #[test]
    fn resource_effect_starts_request_and_loads_once() {
        let mut bridge = AudioElementBridge::new();
        let dispatch = bridge.apply_effect(
            4,
            Some(&SessionEffect::SetResource {
                url: "https://example.test/a.mp3".to_owned(),
                autoplay: true,
            }),
        );
        assert_eq!(bridge.active_request_id(), Some(4));
        assert_eq!(bridge.active_source(), Some("https://example.test/a.mp3"));
        assert_eq!(
            dispatch,
            BridgeDispatch::Commands(vec![AudioHostCommand::Load {
                request_id: 4,
                url: "https://example.test/a.mp3".to_owned(),
                autoplay: true,
                start_time: 0.0,
            }])
        );
    }

    #[test]
    fn old_effects_and_events_are_expired_after_a_new_resource() {
        let mut bridge = AudioElementBridge::new();
        bridge.apply_effect(
            2,
            Some(&SessionEffect::SetResource {
                url: "a.mp3".to_owned(),
                autoplay: true,
            }),
        );
        bridge.apply_effect(
            3,
            Some(&SessionEffect::SetResource {
                url: "b.mp3".to_owned(),
                autoplay: true,
            }),
        );
        assert_eq!(
            bridge.apply_effect(2, Some(&SessionEffect::Pause)),
            BridgeDispatch::Ignored(BridgeDropReason::ExpiredRequest)
        );
        assert_eq!(
            bridge.accept_event(source("a.mp3", 2)),
            BridgeEventResult::Ignored(BridgeDropReason::ExpiredRequest)
        );
    }

    #[test]
    fn abort_error_is_ignored_but_real_error_maps_to_engine_event() {
        let mut bridge = AudioElementBridge::new();
        bridge.apply_effect(
            1,
            Some(&SessionEffect::SetResource {
                url: "a.mp3".to_owned(),
                autoplay: true,
            }),
        );
        let abort = AudioHostEvent {
            request_id: 1,
            event: AudioHostEventKind::Error {
                current_src: "a.mp3".to_owned(),
                error_name: "AbortError".to_owned(),
                message: "interrupted".to_owned(),
            },
        };
        assert_eq!(
            bridge.accept_event(abort),
            BridgeEventResult::Ignored(BridgeDropReason::AbortError)
        );
        let real = AudioHostEvent {
            request_id: 1,
            event: AudioHostEventKind::Error {
                current_src: "a.mp3".to_owned(),
                error_name: "NotSupportedError".to_owned(),
                message: "codec".to_owned(),
            },
        };
        assert_eq!(
            bridge.accept_event(real),
            BridgeEventResult::Accepted(AudioElementEvent {
                request_id: 1,
                event: PlaybackEngineEvent::Error {
                    current_src: "a.mp3".to_owned(),
                    message: "NotSupportedError: codec".to_owned(),
                },
            })
        );
    }

    #[test]
    fn commands_normalize_boundary_values() {
        let mut bridge = AudioElementBridge::new();
        bridge.begin_request(1);
        assert_eq!(
            bridge.apply_effect(
                1,
                Some(&SessionEffect::SetVolume {
                    volume: f64::NAN,
                    muted: false,
                }),
            ),
            BridgeDispatch::Commands(vec![AudioHostCommand::SetVolume {
                request_id: 1,
                volume: 0.0,
                muted: false,
            }])
        );
        assert_eq!(
            bridge.apply_effect(1, Some(&SessionEffect::SetPlaybackRate(9.0))),
            BridgeDispatch::Commands(vec![AudioHostCommand::SetPlaybackRate {
                request_id: 1,
                rate: 1.5,
            }])
        );
        assert_eq!(
            bridge.apply_effect(1, Some(&SessionEffect::SetPlaybackRate(0.25))),
            BridgeDispatch::Commands(vec![AudioHostCommand::SetPlaybackRate {
                request_id: 1,
                rate: 0.5,
            }])
        );
        assert_eq!(
            bridge.apply_effect(1, Some(&SessionEffect::Seek(-1.0))),
            BridgeDispatch::Noop
        );
    }

    #[test]
    fn mismatched_sources_are_dropped_without_losing_request() {
        let mut bridge = AudioElementBridge::new();
        bridge.apply_effect(
            8,
            Some(&SessionEffect::SetResource {
                url: "current.mp3".to_owned(),
                autoplay: false,
            }),
        );
        assert_eq!(
            bridge.accept_event(source("old.mp3", 8)),
            BridgeEventResult::Ignored(BridgeDropReason::SourceMismatch)
        );
        assert_eq!(bridge.active_request_id(), Some(8));
    }

    #[test]
    fn time_and_duration_events_are_clamped_and_adapted() {
        let mut bridge = AudioElementBridge::new();
        bridge.apply_effect(
            7,
            Some(&SessionEffect::SetResource {
                url: "song.mp3".to_owned(),
                autoplay: false,
            }),
        );
        let event = AudioHostEvent {
            request_id: 7,
            event: AudioHostEventKind::TimeUpdate {
                current_src: "song.mp3".to_owned(),
                current_time: -3.0,
            },
        };
        assert_eq!(
            bridge.accept_event(event),
            BridgeEventResult::Accepted(AudioElementEvent {
                request_id: 7,
                event: PlaybackEngineEvent::TimeUpdate {
                    current_src: "song.mp3".to_owned(),
                    current_time: 0.0,
                },
            })
        );

        let event = AudioHostEvent {
            request_id: 7,
            event: AudioHostEventKind::DurationChange {
                current_src: "song.mp3".to_owned(),
                duration: f64::NAN,
            },
        };
        assert_eq!(
            bridge.accept_event(event),
            BridgeEventResult::Accepted(AudioElementEvent {
                request_id: 7,
                event: PlaybackEngineEvent::DurationChange {
                    current_src: "song.mp3".to_owned(),
                    duration: 0.0,
                },
            })
        );
    }

    #[test]
    fn stop_expires_the_request_before_late_events_arrive() {
        let mut bridge = AudioElementBridge::new();
        bridge.apply_effect(
            12,
            Some(&SessionEffect::SetResource {
                url: "song.mp3".to_owned(),
                autoplay: true,
            }),
        );
        assert!(matches!(
            bridge.apply_effect(12, Some(&SessionEffect::Stop)),
            BridgeDispatch::Commands(_)
        ));
        assert_eq!(bridge.active_request_id(), None);
        assert_eq!(
            bridge.apply_effect(
                11,
                Some(&SessionEffect::SetResource {
                    url: "stale.mp3".to_owned(),
                    autoplay: true,
                }),
            ),
            BridgeDispatch::Ignored(BridgeDropReason::ExpiredRequest)
        );
        assert_eq!(
            bridge.accept_event(source("song.mp3", 12)),
            BridgeEventResult::Ignored(BridgeDropReason::ExpiredRequest)
        );
    }
}
