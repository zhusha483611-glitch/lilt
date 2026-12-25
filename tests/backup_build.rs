use lilt::backup::BackupSelectionPatch;
use lilt::backup::build::build_webdav_backup_data;
use lilt::model::backup::{
    BackupLxSource, BackupOnlinePlaylist, BackupSongRef, WebDavBackupPayload,
};

fn payload() -> WebDavBackupPayload {
    WebDavBackupPayload {
        local_favorite_song_ids: vec![11.0],
        local_playlists: vec![serde_json::json!({"name": "Local"})],
        online_favorites: vec![BackupSongRef {
            source: "wy".to_owned(),
            song_id: "22".to_owned(),
            added_at_ms: 123.0,
            name: None,
            artist: None,
            album: None,
            cover: None,
            duration_ms: None,
        }],
        online_playlists: vec![BackupOnlinePlaylist {
            id: "p1".to_owned(),
            name: "Collected".to_owned(),
            description: None,
            songs: vec![],
            external_source: Some(Some("tx".to_owned())),
            external_type: Some(Some("playlist".to_owned())),
            external_id: Some(Some("42".to_owned())),
            created_at_ms: 10.0,
            updated_at_ms: 20.0,
        }],
        settings: vec![],
        netease_cookie: Some("cookie".to_owned()),
        lx_sources: vec![BackupLxSource {
            id: "lx1".to_owned(),
            info: lilt::model::backup::BackupLxScriptInfo {
                name: "Source".to_owned(),
                description: None,
                version: None,
                author: None,
                homepage: None,
                raw_script: "script".to_owned(),
            },
            added_at: "2026-12-24T00:00:00.000Z".to_owned(),
            is_active: true,
            allow_show_update_alert: true,
        }],
        active_lx_source_id: Some("lx1".to_owned()),
    }
}

#[test]
fn export_applies_selection_and_builds_metadata_and_summary() {
    let selection = BackupSelectionPatch {
        online_favorites: Some(false),
        online_playlists: Some(true),
        netease_cookie: Some(false),
        lx_sources: Some(true),
    };
    let backup = build_webdav_backup_data(
        payload(),
        Some(&selection),
        "1.3.8",
        "linux",
        "2026-12-24T12:34:56.789Z",
    )
    .unwrap();

    assert_eq!(backup.schema_version, 1);
    assert_eq!(backup.created_at, "2026-12-24T12:34:56.789Z");
    assert_eq!(backup.app_version, "1.3.8");
    assert_eq!(backup.platform, "linux");
    assert_eq!(
        backup
            .included_items
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .len(),
        2
    );
    assert!(backup.data.local_favorite_song_ids.is_empty());
    assert!(backup.data.local_playlists.is_empty());
    assert!(backup.data.settings.is_empty());
    assert!(backup.data.online_favorites.is_empty());
    assert_eq!(backup.data.online_playlists.len(), 1);
    assert!(backup.data.netease_cookie.is_none());
    assert_eq!(backup.data.lx_sources.len(), 1);
    let summary = backup.summary.unwrap();
    assert_eq!(summary.online_favorites_count, 0);
    assert_eq!(summary.online_playlists_count, 1);
    assert_eq!(summary.collected_online_playlists_count, 1);
    assert_eq!(summary.custom_online_playlists_count, 0);
    assert_eq!(summary.lx_source_count, 1);
    assert!(!summary.has_netease_cookie);
}

#[test]
fn export_defaults_to_all_items_and_rejects_an_empty_selection() {
    let backup = build_webdav_backup_data(payload(), None, "1.3.8", "web", "now").unwrap();
    assert_eq!(backup.data.online_favorites.len(), 1);
    assert_eq!(backup.data.online_playlists.len(), 1);
    assert_eq!(backup.data.netease_cookie.as_deref(), Some("cookie"));
    assert_eq!(backup.data.lx_sources.len(), 1);

    let empty = BackupSelectionPatch {
        online_favorites: Some(false),
        online_playlists: Some(false),
        netease_cookie: Some(false),
        lx_sources: Some(false),
    };
    assert_eq!(
        build_webdav_backup_data(payload(), Some(&empty), "1.3.8", "web", "now").unwrap_err(),
        "请至少选择一个备份项目",
    );
}
