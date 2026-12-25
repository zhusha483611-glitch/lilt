use lilt::local_music::state::{LocalMusicState, LocalMusicTagPriority};
use lilt::model::song::{Song, SongPlatform};

fn song(id: &str, local_path: Option<&str>, url: Option<&str>) -> Song {
    Song {
        id: id.to_owned(),
        name: id.to_owned(),
        artist: String::new(),
        artists: None,
        album: String::new(),
        album_id: None,
        duration: 0.0,
        cover: None,
        url: url.map(str::to_owned),
        lrc: None,
        platform: SongPlatform::Local,
        quality: None,
        lx: None,
        local_path: local_path.map(str::to_owned),
        local_folder: None,
        local_file_size: None,
        local_modified_at: None,
        local_track_no: None,
        local_disc_no: None,
        replay_gain: None,
    }
}

#[test]
fn scan_transitions_preserve_previous_results_on_failure() {
    let mut state = LocalMusicState::default();
    let prior_song = song("old", Some("/music/old.mp3"), Some("file:///old"));
    state.complete_scan(
        vec!["/music".to_owned()],
        vec![prior_song.clone()],
        "before".to_owned(),
    );

    state.begin_scan();
    assert!(state.is_scanning);
    assert_eq!(state.scan_error, None);
    state.fail_scan("permission denied".to_owned());
    assert!(!state.is_scanning);
    assert_eq!(state.scan_error.as_deref(), Some("permission denied"));
    assert_eq!(state.songs, vec![prior_song]);
    assert_eq!(state.last_scanned_at.as_deref(), Some("before"));
}

#[test]
fn empty_scan_clears_library_and_scan_metadata() {
    let mut state = LocalMusicState::default();
    state.complete_scan(
        vec!["/music".to_owned()],
        vec![song("old", None, None)],
        "before".to_owned(),
    );
    state.clear_folders();
    assert!(state.folders.is_empty());
    assert!(state.songs.is_empty());
    assert!(!state.is_scanning);
    assert_eq!(state.last_scanned_at, None);
    assert_eq!(state.scan_error, None);
}

#[test]
fn tag_priority_defaults_to_embedded_first_and_can_change() {
    let mut state = LocalMusicState::default();
    assert_eq!(state.tag_priority, LocalMusicTagPriority::EmbeddedFirst);
    state.tag_priority = LocalMusicTagPriority::ExternalFirst;
    assert_eq!(state.tag_priority, LocalMusicTagPriority::ExternalFirst);
}

#[test]
fn replacing_song_keeps_existing_nonempty_url_and_requires_matching_local_identity() {
    let existing = song("old", Some("/music/a.mp3"), Some("file:///cached"));
    let mut state = LocalMusicState {
        songs: vec![existing],
        ..LocalMusicState::default()
    };
    let updated = song("new", Some("/music/a.mp3"), Some("file:///fresh"));
    assert!(state.replace_song(&updated));
    assert_eq!(state.songs[0].id, "new");
    assert_eq!(state.songs[0].url.as_deref(), Some("file:///cached"));
    assert!(!state.replace_song(&song("other", Some("/music/missing.mp3"), None)));
    assert_eq!(state.songs.len(), 1);
}

#[test]
fn persistence_matches_the_legacy_partialize_and_rehydrates_transient_defaults() {
    let state = LocalMusicState {
        folders: vec!["/music".to_owned()],
        songs: vec![song(
            "saved",
            Some("/music/saved.mp3"),
            Some("file:///saved"),
        )],
        is_scanning: true,
        last_scanned_at: Some("yesterday".to_owned()),
        scan_error: Some("temporary".to_owned()),
        tag_priority: LocalMusicTagPriority::ExternalFirst,
    };

    let persisted = serde_json::to_value(&state).unwrap();
    assert_eq!(
        persisted
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        ["folders", "lastScannedAt", "songs", "tagPriority"]
    );
    assert_eq!(persisted["tagPriority"], "external-first");

    let restored: LocalMusicState = serde_json::from_value(persisted).unwrap();
    assert!(!restored.is_scanning);
    assert_eq!(restored.scan_error, None);
    assert_eq!(restored.folders, state.folders);
    assert_eq!(restored.songs, state.songs);
    assert_eq!(restored.last_scanned_at, state.last_scanned_at);
    assert_eq!(restored.tag_priority, LocalMusicTagPriority::ExternalFirst);
}

#[test]
fn persistence_uses_legacy_defaults_for_missing_fields() {
    let restored: LocalMusicState = serde_json::from_value(serde_json::json!({})).unwrap();
    assert_eq!(restored, LocalMusicState::default());
}

#[test]
fn completed_scan_normalizes_and_sorts_the_returned_folder_list() {
    let mut state = LocalMusicState::default();
    state.complete_scan(
        vec![
            " /z-music ".to_owned(),
            "/a-music".to_owned(),
            "/z-music".to_owned(),
        ],
        Vec::new(),
        "now".to_owned(),
    );
    assert_eq!(state.folders, vec!["/a-music", "/z-music"]);
}

#[test]
fn replacing_song_spreads_updated_song_and_only_preserves_existing_url_when_truthy() {
    let mut state = LocalMusicState {
        songs: vec![song("old", Some("/music/a.mp3"), Some("file:///cached"))],
        ..LocalMusicState::default()
    };
    let mut updated = song("new", Some("/music/a.mp3"), Some("file:///fresh"));
    updated.artist = "New artist only".to_owned();

    assert!(state.replace_song(&updated));
    assert_eq!(state.songs[0].id, "new");
    assert_eq!(state.songs[0].artist, "New artist only");
    assert_eq!(state.songs[0].url.as_deref(), Some("file:///cached"));

    let mut empty_url_state = LocalMusicState {
        songs: vec![song("old", Some("/music/a.mp3"), Some(""))],
        ..LocalMusicState::default()
    };
    assert!(empty_url_state.replace_song(&updated));
    assert_eq!(
        empty_url_state.songs[0].url.as_deref(),
        Some("file:///fresh")
    );
}
