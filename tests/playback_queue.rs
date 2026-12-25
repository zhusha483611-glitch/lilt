use lilt::model::player::PlayMode;
use lilt::playback::queue::{NextSelection, next_song, previous_song, song_ended};

#[test]
fn sequence_and_loop_advance_and_wrap_the_queue() {
    for mode in [PlayMode::Sequence, PlayMode::Loop] {
        assert_eq!(
            next_song(3, Some(1), &mode, None),
            Some(NextSelection::QueueIndex(2))
        );
        assert_eq!(
            next_song(3, Some(2), &mode, None),
            Some(NextSelection::QueueIndex(0))
        );
        assert_eq!(previous_song(3, Some(0), &mode, None), Some(2));
        assert_eq!(previous_song(3, None, &mode, None), Some(2));
    }
}

#[test]
fn sequence_and_loop_start_at_the_first_song_when_current_song_is_not_in_queue() {
    for mode in [PlayMode::Sequence, PlayMode::Loop] {
        assert_eq!(
            next_song(3, None, &mode, None),
            Some(NextSelection::QueueIndex(0))
        );
        assert_eq!(
            next_song(3, Some(3), &mode, None),
            Some(NextSelection::QueueIndex(0))
        );
    }
}

#[test]
fn empty_queue_has_no_next_or_previous_song() {
    for mode in [
        PlayMode::Sequence,
        PlayMode::Loop,
        PlayMode::Single,
        PlayMode::Shuffle,
    ] {
        assert_eq!(next_song(0, None, &mode, Some(0)), None);
        assert_eq!(previous_song(0, None, &mode, Some(0)), None);
        assert_eq!(song_ended(0, None, &mode, false, Some(0)), None);
    }
}

#[test]
fn single_mode_repeats_current_song_or_keeps_external_current_song() {
    let mode = PlayMode::Single;

    assert_eq!(
        next_song(3, Some(1), &mode, None),
        Some(NextSelection::QueueIndex(1))
    );
    assert_eq!(
        next_song(3, None, &mode, None),
        Some(NextSelection::KeepCurrentSong)
    );
    assert_eq!(previous_song(3, Some(1), &mode, None), Some(1));
    assert_eq!(previous_song(3, None, &mode, None), Some(0));
}

#[test]
fn shuffle_next_uses_selected_index_even_when_it_is_the_current_song() {
    let mode = PlayMode::Shuffle;

    assert_eq!(
        next_song(3, Some(1), &mode, Some(1)),
        Some(NextSelection::QueueIndex(1))
    );
    assert_eq!(
        next_song(3, Some(1), &mode, Some(2)),
        Some(NextSelection::QueueIndex(2))
    );
    assert_eq!(next_song(3, Some(1), &mode, None), None);
    assert_eq!(next_song(3, Some(1), &mode, Some(3)), None);
}

#[test]
fn shuffle_previous_only_uses_an_available_history_entry() {
    let mode = PlayMode::Shuffle;

    assert_eq!(previous_song(3, Some(2), &mode, Some(0)), Some(0));
    assert_eq!(previous_song(3, Some(2), &mode, None), None);
    assert_eq!(previous_song(3, Some(2), &mode, Some(3)), None);
}

#[test]
fn ended_advances_by_play_mode_unless_sleep_timer_stops_at_song_end() {
    assert_eq!(
        song_ended(3, Some(1), &PlayMode::Sequence, false, None),
        Some(NextSelection::QueueIndex(2))
    );
    assert_eq!(
        song_ended(3, Some(1), &PlayMode::Single, false, None),
        Some(NextSelection::QueueIndex(1))
    );
    assert_eq!(
        song_ended(3, Some(1), &PlayMode::Sequence, true, None),
        None
    );
}
