use lilt::backup::parse::{parse_legacy_backup_data, parse_webdav_backup_data};
use serde_json::json;

#[test]
fn legacy_parse_keeps_the_original_object_when_a_legacy_marker_is_truthy() {
    let legacy = json!({
        "version": 2,
        "playlists": [{"legacyShape": {"unknown": true}}],
        "settings": {"theme": "dark"}
    });

    assert_eq!(parse_legacy_backup_data(&legacy), Some(legacy));
    assert_eq!(
        parse_legacy_backup_data(&json!({"exportDate":"today"})),
        Some(json!({"exportDate":"today"}))
    );
    assert_eq!(
        parse_legacy_backup_data(&json!({"version":0,"exportDate":""})),
        None
    );
    assert_eq!(parse_legacy_backup_data(&json!([])), None);
}

#[test]
fn current_backup_accepts_flat_legacy_aliases_and_normalizes_selected_fields() {
    let backup = parse_webdav_backup_data(
        &json!({
            "schemaVersion": "3.7",
            "includedItems": ["onlineFavorites", "future", "onlineFavorites"],
            "onlineFavorites": [
                {"platform":"qq", "id":"42", "addedAtMs":10, "duration":12.5},
                {"platform":"local", "id":"skip"},
                null
            ],
            "favorites": [{"source":"wy", "id":"fallback"}],
            "playlists": [
                {"id":"old-custom", "name":"Custom"},
                {"id":"list", "name":"Old", "sourceId":"remote", "songs":[]},
                {"id":"list", "name":"New", "sourceId":"remote", "songs":[]}
            ],
            "settings": [
                {"key":"theme", "type":"string", "value":"dark"},
                {"key":"", "type":"bool", "value":true}
            ],
            "neteaseCookie":" cookie ",
            "lxSources":[{"id":"lx", "info":{"name":"Source", "rawScript":" code "}}]
        }),
        100.0,
        "2026-12-24T00:00:00.000Z",
    )
    .unwrap();

    assert_eq!(backup.schema_version, 3);
    assert_eq!(
        backup.included_items,
        Some(Some(vec![
            lilt::model::backup::BackupItemKey::OnlineFavorites
        ]))
    );
    assert_eq!(backup.platform, "unknown");
    assert_eq!(backup.data.online_favorites.len(), 1);
    assert_eq!(backup.data.online_favorites[0].source, "tx");
    assert_eq!(backup.data.online_favorites[0].song_id, "42");
    assert_eq!(
        backup.data.online_favorites[0].duration_ms,
        Some(Some(12_500.0))
    );
    assert_eq!(backup.data.online_playlists.len(), 1);
    assert_eq!(backup.data.online_playlists[0].name, "New");
    assert_eq!(backup.data.settings.len(), 1);
    assert_eq!(backup.data.netease_cookie.as_deref(), Some(" cookie "));
    assert_eq!(backup.data.lx_sources.len(), 1);
    assert_eq!(backup.summary.as_ref().unwrap().online_favorites_count, 1);
    assert_eq!(backup.summary.as_ref().unwrap().online_playlists_count, 1);
}

#[test]
fn nested_data_wins_and_included_item_presence_becomes_a_selection_list() {
    let nested = parse_webdav_backup_data(
        &json!({
            "data": {"localFavoriteSongIds":["10x", "-2", "bad"], "onlineFavorites":[], "onlinePlaylists":[], "settings":[], "lxSources":[]},
            "includedItems": null,
            "onlineFavorites":[{"source":"wy", "id":"ignored"}]
        }),
        500.0,
        "now",
    )
    .unwrap();
    assert_eq!(nested.schema_version, 1);
    assert_eq!(nested.created_at, "now");
    assert_eq!(nested.app_version, "");
    assert_eq!(nested.platform, "unknown");
    assert_eq!(nested.included_items, Some(Some(vec![])));
    assert_eq!(nested.data.local_favorite_song_ids, vec![10.0, -2.0]);
    assert!(nested.data.online_favorites.is_empty());

    let omitted = parse_webdav_backup_data(&json!({}), 500.0, "now").unwrap();
    assert_eq!(
        omitted.included_items,
        Some(Some(vec![
            lilt::model::backup::BackupItemKey::OnlineFavorites,
            lilt::model::backup::BackupItemKey::OnlinePlaylists,
            lilt::model::backup::BackupItemKey::NeteaseCookie,
            lilt::model::backup::BackupItemKey::LxSources,
        ]))
    );
}

#[test]
fn non_object_webdav_json_returns_the_existing_user_facing_error() {
    assert_eq!(
        parse_webdav_backup_data(&json!(null), 0.0, "now"),
        Err("备份文件不是合法 JSON 对象".to_owned())
    );
}

#[test]
fn schema_version_keeps_nonzero_negative_parse_int_results() {
    let backup = parse_webdav_backup_data(&json!({"schemaVersion": "-2tail"}), 0.0, "now").unwrap();
    assert_eq!(backup.schema_version, -2);
}
