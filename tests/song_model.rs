use lilt::model::song::{AudioQuality, LxSongQualityMeta, Platform, Song, SongPlatform};

#[test]
fn song_round_trips_with_existing_camel_case_fields() {
    let stored = serde_json::json!({
        "id": "local-1",
        "name": "Track",
        "artist": "Artist",
        "album": "Album",
        "duration": 215.5,
        "platform": "local",
        "localPath": "/music/track.flac",
        "quality": "flac24bit"
    });

    let song: Song = serde_json::from_value(stored.clone()).unwrap();
    let encoded = serde_json::to_value(song).unwrap();

    assert_eq!(encoded, stored);
}

#[test]
fn lx_metadata_preserves_type_and_underscored_types_fields() {
    let quality: LxSongQualityMeta = serde_json::from_value(serde_json::json!({
        "type": "320k",
        "size": "8.2 MB"
    }))
    .unwrap();
    let encoded = serde_json::to_value(quality).unwrap();

    assert_eq!(encoded["type"], "320k");
    assert_eq!(encoded["size"], "8.2 MB");
    assert!(encoded.get("quality").is_none());
}

#[test]
fn lx_quality_details_preserve_the_underscored_types_field() {
    let stored = serde_json::json!({
        "source": "wy",
        "_types": {
            "320k": {"size": "8 MB", "hash": "abc"}
        }
    });
    let meta: lilt::model::song::LxSongMeta = serde_json::from_value(stored.clone()).unwrap();

    assert_eq!(serde_json::to_value(meta).unwrap(), stored);
}

#[test]
fn platform_and_quality_literals_match_the_stored_contract() {
    assert_eq!(serde_json::to_value(Platform::Netease).unwrap(), "netease");
    assert_eq!(serde_json::to_value(SongPlatform::Local).unwrap(), "local");
    assert_eq!(serde_json::to_value(AudioQuality::Flac).unwrap(), "flac");
}
