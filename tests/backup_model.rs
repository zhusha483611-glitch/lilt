use lilt::model::backup::{BackupItemKey, WebDavBackupData};
use serde_json::json;

#[test]
fn webdav_backup_preserves_nested_public_json_contract() {
    let raw = json!({
        "schemaVersion": 1,
        "createdAt": "2026-12-24T00:00:00.000Z",
        "appVersion": "1.3.8",
        "platform": "linux",
        "includedItems": ["onlineFavorites", "lxSources"],
        "summary": {
            "localFavoritesCount": 0,
            "localPlaylistsCount": 0,
            "onlineFavoritesCount": 1,
            "onlinePlaylistsCount": 0,
            "collectedOnlinePlaylistsCount": 0,
            "customOnlinePlaylistsCount": 0,
            "settingsCount": 1,
            "lxSourceCount": 1,
            "hasNeteaseCookie": false
        },
        "data": {
            "localFavoriteSongIds": [],
            "localPlaylists": [{"legacyField": [1, true, null]}],
            "onlineFavorites": [{"source":"wy","songId":"42","addedAtMs":123,"name":null}],
            "onlinePlaylists": [{
                "id":"local-1","name":"Mix","songs":[],"createdAtMs":123,"updatedAtMs":456,
                "description":null,"externalSource":"tx","externalType":"playlist","externalId":"p-1"
            }],
            "settings": [{"key":"theme","type":"string","value":"dark"}],
            "neteaseCookie": null,
            "lxSources": [{
                "id":"lx-1","info":{"name":"source","rawScript":"module.exports = {}"},
                "addedAt":"2026-12-24T00:00:00.000Z","isActive":true,"allowShowUpdateAlert":true
            }],
            "activeLxSourceId":"lx-1"
        }
    });
    let parsed: WebDavBackupData = serde_json::from_value(raw.clone()).unwrap();

    assert_eq!(parsed.data.online_favorites[0].name, Some(None));
    assert_eq!(parsed.data.online_playlists[0].description, Some(None));
    assert_eq!(
        parsed.data.local_playlists[0]["legacyField"][2],
        serde_json::Value::Null
    );
    let serialized = serde_json::to_value(parsed).unwrap();
    assert_eq!(serialized["schemaVersion"], raw["schemaVersion"]);
    assert_eq!(serialized["includedItems"], raw["includedItems"]);
    assert_eq!(serialized["summary"], raw["summary"]);
    assert_eq!(
        serialized["data"]["localPlaylists"],
        raw["data"]["localPlaylists"]
    );
    assert_eq!(serialized["data"]["onlineFavorites"][0]["source"], "wy");
    assert_eq!(
        serialized["data"]["onlineFavorites"][0]["name"],
        serde_json::Value::Null
    );
    assert_eq!(
        serialized["data"]["onlineFavorites"][0]["addedAtMs"].as_f64(),
        Some(123.0)
    );
    assert_eq!(
        serialized["data"]["onlinePlaylists"][0]["description"],
        serde_json::Value::Null
    );
    assert_eq!(serialized["data"]["neteaseCookie"], serde_json::Value::Null);
}

#[test]
fn backup_item_literals_and_missing_optional_fields_keep_their_json_shape() {
    assert_eq!(
        serde_json::to_value(BackupItemKey::NeteaseCookie).unwrap(),
        "neteaseCookie"
    );
    let minimal = json!({
        "schemaVersion": 1,
        "createdAt": "now",
        "appVersion": "1.3.8",
        "platform": "web",
        "data": {
            "localFavoriteSongIds": [], "localPlaylists": [], "onlineFavorites": [],
            "onlinePlaylists": [], "settings": [], "neteaseCookie": null,
            "lxSources": [], "activeLxSourceId": null
        }
    });
    let parsed: WebDavBackupData = serde_json::from_value(minimal.clone()).unwrap();
    let serialized = serde_json::to_value(parsed).unwrap();
    assert!(serialized.get("includedItems").is_none());
    assert!(serialized.get("summary").is_none());
    assert_eq!(serialized, minimal);

    let missing_nullable = json!({"source":"wy", "songId":"1", "addedAtMs":0});
    let song: lilt::model::backup::BackupSongRef =
        serde_json::from_value(missing_nullable).unwrap();
    assert!(song.name.is_none());
}

#[test]
fn included_items_preserves_missing_null_empty_and_explicit_values() {
    let mut raw = json!({
        "schemaVersion": 1, "createdAt": "now", "appVersion": "1.3.8", "platform": "web",
        "data": {
            "localFavoriteSongIds": [], "localPlaylists": [], "onlineFavorites": [],
            "onlinePlaylists": [], "settings": [], "neteaseCookie": null,
            "lxSources": [], "activeLxSourceId": null
        }
    });

    let missing: WebDavBackupData = serde_json::from_value(raw.clone()).unwrap();
    assert_eq!(missing.included_items, None);

    raw["includedItems"] = serde_json::Value::Null;
    let null: WebDavBackupData = serde_json::from_value(raw.clone()).unwrap();
    assert_eq!(null.included_items, Some(None));
    assert_eq!(
        serde_json::to_value(null).unwrap()["includedItems"],
        serde_json::Value::Null
    );

    raw["includedItems"] = json!([]);
    let empty: WebDavBackupData = serde_json::from_value(raw.clone()).unwrap();
    assert_eq!(empty.included_items, Some(Some(vec![])));
    assert_eq!(
        serde_json::to_value(empty).unwrap()["includedItems"],
        json!([])
    );

    raw["includedItems"] = json!(["lxSources"]);
    let explicit: WebDavBackupData = serde_json::from_value(raw.clone()).unwrap();
    assert_eq!(
        explicit.included_items,
        Some(Some(vec![BackupItemKey::LxSources]))
    );
    assert_eq!(
        serde_json::to_value(explicit).unwrap()["includedItems"],
        json!(["lxSources"])
    );
}

#[test]
fn legacy_backup_keeps_dynamic_collections_without_guessing_their_shapes() {
    let legacy = json!({
        "version": 2,
        "exportDate": "2026-12-24",
        "playlists": [{"old": {"shape": "unknown"}}],
        "favorites": ["one", {"another": true}],
        "settings": {"theme": "dark", "autoTemporarySourceSwitch": false}
    });
    let parsed: lilt::model::backup::LegacyLocalBackupData =
        serde_json::from_value(legacy.clone()).unwrap();
    assert_eq!(serde_json::to_value(parsed).unwrap(), legacy);
}
