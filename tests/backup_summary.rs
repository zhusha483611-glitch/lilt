use lilt::backup::summary::{
    build_summary, count_backup_entries, get_included_selection, resolve_backup_fallback_platform,
};
use lilt::model::backup::{
    BackupItemKey, BackupLxSource, BackupOnlinePlaylist, BackupPreferenceEntry,
    BackupPreferenceValue, BackupPreferenceValueType, BackupSelection, BackupSongRef,
    WebDavBackupData, WebDavBackupPayload, WebDavBackupSummary,
};
use lilt::model::song::Platform;

fn backup(data: WebDavBackupPayload) -> WebDavBackupData {
    WebDavBackupData {
        schema_version: 1,
        created_at: "2026-12-24".to_owned(),
        app_version: "1.3.8".to_owned(),
        platform: "linux".to_owned(),
        included_items: None,
        summary: None,
        data,
    }
}

fn payload() -> WebDavBackupPayload {
    WebDavBackupPayload {
        local_favorite_song_ids: vec![],
        local_playlists: vec![],
        online_favorites: vec![],
        online_playlists: vec![],
        settings: vec![],
        netease_cookie: None,
        lx_sources: vec![],
        active_lx_source_id: None,
    }
}

#[test]
fn missing_selection_means_all_and_explicit_empty_selection_means_none() {
    let mut all = backup(payload());
    assert_eq!(
        get_included_selection(&all),
        BackupSelection {
            online_favorites: true,
            online_playlists: true,
            netease_cookie: true,
            lx_sources: true,
        }
    );

    all.included_items = Some(Some(vec![]));
    assert_eq!(
        get_included_selection(&all),
        BackupSelection {
            online_favorites: false,
            online_playlists: false,
            netease_cookie: false,
            lx_sources: false,
        }
    );

    all.included_items = Some(None);
    assert_eq!(
        get_included_selection(&all),
        BackupSelection {
            online_favorites: false,
            online_playlists: false,
            netease_cookie: false,
            lx_sources: false,
        }
    );

    all.included_items = Some(Some(vec![
        BackupItemKey::LxSources,
        BackupItemKey::OnlineFavorites,
        BackupItemKey::LxSources,
    ]));
    assert_eq!(
        get_included_selection(&all),
        BackupSelection {
            online_favorites: true,
            online_playlists: false,
            netease_cookie: false,
            lx_sources: true,
        }
    );
}

#[test]
fn summary_counts_collected_playlists_and_nonblank_cookie_like_legacy() {
    let mut data = payload();
    data.online_favorites.push(BackupSongRef {
        source: "wy".to_owned(),
        song_id: "1".to_owned(),
        added_at_ms: 0.0,
        name: None,
        artist: None,
        album: None,
        cover: None,
        duration_ms: None,
    });
    let playlist = |external_source, external_id| BackupOnlinePlaylist {
        id: "list".to_owned(),
        name: "mix".to_owned(),
        description: None,
        songs: vec![],
        external_source: Some(external_source),
        external_type: None,
        external_id: Some(external_id),
        created_at_ms: 0.0,
        updated_at_ms: 0.0,
    };
    data.online_playlists = vec![
        playlist(Some("tx".to_owned()), Some("id".to_owned())),
        playlist(Some("".to_owned()), Some("id".to_owned())),
        playlist(Some("tx".to_owned()), Some("".to_owned())),
    ];
    data.settings.push(BackupPreferenceEntry {
        key: "theme".to_owned(),
        value_type: BackupPreferenceValueType::String,
        value: BackupPreferenceValue::String("dark".to_owned()),
    });
    data.lx_sources.push(BackupLxSource {
        id: "lx".to_owned(),
        info: lilt::model::backup::BackupLxScriptInfo {
            name: "source".to_owned(),
            description: None,
            version: None,
            author: None,
            homepage: None,
            raw_script: "module.exports = {}".to_owned(),
        },
        added_at: "now".to_owned(),
        is_active: true,
        allow_show_update_alert: true,
    });
    data.netease_cookie = Some(" cookie ".to_owned());

    let summary = build_summary(&data);
    assert_eq!(summary.local_favorites_count, 0);
    assert_eq!(summary.local_playlists_count, 0);
    assert_eq!(summary.online_favorites_count, 1);
    assert_eq!(summary.online_playlists_count, 3);
    assert_eq!(summary.collected_online_playlists_count, 1);
    assert_eq!(summary.custom_online_playlists_count, 2);
    assert_eq!(summary.settings_count, 1);
    assert_eq!(summary.lx_source_count, 1);
    assert!(summary.has_netease_cookie);
}

