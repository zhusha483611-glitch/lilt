use lilt::model::local_metadata::{
    LocalSongEmbeddedTags, LocalSongMetadataDetail, LocalSongMetadataRequest,
    LocalSongMetadataUpdatePayload,
};

#[test]
fn metadata_request_keeps_camel_case_and_omits_absent_options() {
    let stored = serde_json::json!({
        "filePath": "/music/track.flac",
        "rootFolderPath": "/music",
        "skipExternalFallback": true
    });
    let request: LocalSongMetadataRequest = serde_json::from_value(stored.clone()).unwrap();

    assert_eq!(serde_json::to_value(request).unwrap(), stored);
    let request = LocalSongMetadataRequest {
        file_path: "/music/track.flac".to_owned(),
        root_folder_path: None,
        skip_external_fallback: None,
    };
    let encoded = serde_json::to_value(request).unwrap();
    assert!(encoded.get("rootFolderPath").is_none());
    assert!(encoded.get("skipExternalFallback").is_none());
}

#[test]
fn embedded_tag_field_names_are_compatible() {
    let stored = serde_json::json!({
        "title": "Track",
        "albumArtist": "Album artist",
        "trackNo": 4,
        "trackTotal": 9,
        "lyrics": "[00:01.00]Line",
        "tlyric": "[00:01.00]翻译"
    });
    let tags: LocalSongEmbeddedTags = serde_json::from_value(stored.clone()).unwrap();

    assert_eq!(serde_json::to_value(tags).unwrap(), stored);
}

#[test]
fn metadata_detail_omits_unset_optional_fields() {
    let detail: LocalSongMetadataDetail = serde_json::from_value(serde_json::json!({
        "song": {
            "id": "local-1",
            "name": "Track",
            "artist": "Artist",
            "album": "Album",
            "duration": 100.0,
            "platform": "local"
        },
        "filePath": "/music/track.flac",
        "fileName": "track.flac",
        "directoryPath": "/music",
        "duration": 100.0,
        "tags": {}
    }))
    .unwrap();

    let encoded = serde_json::to_value(detail).unwrap();
    assert_eq!(encoded["filePath"], "/music/track.flac");
    assert!(encoded.get("cover").is_none());
    assert_eq!(encoded["tags"], serde_json::json!({}));
}

#[test]
fn metadata_update_keeps_inherited_fields_at_the_top_level() {
    let update = LocalSongMetadataUpdatePayload {
        request: LocalSongMetadataRequest {
            file_path: "/music/track.flac".to_owned(),
            root_folder_path: Some("/music".to_owned()),
            skip_external_fallback: Some(true),
        },
        tags: LocalSongEmbeddedTags {
            title: Some("Track".to_owned()),
            ..Default::default()
        },
    };
    let encoded = serde_json::to_value(update).unwrap();

    assert_eq!(encoded["filePath"], "/music/track.flac");
    assert_eq!(encoded["rootFolderPath"], "/music");
    assert_eq!(encoded["skipExternalFallback"], true);
    assert_eq!(encoded["tags"]["title"], "Track");
    assert!(encoded.get("request").is_none());
}
