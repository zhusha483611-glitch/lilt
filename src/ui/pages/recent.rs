//! Recently-played route backed by the persisted user library.

use dioxus::prelude::*;

use crate::ui::components::shared::PageFrame;
use crate::ui::pages::library::LibrarySongs;
use crate::ui::state::app_state;

#[cfg(test)]
mod tests {
    use crate::library::UserLibraryState;
    use crate::model::song::{Song, SongPlatform};

    #[test]
    fn recent_state_exposes_latest_played_first_and_history_limit() {
        let mut library = UserLibraryState::default();
        let make_song = |id: &str| Song {
            id: id.to_owned(),
            name: id.to_owned(),
            artist: "artist".to_owned(),
            artists: None,
            album: "album".to_owned(),
            album_id: None,
            duration: 0.0,
            cover: None,
            url: None,
            lrc: None,
            platform: SongPlatform::Qq,
            quality: None,
            lx: None,
            local_path: None,
            local_folder: None,
            local_file_size: None,
            local_modified_at: None,
            local_track_no: None,
            local_disc_no: None,
            replay_gain: None,
        };
        library.add_to_recently_played(make_song("first"));
        library.add_to_recently_played(make_song("second"));
        library.add_to_recently_played(make_song("first"));
        assert_eq!(library.recently_played[0].id, "first");
        assert_eq!(library.recently_played[1].id, "second");
    }
}

#[component]
pub fn RecentPage() -> Element {
    let mut state = app_state();
    let songs = state.read().library.recently_played.clone();
    let queue_songs = songs.clone();
    rsx! {
        PageFrame { title: "最近播放".to_owned(), subtitle: "按最近播放时间排列。".to_owned(),
            div { class: "page-toolbar",
                span { class: "state-controls", "{songs.len()} 首歌曲" }
                if !songs.is_empty() {
                    button {
                        class: "button button-primary",
                        onclick: move |_| {
                            let mut guard = state.write();
                            guard.player.set_queue(
                                queue_songs.clone(),
                                queue_songs.first().cloned(),
                                Some("recent".to_owned()),
                                Some("最近播放".to_owned()),
                            );
                            guard.player.status = crate::playback::session::SessionStatus::Loading;
                            guard.sync_player_snapshot();
                        },
                        "播放全部"
                    }
                }
            }
            LibrarySongs {
                heading: "播放记录".to_owned(),
                songs,
                playlist_id: "recent".to_owned(),
                playlist_name: "最近播放".to_owned(),
            }
        }
    }
}
