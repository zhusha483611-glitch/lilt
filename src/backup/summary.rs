use crate::backup::normalize::map_backup_source_to_platform;
use crate::model::backup::{
    BackupItemKey, BackupPreferenceValue, BackupSelection, WebDavBackupData, WebDavBackupPayload,
    WebDavBackupSummary,
};
use crate::model::song::Platform;

pub fn build_summary(data: &WebDavBackupPayload) -> WebDavBackupSummary {
    let collected_online_playlists_count = data
        .online_playlists
        .iter()
        .filter(|playlist| {
            has_nonempty_nullable_string(&playlist.external_source)
                && has_nonempty_nullable_string(&playlist.external_id)
        })
        .count() as u64;

    WebDavBackupSummary {
        local_favorites_count: 0,
        local_playlists_count: 0,
        online_favorites_count: data.online_favorites.len() as u64,
        online_playlists_count: data.online_playlists.len() as u64,
        collected_online_playlists_count,
        custom_online_playlists_count: data.online_playlists.len() as u64
            - collected_online_playlists_count,
        settings_count: data.settings.len() as u64,
        lx_source_count: data.lx_sources.len() as u64,
        has_netease_cookie: data
            .netease_cookie
            .as_deref()
            .is_some_and(|cookie| !cookie.trim().is_empty()),
    }
}

fn has_nonempty_nullable_string(value: &Option<Option<String>>) -> bool {
    value
        .as_ref()
        .and_then(Option::as_ref)
        .is_some_and(|value| !value.is_empty())
}

pub fn get_included_selection(backup: &WebDavBackupData) -> BackupSelection {
    let is_included = |item: BackupItemKey| {
        backup
            .included_items
            .as_ref()
            .is_none_or(|included| included.as_ref().is_some_and(|items| items.contains(&item)))
    };

    BackupSelection {
        online_favorites: is_included(BackupItemKey::OnlineFavorites),
        online_playlists: is_included(BackupItemKey::OnlinePlaylists),
        netease_cookie: is_included(BackupItemKey::NeteaseCookie),
        lx_sources: is_included(BackupItemKey::LxSources),
    }
}

pub fn count_backup_entries(backup: &WebDavBackupData) -> u64 {
    let summary = backup
        .summary
        .as_ref()
        .cloned()
        .unwrap_or_else(|| build_summary(&backup.data));
    summary.online_favorites_count
        + summary.online_playlists_count
        + summary.lx_source_count
        + u64::from(summary.has_netease_cookie)
}

pub fn resolve_backup_fallback_platform(backup: &WebDavBackupData) -> Platform {
    let configured_platform = backup
        .data
        .settings
        .iter()
        .find(|entry| entry.key == "discovery_last_platform_v1")
        .and_then(|entry| match &entry.value {
            BackupPreferenceValue::String(value) => Some(value.as_str()),
            _ => None,
        });
    if let Some(platform) =
        configured_platform.and_then(|value| map_backup_source_to_platform(value.trim()))
    {
        return platform;
    }

    if let Some(platform) = backup
        .data
        .online_favorites
        .first()
        .and_then(|favorite| map_backup_source_to_platform(&favorite.source))
    {
        return platform;
    }

    let collected_playlist_source = backup
        .data
        .online_playlists
        .iter()
        .find(|playlist| has_nonempty_nullable_string(&playlist.external_source))
        .and_then(|playlist| playlist.external_source.as_ref().and_then(Option::as_deref));
    if let Some(platform) = collected_playlist_source.and_then(map_backup_source_to_platform) {
        return platform;
    }

    Platform::Netease
}
