use crate::backup::BackupSelectionPatch;
use crate::backup::normalize_selection;
use crate::backup::summary::build_summary;
use crate::model::backup::{WebDavBackupData, WebDavBackupPayload};

pub fn build_webdav_backup_data(
    mut data: WebDavBackupPayload,
    selection: Option<&BackupSelectionPatch>,
    app_version: &str,
    platform: &str,
    created_at: &str,
) -> Result<WebDavBackupData, &'static str> {
    let selection = normalize_selection(selection, true);
    let included_items = selection.selected_items();
    if included_items.is_empty() {
        return Err("请至少选择一个备份项目");
    }

    data.local_favorite_song_ids.clear();
    data.local_playlists.clear();
    data.settings.clear();
    if !selection.online_favorites {
        data.online_favorites.clear();
    }
    if !selection.online_playlists {
        data.online_playlists.clear();
    }
    if !selection.netease_cookie {
        data.netease_cookie = None;
    }
    if !selection.lx_sources {
        data.lx_sources.clear();
        data.active_lx_source_id = None;
    }

    let summary = build_summary(&data);
    Ok(WebDavBackupData {
        schema_version: 1,
        created_at: created_at.to_owned(),
        app_version: app_version.to_owned(),
        platform: platform.to_owned(),
        included_items: Some(Some(included_items)),
        summary: Some(summary),
        data,
    })
}
