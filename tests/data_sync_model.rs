use lilt::model::data_sync::{
    DataSyncConfig, DataSyncConflictResolutionMode, DataSyncMode, DataSyncSnapshot, DataSyncStatus,
};
use serde_json::json;

#[test]
fn snapshot_round_trip_keeps_nested_unknown_user_data_and_optional_fields() {
    let snapshot = json!({
        "revision": 2,
        "sourceId": "device-a",
        "sourceName": "Laptop",
        "updatedAt": 42,
        "data": {
            "user": {
                "favorites": [{"id":"s1", "futureSongField":{"x":1}}],
                "playlists": [], "onlinePlaylists": [], "recentlyPlayed": [], "playHistory": [],
                "playlistSectionOrder": ["custom", "local", "online"]
            },
            "feature": {"dislikeRules":"", "searchHistory":["term"]},
            "ui": {
                "theme":"dark", "fontFamily":"", "customFontDataUrl":"",
                "closeBehavior":"ask", "backgroundSettings":{"future":{"enabled":true}},
                "lyricsPlayerMode":"default", "playerBackdropMode":"dynamic"
            },
            "download": {
                "downloadFileNameRuleEnabled":false, "downloadFileNameParts":["artist","title"],
                "downloadFileNameSeparator":"-", "saveExternalMetadataFiles":false
            },
            "sourceSwitch": {
                "enabled":true, "rememberToggleChoices":true,
                "stages":[{"id":"origin","enabled":true}], "platformOrder":["kuwo"],
                "platformEnabled":{"kuwo":true}, "scriptOrder":[], "scriptEnabled":{}
            }
        }
    });
    let parsed: DataSyncSnapshot = serde_json::from_value(snapshot.clone()).unwrap();
    assert_eq!(parsed.data.ui.global_font_size, None);
    let encoded = serde_json::to_value(parsed).unwrap();
    assert_eq!(encoded["revision"].as_f64(), snapshot["revision"].as_f64());
    assert_eq!(
        encoded["updatedAt"].as_f64(),
        snapshot["updatedAt"].as_f64()
    );
    assert_eq!(encoded["data"], snapshot["data"]);
}

#[test]
fn status_preserves_null_error_and_all_wire_enum_literals() {
    let status_json = json!({
        "available":true, "enabled":false, "mode":"client", "autoResolveSyncConflicts":true,
        "conflictResolutionMode":"overwrite_remote_local", "serverRunning":false,
        "clientConnected":true, "serverPort":23332, "serverAddresses":["http://host:23332"],
        "clientHost":"http://host:23332", "connectionCode":"123456", "revision":7,
        "deviceId":"device-a", "deviceName":"Laptop", "connectedDevices":[],
        "trustedDevices":[], "lastError":null
    });
    let status: DataSyncStatus = serde_json::from_value(status_json.clone()).unwrap();
    assert_eq!(status.last_error, None);
    let encoded = serde_json::to_value(status).unwrap();
    assert_eq!(
        encoded["serverPort"].as_f64(),
        status_json["serverPort"].as_f64()
    );
    assert_eq!(
        encoded["revision"].as_f64(),
        status_json["revision"].as_f64()
    );
    assert_eq!(encoded["conflictResolutionMode"], "overwrite_remote_local");
    assert!(encoded["lastError"].is_null());
    assert_eq!(
        serde_json::to_value(DataSyncMode::Server).unwrap(),
        "server"
    );
    for literal in [
        "merge_local_remote",
        "merge_remote_local",
        "overwrite_local_remote",
        "overwrite_remote_local",
    ] {
        let mode: DataSyncConflictResolutionMode = serde_json::from_value(json!(literal)).unwrap();
        assert_eq!(serde_json::to_value(mode).unwrap(), literal);
    }
}

#[test]
fn config_models_both_existing_port_values_without_redefining_defaults() {
    for port in [9527, 23332] {
        let json = json!({
            "enabled":false, "mode":"server", "autoResolveSyncConflicts":false,
            "conflictResolutionMode":"merge_local_remote", "serverPort":port,
            "clientHost":format!("http://127.0.0.1:{port}"), "connectionCode":""
        });
        let config: DataSyncConfig = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(config.server_port, port as f64);
        assert_eq!(
            serde_json::to_value(config).unwrap()["serverPort"].as_f64(),
            Some(port as f64)
        );
    }
}
