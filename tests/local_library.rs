use lilt::local_music::library::{normalize_folders, replace_local_song};
use lilt::model::song::{Song, SongPlatform};

fn song(id: &str, path: Option<&str>, url: Option<&str>, name: &str) -> Song {
    Song {
        id: id.to_owned(),
        name: name.to_owned(),
        artist: "artist".to_owned(),
        artists: None,
        album: "album".to_owned(),
        album_id: None,
        duration: 1.0,
        cover: None,
        url: url.map(str::to_owned),
        lrc: None,
        platform: SongPlatform::Local,
        quality: None,
        lx: None,
        local_path: path.map(str::to_owned),
        local_folder: None,
        local_file_size: None,
        local_modified_at: None,
        local_track_no: None,
        local_disc_no: None,
        replay_gain: None,
    }
}

#[test]
fn folder_normalization_trims_discards_empty_and_keeps_first_duplicate() {
    assert_eq!(
        normalize_folders(&[
            " /music ".to_owned(),
            "".to_owned(),
            " /music".to_owned(),
            "/other".to_owned(),
            "   ".to_owned(),
        ]),
        ["/music", "/other"]
    );
}

#[test]
fn replacing_song_matches_only_local_song_with_same_path_and_preserves_existing_url() {
    let songs = vec![song(
        "old",
        Some("/music/a.flac"),
        Some("file:///cached"),
        "Old",
    )];
    let incoming = song("new", Some("/music/a.flac"), Some("file:///fresh"), "New");

    let replaced = replace_local_song(&songs, &incoming).unwrap();

    assert_eq!(replaced[0].id, "new");
    assert_eq!(replaced[0].name, "New");
    assert_eq!(replaced[0].url.as_deref(), Some("file:///cached"));
}

#[test]
fn replacing_song_uses_new_url_when_existing_url_is_empty_or_missing() {
    let incoming = song("new", Some("/music/a.flac"), Some("file:///fresh"), "New");

    for existing_url in [None, Some("")] {
        let songs = vec![song("old", Some("/music/a.flac"), existing_url, "Old")];
        let replaced = replace_local_song(&songs, &incoming).unwrap();
        assert_eq!(replaced[0].url.as_deref(), Some("file:///fresh"));
    }
}

#[test]
fn replacement_preserves_existing_optional_fields_when_incoming_fields_are_absent() {
    let mut existing = song("old", Some("/music/a.flac"), Some("file:///old"), "Old");
    existing.cover = Some("cover.jpg".to_owned());
    existing.lrc = Some("[00:01] lyric".to_owned());
    existing.replay_gain = Some(lilt::model::song::SongReplayGain {
        track_gain_db: Some(-5.0),
        track_peak: None,
        album_gain_db: None,
        album_peak: None,
    });
    let incoming = song("new", Some("/music/a.flac"), Some("file:///new"), "New");

    let replaced = replace_local_song(&[existing], &incoming).unwrap();

    assert_eq!(replaced[0].cover.as_deref(), Some("cover.jpg"));
    assert_eq!(replaced[0].lrc.as_deref(), Some("[00:01] lyric"));
    assert_eq!(
        replaced[0]
            .replay_gain
            .as_ref()
            .and_then(|value| value.track_gain_db),
        Some(-5.0)
    );
}

#[test]
fn replacing_song_without_matching_local_path_returns_none() {
    let songs = vec![song("one", Some("/music/a.flac"), None, "One")];
    assert!(replace_local_song(&songs, &song("two", Some("/music/b.flac"), None, "Two")).is_none());
    assert!(replace_local_song(&songs, &song("two", None, None, "Two")).is_none());
}

#[test]
fn replacement_does_not_match_non_local_song_by_local_path() {
    let mut online = song("one", Some("/music/a.flac"), None, "One");
    online.platform = SongPlatform::Netease;
    let songs = vec![online];

    assert!(replace_local_song(&songs, &song("two", Some("/music/a.flac"), None, "Two")).is_none());
}
