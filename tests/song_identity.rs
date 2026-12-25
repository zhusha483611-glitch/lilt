use lilt::domain::song_identity::{
    SongIdentityInput, SongPlatform, get_song_identity_key, is_same_playable_song,
};

fn song(id: &str, platform: SongPlatform, local_path: Option<&str>) -> SongIdentityInput {
    SongIdentityInput {
        id: id.to_owned(),
        platform,
        local_path: local_path.map(str::to_owned),
    }
}

#[test]
fn local_path_is_the_identity_when_present() {
    let track = song("one", SongPlatform::Local, Some("/music/one.flac"));

    assert_eq!(
        get_song_identity_key(Some(&track)).as_deref(),
        Some("local:/music/one.flac")
    );
}

#[test]
fn local_song_without_path_uses_its_id() {
    let track = song("one", SongPlatform::Local, Some(""));

    assert_eq!(
        get_song_identity_key(Some(&track)).as_deref(),
        Some("local:one")
    );
}

#[test]
fn online_song_identity_ignores_local_path() {
    let track = song("one", SongPlatform::Netease, Some("/music/one.flac"));

    assert_eq!(
        get_song_identity_key(Some(&track)).as_deref(),
        Some("netease:one")
    );
}

#[test]
fn online_identity_includes_platform() {
    let netease = song("one", SongPlatform::Netease, None);
    let qq = song("one", SongPlatform::Qq, None);

    assert_eq!(
        get_song_identity_key(Some(&netease)).as_deref(),
        Some("netease:one")
    );
    assert!(!is_same_playable_song(Some(&netease), Some(&qq)));
}

#[test]
fn missing_or_empty_identity_is_not_equal() {
    let empty = song("", SongPlatform::Netease, None);
    let valid = song("one", SongPlatform::Netease, None);

    assert_eq!(get_song_identity_key(None), None);
    assert_eq!(get_song_identity_key(Some(&empty)), None);
    assert!(!is_same_playable_song(Some(&empty), Some(&valid)));
}

#[test]
fn matching_identity_is_equal() {
    let left = song("one", SongPlatform::Netease, None);
    let right = song("one", SongPlatform::Netease, None);

    assert!(is_same_playable_song(Some(&left), Some(&right)));
}

#[test]
fn identity_data_keeps_existing_json_field_names() {
    let track = song("one", SongPlatform::Local, Some("/music/one.flac"));
    let json = serde_json::to_value(track).unwrap();

    assert_eq!(json["id"], "one");
    assert_eq!(json["platform"], "local");
    assert_eq!(json["localPath"], "/music/one.flac");
    assert!(json.get("local_path").is_none());
}

#[test]
fn absent_optional_identity_fields_remain_omitted() {
    let track = song("one", SongPlatform::Netease, None);
    let json = serde_json::to_value(track).unwrap();

    assert!(json.get("localPath").is_none());
}

#[test]
fn identity_data_reads_existing_json_field_names() {
    let track: SongIdentityInput = serde_json::from_value(serde_json::json!({
        "id": "one",
        "platform": "local",
        "localPath": "/music/one.flac"
    }))
    .unwrap();

    assert_eq!(track.platform, SongPlatform::Local);
    assert_eq!(track.local_path.as_deref(), Some("/music/one.flac"));
}
