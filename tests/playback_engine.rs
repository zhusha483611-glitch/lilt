use lilt::playback::engine::{PlaybackEngineEvent, PlaybackEngineState};

#[test]
fn starting_a_request_resets_playback_state_and_preserves_start_position() {
    let mut state = PlaybackEngineState {
        request_id: 2,
        session_src: Some("old.mp3".into()),
        is_loading: false,
        is_playing: true,
        current_time: 42.0,
        duration: 180.0,
        error: Some("old failure".into()),
    };

    state.begin_request(3, 12.5);

    assert_eq!(state.request_id, 3);
    assert_eq!(state.session_src, None);
    assert!(state.is_loading);
    assert!(!state.is_playing);
    assert_eq!(state.current_time, 12.5);
    assert_eq!(state.duration, 0.0);
    assert_eq!(state.error, None);
}

#[test]
fn stale_requests_cannot_replace_the_active_source_or_apply_old_events() {
    let mut state = PlaybackEngineState::default();
    state.begin_request(7, 0.0);
    assert!(!state.set_session_source(6, "old.mp3"));
    assert!(state.set_session_source(7, "new.mp3"));

    assert!(!state.apply_event(PlaybackEngineEvent::Playing {
        current_src: "old.mp3".into(),
    }));
    assert!(!state.is_playing);
    assert!(state.apply_event(PlaybackEngineEvent::Playing {
        current_src: "new.mp3".into(),
    }));
    assert!(state.is_playing);
}

#[test]
fn an_error_stops_the_current_session_and_successful_playback_clears_it() {
    let mut state = PlaybackEngineState::default();
    state.begin_request(1, 0.0);
    state.set_session_source(1, "track.mp3");
    state.apply_event(PlaybackEngineEvent::Waiting {
        current_src: "track.mp3".into(),
    });
    state.apply_event(PlaybackEngineEvent::Error {
        current_src: "track.mp3".into(),
        message: "network error".into(),
    });

    assert!(!state.is_loading);
    assert!(!state.is_playing);
    assert_eq!(state.error.as_deref(), Some("network error"));

    state.apply_event(PlaybackEngineEvent::Playing {
        current_src: "track.mp3".into(),
    });
    assert!(state.is_playing);
    assert!(!state.is_loading);
    assert_eq!(state.error, None);
}

#[test]
fn pause_waiting_end_and_position_events_match_player_core_transitions() {
    let mut state = PlaybackEngineState::default();
    state.begin_request(1, 4.0);
    state.set_session_source(1, "track.mp3");
    state.apply_event(PlaybackEngineEvent::Playing {
        current_src: "track.mp3".into(),
    });

    state.apply_event(PlaybackEngineEvent::TimeUpdate {
        current_src: "track.mp3".into(),
        current_time: 19.0,
    });
    state.apply_event(PlaybackEngineEvent::DurationChange {
        current_src: "track.mp3".into(),
        duration: 240.0,
    });
    assert_eq!(state.current_time, 19.0);
    assert_eq!(state.duration, 240.0);

    state.apply_event(PlaybackEngineEvent::Waiting {
        current_src: "track.mp3".into(),
    });
    assert!(state.is_loading);
    state.apply_event(PlaybackEngineEvent::Pause {
        current_src: "track.mp3".into(),
    });
    assert!(!state.is_playing);
    assert!(state.is_loading);

    state.apply_event(PlaybackEngineEvent::Ended {
        current_src: "track.mp3".into(),
    });
    assert!(!state.is_loading);
    assert!(!state.is_playing);
}

#[test]
fn seek_updates_the_requested_position_without_changing_playback_state() {
    let mut state = PlaybackEngineState::default();
    state.begin_request(1, 0.0);
    state.set_session_source(1, "track.mp3");
    state.apply_event(PlaybackEngineEvent::Playing {
        current_src: "track.mp3".into(),
    });

    state.seek(33.5);

    assert_eq!(state.current_time, 33.5);
    assert!(state.is_playing);
    assert_eq!(state.session_src.as_deref(), Some("track.mp3"));
}
