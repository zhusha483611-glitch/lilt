use lilt::playback::engine::PlaybackEngineEvent;
use lilt::playback::session::SessionEffect;
use lilt::ui::components::player::audio_element_bridge::{
    AudioElementBridge, AudioElementEvent, AudioHostCommand, AudioHostEvent, AudioHostEventKind,
    BridgeDispatch, BridgeDropReason, BridgeEventResult,
};

fn active_bridge() -> AudioElementBridge {
    let mut bridge = AudioElementBridge::new();
    assert_eq!(
        bridge.apply_effect(
            7,
            Some(&SessionEffect::SetResource {
                url: "https://media.test/song.mp3".to_owned(),
                autoplay: true,
            }),
        ),
        BridgeDispatch::Commands(vec![AudioHostCommand::Load {
            request_id: 7,
            url: "https://media.test/song.mp3".to_owned(),
            autoplay: true,
            start_time: 0.0,
        }])
    );
    bridge
}

fn event(kind: AudioHostEventKind) -> AudioHostEvent {
    AudioHostEvent {
        request_id: 7,
        event: kind,
    }
}

fn accepted(bridge: &AudioElementBridge, kind: AudioHostEventKind) -> PlaybackEngineEvent {
    match bridge.accept_event(event(kind)) {
        BridgeEventResult::Accepted(AudioElementEvent { event, .. }) => event,
        result => panic!("expected accepted event, got {result:?}"),
    }
}

#[test]
fn session_effects_dispatch_load_play_pause_seek_volume_and_rate() {
    let mut bridge = active_bridge();

    assert_eq!(
        bridge.apply_effect(7, Some(&SessionEffect::Pause)),
        BridgeDispatch::Commands(vec![AudioHostCommand::Pause { request_id: 7 }])
    );
    assert_eq!(
        bridge.apply_effect(7, Some(&SessionEffect::Seek(41.5))),
        BridgeDispatch::Commands(vec![AudioHostCommand::Seek {
            request_id: 7,
            time: 41.5,
        }])
    );
    assert_eq!(
        bridge.apply_effect(
            7,
            Some(&SessionEffect::SetVolume {
                volume: 0.35,
                muted: false,
            }),
        ),
        BridgeDispatch::Commands(vec![AudioHostCommand::SetVolume {
            request_id: 7,
            volume: 0.35,
            muted: false,
        }])
    );
    assert_eq!(
        bridge.apply_effect(7, Some(&SessionEffect::SetPlaybackRate(1.25))),
        BridgeDispatch::Commands(vec![AudioHostCommand::SetPlaybackRate {
            request_id: 7,
            rate: 1.25,
        }])
    );
    assert_eq!(
        bridge.apply_effect(7, Some(&SessionEffect::SetPlaybackRate(0.1))),
        BridgeDispatch::Commands(vec![AudioHostCommand::SetPlaybackRate {
            request_id: 7,
            rate: 0.5,
        }])
    );
    assert_eq!(
        bridge.apply_effect(7, Some(&SessionEffect::SetPlaybackRate(2.0))),
        BridgeDispatch::Commands(vec![AudioHostCommand::SetPlaybackRate {
            request_id: 7,
            rate: 1.5,
        }])
    );
}

#[test]
fn session_effect_batches_keep_load_before_volume_and_rate() {
    let mut bridge = AudioElementBridge::new();
    let effects = [
        SessionEffect::SetResource {
            url: "https://media.test/song.mp3".to_owned(),
            autoplay: true,
        },
        SessionEffect::SetVolume {
            volume: 0.42,
            muted: false,
        },
        SessionEffect::SetPlaybackRate(1.25),
    ];

    let commands = effects
        .iter()
        .flat_map(|effect| match bridge.apply_effect(7, Some(effect)) {
            BridgeDispatch::Commands(commands) => commands,
            BridgeDispatch::Noop => Vec::new(),
            BridgeDispatch::Ignored(reason) => panic!("unexpected ignored effect: {reason:?}"),
        })
        .collect::<Vec<_>>();

    assert_eq!(
        commands,
        vec![
            AudioHostCommand::Load {
                request_id: 7,
                url: "https://media.test/song.mp3".to_owned(),
                autoplay: true,
                start_time: 0.0,
            },
            AudioHostCommand::SetVolume {
                request_id: 7,
                volume: 0.42,
                muted: false,
            },
            AudioHostCommand::SetPlaybackRate {
                request_id: 7,
                rate: 1.25,
            },
        ]
    );
}

