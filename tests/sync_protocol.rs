use lilt::sync::protocol::{
    DATA_SYNC_SOCKET_PATH, DataSyncWireMessage, ELECTRON_DEFAULT_DATA_SYNC_PORT,
    RENDERER_DEFAULT_DATA_SYNC_PORT, encode_wire_message, parse_wire_message,
};
use serde_json::json;

#[test]
fn snapshot_envelope_round_trips_unknown_user_payload_fields() {
    let input = json!({
        "type": "snapshot",
        "snapshot": {
            "revision": 4,
            "sourceId": "device-a",
            "sourceName": "Laptop",
            "updatedAt": 1234,
            "data": {
                "user": {
                    "favorites": [{"id":"42", "futureField":{"enabled":true}}],
                    "playlists": [], "onlinePlaylists": [], "recentlyPlayed": [], "playHistory": [],
                    "playlistSectionOrder": ["custom", "local", "online"]
                },
                "feature": {"dislikeRules":"", "searchHistory":[]},
                "ui": {"theme":"dark", "fontFamily":"", "customFontDataUrl":"", "closeBehavior":"ask", "backgroundSettings":{}, "lyricsPlayerMode":"default", "playerBackdropMode":"dynamic"},
                "download": {"downloadFileNameRuleEnabled":false, "downloadFileNameParts":["artist","title"], "downloadFileNameSeparator":"-", "saveExternalMetadataFiles":false},
                "sourceSwitch": {"enabled":true, "rememberToggleChoices":true, "stages":[], "platformOrder":[], "platformEnabled":{}, "scriptOrder":[], "scriptEnabled":{}}
            }
        }
    });

    let message = parse_wire_message(&input.to_string()).expect("parse snapshot");
    let encoded = encode_wire_message(&message).expect("encode snapshot");
    assert_eq!(&encoded[..8], "{\"type\":");
    let DataSyncWireMessage::Snapshot { snapshot } = message else {
        panic!("expected snapshot");
    };
    assert_eq!(
        snapshot.data.user.favorites[0]["futureField"]["enabled"],
        true
    );
}

#[test]
fn ping_and_pong_use_the_legacy_wire_literals() {
    assert_eq!(
        encode_wire_message(&DataSyncWireMessage::Ping).unwrap(),
        "{\"type\":\"ping\"}"
    );
    let pong = parse_wire_message(r#"{"type":"pong","at":42}"#).unwrap();
    assert_eq!(pong, DataSyncWireMessage::Pong { at: 42.0 });
}

#[test]
fn unknown_message_types_and_incomplete_snapshots_are_rejected() {
    assert!(parse_wire_message(r#"{"type":"future"}"#).is_err());
    assert!(parse_wire_message(r#"{"type":"snapshot","snapshot":{}}"#).is_err());
}

#[test]
fn compatibility_entry_points_remain_distinct() {
    assert_eq!(ELECTRON_DEFAULT_DATA_SYNC_PORT, 23332);
    assert_eq!(RENDERER_DEFAULT_DATA_SYNC_PORT, 9527);
    assert_eq!(DATA_SYNC_SOCKET_PATH, "/socket");
}
