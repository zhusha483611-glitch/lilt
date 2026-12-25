use lilt::playback::progress::PlaybackProgress;

#[test]
fn current_time_updates_at_or_after_the_250ms_throttle_boundary() {
    let mut progress = PlaybackProgress::default();

    assert!(!progress.set_current_time(1.0, 249.0));
    assert_eq!(progress.current_time, 0.0);
    assert!(progress.set_current_time(1.0, 250.0));
    assert_eq!(progress.current_time, 1.0);
    assert!(!progress.set_current_time(2.0, 499.0));
    assert!(progress.set_current_time(2.0, 500.0));
    assert_eq!(progress.current_time, 2.0);
}

#[test]
fn changing_duration_does_not_change_current_time_or_throttle_timestamp() {
    let mut progress = PlaybackProgress::default();
    assert!(progress.set_current_time(4.0, 250.0));

    progress.set_duration(180.0);

    assert_eq!(progress.current_time, 4.0);
    assert_eq!(progress.duration, 180.0);
    assert!(!progress.set_current_time(5.0, 499.0));
}

#[test]
fn set_progress_updates_both_values_and_restarts_throttle_window() {
    let mut progress = PlaybackProgress::default();
    progress.set_progress(30.0, 210.0, 1_000.0);

    assert_eq!(progress.current_time, 30.0);
    assert_eq!(progress.duration, 210.0);
    assert!(!progress.set_current_time(31.0, 1_249.0));
    assert!(progress.set_current_time(31.0, 1_250.0));
}

#[test]
fn reset_restores_optional_values_and_allows_an_immediate_update() {
    let mut progress = PlaybackProgress::default();
    progress.set_progress(30.0, 210.0, 1_000.0);
    progress.reset(Some(12.0), Some(90.0));

    assert_eq!(progress.current_time, 12.0);
    assert_eq!(progress.duration, 90.0);
    assert!(progress.set_current_time(13.0, 3_000.0));
}