#[test]
fn browser_events_map_to_playback_engine_events() {
    let bridge = active_bridge();
    let source = "https://media.test/song.mp3".to_owned();

    assert_eq!(
        accepted(
            &bridge,
            AudioHostEventKind::LoadStart {
                current_src: source.clone(),
            },
        ),
        PlaybackEngineEvent::LoadStart {
            current_src: source.clone(),
        }
    );
    assert_eq!(
        accepted(
            &bridge,
            AudioHostEventKind::LoadedData {
                current_src: source.clone(),
            },
        ),
        PlaybackEngineEvent::LoadedData {
            current_src: source.clone(),
        }
    );
    assert_eq!(
        accepted(
            &bridge,
            AudioHostEventKind::CanPlay {
                current_src: source.clone(),
            },
        ),
        PlaybackEngineEvent::CanPlay {
            current_src: source.clone(),
        }
    );
    assert_eq!(
        accepted(
            &bridge,
            AudioHostEventKind::Playing {
                current_src: source.clone(),
            },
        ),
        PlaybackEngineEvent::Playing {
            current_src: source.clone(),
        }
    );
    assert_eq!(
        accepted(
            &bridge,
            AudioHostEventKind::Pause {
                current_src: source.clone(),
            },
        ),
        PlaybackEngineEvent::Pause {
            current_src: source.clone(),
        }
    );
    assert_eq!(
        accepted(
            &bridge,
            AudioHostEventKind::Waiting {
                current_src: source.clone(),
            },
        ),
        PlaybackEngineEvent::Waiting {
            current_src: source.clone(),
        }
    );
    assert_eq!(
        accepted(
            &bridge,
            AudioHostEventKind::Emptied {
                current_src: source.clone(),
            },
        ),
        PlaybackEngineEvent::Emptied {
            current_src: source.clone(),
        }
    );
    assert_eq!(
        accepted(
            &bridge,
            AudioHostEventKind::TimeUpdate {
                current_src: source.clone(),
                current_time: 12.25,
            },
        ),
        PlaybackEngineEvent::TimeUpdate {
            current_src: source.clone(),
            current_time: 12.25,
        }
    );
    assert_eq!(
        accepted(
            &bridge,
            AudioHostEventKind::DurationChange {
                current_src: source.clone(),
                duration: 180.0,
            },
        ),
        PlaybackEngineEvent::DurationChange {
            current_src: source.clone(),
            duration: 180.0,
        }
    );
    assert_eq!(
        accepted(
            &bridge,
            AudioHostEventKind::Ended {
                current_src: source.clone(),
            },
        ),
        PlaybackEngineEvent::Ended {
            current_src: source.clone(),
        }
    );
    assert_eq!(
        accepted(
            &bridge,
            AudioHostEventKind::Error {
                current_src: source.clone(),
                error_name: "NetworkError".to_owned(),
                message: "offline".to_owned(),
            },
        ),
        PlaybackEngineEvent::Error {
            current_src: source,
            message: "NetworkError: offline".to_owned(),
        }
    );
}

#[test]
fn stale_requests_and_abort_errors_are_dropped() {
    let mut bridge = active_bridge();
    assert_eq!(
        bridge.apply_effect(
            8,
            Some(&SessionEffect::SetResource {
                url: "https://media.test/next.mp3".to_owned(),
                autoplay: true,
            }),
        ),
        BridgeDispatch::Commands(vec![AudioHostCommand::Load {
            request_id: 8,
            url: "https://media.test/next.mp3".to_owned(),
            autoplay: true,
            start_time: 0.0,
        }])
    );

    assert_eq!(
        bridge.apply_effect(7, Some(&SessionEffect::Pause)),
        BridgeDispatch::Ignored(BridgeDropReason::ExpiredRequest)
    );
    assert_eq!(
        bridge.accept_event(AudioHostEvent {
            request_id: 7,
            event: AudioHostEventKind::Ended {
                current_src: "https://media.test/song.mp3".to_owned(),
            },
        }),
        BridgeEventResult::Ignored(BridgeDropReason::ExpiredRequest)
    );
    assert_eq!(
        bridge.accept_event(AudioHostEvent {
            request_id: 8,
            event: AudioHostEventKind::Error {
                current_src: "https://media.test/next.mp3".to_owned(),
                error_name: "AbortError".to_owned(),
                message: "interrupted by a newer load".to_owned(),
            },
        }),
        BridgeEventResult::Ignored(BridgeDropReason::AbortError)
    );
}

#[test]
fn stopped_requests_still_expire_older_load_commands() {
    let mut bridge = active_bridge();
    assert_eq!(
        bridge.apply_effect(7, Some(&SessionEffect::Stop)),
        BridgeDispatch::Commands(vec![AudioHostCommand::Stop { request_id: 7 }])
    );
    assert_eq!(
        bridge.apply_effect(
            6,
            Some(&SessionEffect::SetResource {
                url: "https://media.test/late.mp3".to_owned(),
                autoplay: true,
            }),
        ),
        BridgeDispatch::Ignored(BridgeDropReason::ExpiredRequest)
    );
}