#[test]
fn entry_count_uses_given_summary_or_computed_summary_and_only_selected_categories() {
    let mut data = payload();
    data.online_favorites.push(BackupSongRef {
        source: "wy".to_owned(),
        song_id: "1".to_owned(),
        added_at_ms: 0.0,
        name: None,
        artist: None,
        album: None,
        cover: None,
        duration_ms: None,
    });
    data.online_playlists.push(BackupOnlinePlaylist {
        id: "list".to_owned(),
        name: "mix".to_owned(),
        description: None,
        songs: vec![],
        external_source: None,
        external_type: None,
        external_id: None,
        created_at_ms: 0.0,
        updated_at_ms: 0.0,
    });
    data.netease_cookie = Some("cookie".to_owned());
    let mut value = backup(data);
    assert_eq!(count_backup_entries(&value), 3);
    value.summary = Some(WebDavBackupSummary {
        local_favorites_count: 100,
        local_playlists_count: 200,
        online_favorites_count: 3,
        online_playlists_count: 4,
        collected_online_playlists_count: 0,
        custom_online_playlists_count: 4,
        settings_count: 90,
        lx_source_count: 5,
        has_netease_cookie: false,
    });
    assert_eq!(count_backup_entries(&value), 12);
}

#[test]
fn fallback_platform_uses_preference_then_favorite_then_collected_playlist_then_netease() {
    let mut data = payload();
    data.online_favorites.push(BackupSongRef {
        source: "kg".to_owned(),
        song_id: "1".to_owned(),
        added_at_ms: 0.0,
        name: None,
        artist: None,
        album: None,
        cover: None,
        duration_ms: None,
    });
    let mut value = backup(data);
    assert_eq!(resolve_backup_fallback_platform(&value), Platform::Kugou);

    value.data.settings.push(BackupPreferenceEntry {
        key: "discovery_last_platform_v1".to_owned(),
        value_type: BackupPreferenceValueType::String,
        value: BackupPreferenceValue::String(" tx ".to_owned()),
    });
    assert_eq!(resolve_backup_fallback_platform(&value), Platform::Qq);

    value.data.settings[0].value = BackupPreferenceValue::String("unsupported".to_owned());
    assert_eq!(resolve_backup_fallback_platform(&value), Platform::Kugou);

    value.data.online_favorites.clear();
    value.data.online_playlists.push(BackupOnlinePlaylist {
        id: "list".to_owned(),
        name: "mix".to_owned(),
        description: None,
        songs: vec![],
        external_source: Some(Some("mg".to_owned())),
        external_type: None,
        external_id: Some(Some("remote".to_owned())),
        created_at_ms: 0.0,
        updated_at_ms: 0.0,
    });
    assert_eq!(resolve_backup_fallback_platform(&value), Platform::Migu);
    value.data.online_playlists[0].external_source = Some(Some("".to_owned()));
    assert_eq!(resolve_backup_fallback_platform(&value), Platform::Netease);
}

#[test]
fn nullable_optional_source_fields_are_not_treated_as_present() {
    let mut data = payload();
    data.online_playlists.push(BackupOnlinePlaylist {
        id: "list".to_owned(),
        name: "mix".to_owned(),
        description: None,
        songs: vec![],
        external_source: Some(None),
        external_type: None,
        external_id: Some(Some("remote".to_owned())),
        created_at_ms: 0.0,
        updated_at_ms: 0.0,
    });
    assert_eq!(build_summary(&data).collected_online_playlists_count, 0);
}
