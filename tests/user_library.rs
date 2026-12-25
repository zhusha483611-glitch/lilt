use lilt::library::{FavoriteSyncChange, UserLibraryState};
use lilt::model::catalog::Playlist;
use lilt::model::song::{Song, SongPlatform};

fn song(id: &str, platform: SongPlatform) -> Song {
    Song {
        id: id.to_owned(),
        name: id.to_owned(),
        artist: "Artist".to_owned(),
        artists: None,
        album: "Album".to_owned(),
        album_id: None,
        duration: 10.0,
        cover: None,
        url: None,
        lrc: None,
        platform,
        quality: None,
        lx: None,
        local_path: None,
        local_folder: None,
        local_file_size: None,
        local_modified_at: None,
        local_track_no: None,
        local_disc_no: None,
        replay_gain: None,
    }
}

fn playlist(id: &str, songs: Vec<Song>) -> Playlist {
    Playlist {
        id: id.to_owned(),
        name: id.to_owned(),
        description: None,
        cover: None,
        creator: None,
        song_count: songs.len() as u64,
        songs,
        play_count: None,
        platform: None,
        created_at: "2026-12-24T00:00:00.000Z".to_owned(),
        updated_at: "2026-12-24T00:00:00.000Z".to_owned(),
        is_public: false,
    }
}

#[test]
fn favorite_add_moves_song_to_front_and_records_online_sync_change() {
    let mut library = UserLibraryState::default();
    let first = song("one", SongPlatform::Netease);
    let second = song("two", SongPlatform::Netease);

    library.add_to_favorites(first.clone());
    library.add_to_favorites(second.clone());
    library.add_to_favorites(first.clone());

    assert_eq!(library.favorites, vec![first.clone(), second]);
    assert_eq!(
        library.favorite_sync_changes["netease:one"],
        FavoriteSyncChange::Add {
            song: Box::new(first)
        }
    );
    assert_eq!(
        serde_json::to_value(&library.favorite_sync_changes).unwrap()["netease:one"],
        serde_json::json!({
            "action": "add",
            "song": {
                "id": "one",
                "name": "one",
                "artist": "Artist",
                "album": "Album",
                "duration": 10.0,
                "platform": "netease"
            }
        })
    );
}

#[test]
fn local_favorites_are_separate_and_do_not_create_cloud_sync_changes() {
    let mut library = UserLibraryState::default();
    let track = song("local-one", SongPlatform::Local);

    library.add_to_favorites(track.clone());
    assert!(library.is_favorite("local-one", &SongPlatform::Local));
    assert!(library.favorites.is_empty());
    assert!(library.favorite_sync_changes.is_empty());

    library.remove_from_favorites("local-one", &SongPlatform::Local);
    assert!(!library.is_favorite("local-one", &SongPlatform::Local));
}

#[test]
fn removing_an_online_favorite_records_remove_for_remote_sync() {
    let mut library = UserLibraryState::default();
    library.remove_from_favorites("one", &SongPlatform::Qq);

    assert_eq!(
        library.favorite_sync_changes["qq:one"],
        FavoriteSyncChange::Remove
    );
}

#[test]
fn recent_and_history_lists_deduplicate_by_platform_and_keep_their_caps() {
    let mut library = UserLibraryState::default();
    for index in 0..51 {
        library.add_to_recently_played(song(&index.to_string(), SongPlatform::Netease));
    }
    library.add_to_recently_played(song("10", SongPlatform::Netease));
    for index in 0..201 {
        library.add_to_play_history(song(&index.to_string(), SongPlatform::Netease));
    }

    assert_eq!(library.recently_played.len(), 50);
    assert_eq!(library.recently_played[0].id, "10");
    assert_eq!(library.recently_played[1].id, "50");
    assert_eq!(library.play_history.len(), 200);
    assert_eq!(library.play_history[0].id, "200");
}

#[test]
fn playlist_add_remove_and_reorder_preserve_song_identity_and_counts() {
    let mut library = UserLibraryState {
        playlists: vec![playlist("first", vec![]), playlist("second", vec![])],
        ..UserLibraryState::default()
    };
    let track = song("one", SongPlatform::Netease);

    library.add_to_playlist("first", track.clone(), "2026-12-24T01:00:00.000Z");
    library.add_to_playlist("first", track.clone(), "2026-12-24T02:00:00.000Z");
    assert_eq!(library.playlists[0].song_count, 1);
    assert_eq!(library.playlists[0].updated_at, "2026-12-24T01:00:00.000Z");

    library.remove_from_playlist(
        "first",
        "one",
        &SongPlatform::Netease,
        "2026-12-24T03:00:00.000Z",
    );
    assert_eq!(library.playlists[0].song_count, 0);
    assert_eq!(library.playlists[0].cover.as_deref(), Some(""));

    library.reorder_playlists(0, 1);
    assert_eq!(library.playlists[0].id, "second");
    assert_eq!(library.playlists[1].id, "first");
}

#[test]
fn playlist_creation_keeps_custom_and_local_id_prefixes_and_copies_description() {
    let mut library = UserLibraryState::default();

    let custom = library.create_playlist("playlist_1", "Mix", Some("desc"), "now");
    let local = library.create_local_playlist("local_playlist_2", "Local", None, "now");

    assert_eq!(custom.name, "Mix");
    assert_eq!(custom.description.as_deref(), Some("desc"));
    assert!(custom.songs.is_empty());
    assert_eq!(local.description.as_deref(), Some(""));
    assert_eq!(library.playlists, vec![custom]);
    assert_eq!(library.local_playlists, vec![local]);
}
