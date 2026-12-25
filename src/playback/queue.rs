use crate::model::player::PlayMode;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NextSelection {
    QueueIndex(usize),
    KeepCurrentSong,
}

pub fn next_song(
    playlist_len: usize,
    current_index: Option<usize>,
    play_mode: &PlayMode,
    shuffle_index: Option<usize>,
) -> Option<NextSelection> {
    if playlist_len == 0 {
        return None;
    }

    match play_mode {
        PlayMode::Sequence | PlayMode::Loop => Some(NextSelection::QueueIndex(
            current_index
                .filter(|index| *index < playlist_len)
                .map_or(0, |index| (index + 1) % playlist_len),
        )),
        PlayMode::Single => Some(match current_index.filter(|index| *index < playlist_len) {
            Some(index) => NextSelection::QueueIndex(index),
            None => NextSelection::KeepCurrentSong,
        }),
        PlayMode::Shuffle => shuffle_index
            .filter(|index| *index < playlist_len)
            .map(NextSelection::QueueIndex),
    }
}

pub fn previous_song(
    playlist_len: usize,
    current_index: Option<usize>,
    play_mode: &PlayMode,
    shuffle_history_index: Option<usize>,
) -> Option<usize> {
    if playlist_len == 0 {
        return None;
    }

    match play_mode {
        PlayMode::Sequence | PlayMode::Loop => Some(
            current_index
                .filter(|index| *index < playlist_len)
                .map_or(playlist_len - 1, |index| {
                    if index == 0 {
                        playlist_len - 1
                    } else {
                        index - 1
                    }
                }),
        ),
        PlayMode::Single => Some(
            current_index
                .filter(|index| *index < playlist_len)
                .unwrap_or(0),
        ),
        PlayMode::Shuffle => shuffle_history_index.filter(|index| *index < playlist_len),
    }
}

pub fn song_ended(
    playlist_len: usize,
    current_index: Option<usize>,
    play_mode: &PlayMode,
    stop_after_current_song: bool,
    shuffle_index: Option<usize>,
) -> Option<NextSelection> {
    if stop_after_current_song {
        return None;
    }

    next_song(playlist_len, current_index, play_mode, shuffle_index)
}
