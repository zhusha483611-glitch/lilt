use lilt::playback::sleep_timer::{SleepTimerMode, SleepTimerState};

#[test]
fn starting_timer_replaces_previous_timer_and_rounds_with_a_sixty_second_floor() {
    let state = SleepTimerState::default().start_timer(10_000.0, 61.6);

    assert_eq!(state.mode, Some(SleepTimerMode::Timer));
    assert_eq!(state.end_at_ms, Some(72_000.0));
    assert_eq!(state.remaining_seconds, 62.0);

    let replacement = state.start_timer(20_000.0, 0.0);
    assert_eq!(replacement.end_at_ms, Some(80_000.0));
    assert_eq!(replacement.remaining_seconds, 60.0);
}

#[test]
fn timer_rounding_matches_javascript_at_the_half_second_boundary() {
    let state = SleepTimerState::default().start_timer(1_000.0, 60.5);

    assert_eq!(state.remaining_seconds, 61.0);
    assert_eq!(state.end_at_ms, Some(62_000.0));
}

#[test]
fn countdown_rounds_up_remaining_seconds_and_stops_at_zero() {
    let state = SleepTimerState::default().start_timer(100_000.0, 60.0);

    assert_eq!(state.countdown_at(100_001.0), 60.0);
    assert_eq!(state.countdown_at(101_001.0), 59.0);
    assert_eq!(state.countdown_at(159_999.0), 1.0);
    assert_eq!(state.countdown_at(160_000.0), 0.0);
    assert_eq!(state.countdown_at(200_000.0), 0.0);
}

#[test]
fn song_end_mode_clears_countdown_and_only_stops_when_song_ends() {
    let state = SleepTimerState::default()
        .start_timer(100_000.0, 120.0)
        .stop_after_current_song();

    assert_eq!(state.mode, Some(SleepTimerMode::SongEnd));
    assert_eq!(state.end_at_ms, None);
    assert_eq!(state.remaining_seconds, 0.0);
    assert!(state.stops_after_song_end());
}

#[test]
fn stopping_timer_resets_mode_deadline_and_countdown() {
    let state = SleepTimerState::default()
        .start_timer(100_000.0, 120.0)
        .stop();

    assert_eq!(state, SleepTimerState::default());
    assert!(!state.stops_after_song_end());
}
