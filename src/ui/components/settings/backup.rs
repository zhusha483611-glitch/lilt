//! Settings backup modal.
//!
//! The modal owns only presentation state.  Backup format validation and the
//! selective restore rules remain in `crate::backup::service`; this component
//! turns the current application state into that service's input and publishes
//! the result only after the durable restore transaction succeeds.

use dioxus::prelude::*;

use crate::backup::BackupSelectionPatch;
use crate::backup::service::{
    BackupAppState, NeteaseAuthState, backup_entry_count, backup_selection, export_backup_json,
    parse_backup_json,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::backup::service::{BackupRestoreHooks, restore_to_store_with_cookie_verification};
use crate::desktop::DesktopPlatform;
use crate::model::netease_auth::{NeteaseLoginType, NeteaseUserPlaylistsData};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BackupItem {
    OnlineFavorites,
    OnlinePlaylists,
    NeteaseCookie,
    LxSources,
}

impl BackupItem {
    const ALL: [Self; 4] = [
        Self::OnlineFavorites,
        Self::OnlinePlaylists,
        Self::NeteaseCookie,
        Self::LxSources,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::OnlineFavorites => "在线收藏",
            Self::OnlinePlaylists => "在线歌单",
            Self::NeteaseCookie => "网易云登录状态",
            Self::LxSources => "LX 音源",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::OnlineFavorites => "在线歌曲收藏和云喜欢列表",
            Self::OnlinePlaylists => "导入的在线歌单及其歌曲引用",
            Self::NeteaseCookie => "恢复时会通过账号接口验证 Cookie",
            Self::LxSources => "已导入的脚本信息和当前音源",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct Selection {
    online_favorites: bool,
    online_playlists: bool,
    netease_cookie: bool,
    lx_sources: bool,
}

impl Selection {
    fn all() -> Self {
        Self {
            online_favorites: true,
            online_playlists: true,
            netease_cookie: true,
            lx_sources: true,
        }
    }

    fn patch(self) -> BackupSelectionPatch {
        BackupSelectionPatch {
            online_favorites: Some(self.online_favorites),
            online_playlists: Some(self.online_playlists),
            netease_cookie: Some(self.netease_cookie),
            lx_sources: Some(self.lx_sources),
        }
    }

    fn selected_count(self) -> usize {
        [
            self.online_favorites,
            self.online_playlists,
            self.netease_cookie,
            self.lx_sources,
        ]
        .into_iter()
        .filter(|selected| *selected)
        .count()
    }

    fn set(&mut self, item: BackupItem, enabled: bool) {
        match item {
            BackupItem::OnlineFavorites => self.online_favorites = enabled,
            BackupItem::OnlinePlaylists => self.online_playlists = enabled,
            BackupItem::NeteaseCookie => self.netease_cookie = enabled,
            BackupItem::LxSources => self.lx_sources = enabled,
        }
    }

    fn enabled(self, item: BackupItem) -> bool {
        match item {
            BackupItem::OnlineFavorites => self.online_favorites,
            BackupItem::OnlinePlaylists => self.online_playlists,
            BackupItem::NeteaseCookie => self.netease_cookie,
            BackupItem::LxSources => self.lx_sources,
        }
    }
}

fn app_backup_state(state: &crate::ui::state::AppState) -> BackupAppState {
    BackupAppState {
        favorites: state.library.favorites.clone(),
        online_playlists: state.library.online_playlists.clone(),
        auth: NeteaseAuthState {
            is_logged_in: state.auth.is_logged_in,
            cookie: state.auth.cookie.clone(),
            user_data: state.auth.user_data.clone(),
            like_song_ids: state.auth.like_song_ids.clone(),
        },
        lx_library: state.lx_library.clone(),
        playlist_section_order: state.library.playlist_section_order.clone(),
    }
}

fn apply_backup_state(
    state: &mut crate::ui::state::AppState,
    restored: BackupAppState,
    selection: &crate::backup::NormalizedBackupSelection,
    now_iso: &str,
) {
    if selection.online_favorites {
        state.library.favorites = restored.favorites;
        state.auth.like_song_ids = restored.auth.like_song_ids;
    }
    if selection.online_playlists {
        state.library.online_playlists = restored.online_playlists;
    }
    if selection.netease_cookie {
        state.auth.cookie = restored.auth.cookie;
        state.auth.is_logged_in = restored.auth.is_logged_in;
        state.auth.user_data = restored.auth.user_data;
        state.auth.login_type = state.auth.cookie.as_ref().map(|_| NeteaseLoginType::Cookie);
        state.auth.login_expire_time = None;
        state.auth.last_login_time = Some(
            chrono::DateTime::parse_from_rfc3339(now_iso)
                .map(|time| time.timestamp_millis())
                .unwrap_or_else(|_| chrono::Utc::now().timestamp_millis()),
        );
        state.auth.daily_recommend = Default::default();
        state.auth.user_playlists = NeteaseUserPlaylistsData {
            user_id: state.auth.user_data.as_ref().map_or(0, |user| user.user_id),
            ..Default::default()
        };
    }
    if selection.lx_sources {
        state.lx_library = restored.lx_library;
    }
}

fn backup_now() -> String {
    chrono::Utc::now().to_rfc3339()
}

#[component]
pub fn BackupModal(is_open: bool, on_close: EventHandler<()>) -> Element {
    let state = crate::ui::state::app_state();
    let mut selection = use_signal(Selection::all);
    let mut export_text = use_signal(String::new);
    let mut import_text = use_signal(String::new);
    let mut validated_text = use_signal(|| None::<String>);
    let mut parsed_backup = use_signal(|| None::<crate::model::backup::WebDavBackupData>);
    let mut status = use_signal(|| None::<(bool, String)>);
    let is_restoring = use_signal(|| false);

    #[cfg(not(target_arch = "wasm32"))]
    let services = crate::ui::services::ui_services();
    #[cfg(not(target_arch = "wasm32"))]
    let document_store = services.read().document_store.clone();
    #[cfg(not(target_arch = "wasm32"))]
    let library_application = services.read().library_application.clone();
    #[cfg(not(target_arch = "wasm32"))]
    let restore_available = document_store.is_some();
    #[cfg(target_arch = "wasm32")]
    let restore_available = false;

    if !is_open {
        return rsx! {};
    }

    let source_snapshot = state.read().clone();
    let source_data = app_backup_state(&source_snapshot);
    let source_counts = (
        source_data.favorites.len(),
        source_data.online_playlists.len(),
        source_data.lx_library.sources().len(),
        source_data.auth.cookie.is_some(),
    );

    let export_data = source_data.clone();
    let export = move |_| {
        let chosen = selection();
        if chosen.selected_count() == 0 {
            status.set(Some((false, "请至少选择一个备份项目".to_owned())));
            return;
        }
        let now = backup_now();
        match export_backup_json(
            &export_data,
            Some(&chosen.patch()),
            env!("CARGO_PKG_VERSION"),
            DesktopPlatform::current().as_str(),
            &now,
        ) {
            Ok(json) => {
                export_text.set(json);
                status.set(Some((
                    true,
                    "备份 JSON 已生成，可复制后保存到文件。".to_owned(),
                )));
            }
            Err(error) => status.set(Some((false, format!("导出失败：{error}")))),
        }
    };

    let validate_import = move |_| {
        let text = import_text().trim().to_owned();
        if text.is_empty() {
            status.set(Some((false, "请先粘贴备份 JSON".to_owned())));
            return;
        }
        let now = backup_now();
        let parsed =
            match parse_backup_json(&text, chrono::Utc::now().timestamp_millis() as f64, &now) {
                Ok(backup) => backup,
                Err(error) => {
                    validated_text.set(None);
                    parsed_backup.set(None);
                    status.set(Some((false, format!("读取备份失败：{error}"))));
                    return;
                }
            };
        let available = backup_selection(&parsed);
        let available_selection = Selection {
            online_favorites: available.online_favorites,
            online_playlists: available.online_playlists,
            netease_cookie: available.netease_cookie,
            lx_sources: available.lx_sources,
        };
        selection.set(available_selection);
        validated_text.set(Some(text));
        parsed_backup.set(Some(parsed.clone()));
        status.set(Some((
            true,
            format!(
                "备份已验证，包含 {} 项；选择要恢复的内容。",
                backup_entry_count(&parsed)
            ),
        )));
    };

    let restore = move |_| {
        if is_restoring() {
            return;
        }
        if validated_text().is_none() {
            status.set(Some((false, "请先验证备份内容".to_owned())));
            return;
        }
        let chosen = selection();
        if chosen.selected_count() == 0 {
            status.set(Some((false, "请至少选择一个恢复项目".to_owned())));
            return;
        }
        #[cfg(target_arch = "wasm32")]
        status.set(Some((
            false,
            "Web 端没有本地耐久恢复服务，无法写入备份。".to_owned(),
        )));

        #[cfg(not(target_arch = "wasm32"))]
        {
            let Some(store) = document_store.clone() else {
                status.set(Some((
                    false,
                    "本地备份写入服务不可用，无法恢复。".to_owned(),
                )));
                return;
            };
            let Some(parsed) = parsed_backup() else {
                status.set(Some((false, "请先验证备份内容".to_owned())));
                return;
            };
            let patch = chosen.patch();
            let now = backup_now();
            let mut restored = app_backup_state(&state.read());
            let mut state = state;
            let mut status = status;
            let mut is_restoring = is_restoring;
            let library_application = library_application.clone();
            is_restoring.set(true);
            status.set(None);
            spawn(async move {
                let result = restore_to_store_with_cookie_verification(
                    store.as_ref(),
                    &parsed,
                    Some(&patch),
                    &mut restored,
                    &now,
                    BackupRestoreHooks::default(),
                )
                .await;

                match result {
                    Ok(result) => {
                        let app_snapshot = {
                            let mut app_state = state.write();
                            apply_backup_state(&mut app_state, restored, &result.selection, &now);
                            app_state.clone()
                        };
                        if let Some(application) = library_application.as_ref() {
                            application
                                .borrow_mut()
                                .adopt_persisted_library(app_snapshot.library.clone());
                        }
                        services
                            .read()
                            .acknowledge_restored_documents(&app_snapshot);

                        let message = if let Some(warning) = result.warnings.first() {
                            (false, format!("备份已写入；{warning}"))
                        } else {
                            let cookie_result = if !result.selection.netease_cookie {
                                String::new()
                            } else if result.restored_cookie {
                                "；网易云 Cookie 已验证".to_owned()
                            } else {
                                "；备份中没有可用 Cookie，网易云保持未登录".to_owned()
                            };
                            (
                                true,
                                format!(
                                    "已恢复并写入：{} 条在线收藏、{} 个在线歌单、{} 个 LX 音源{cookie_result}。",
                                    result.online_favorites_count,
                                    result.online_playlists_count,
                                    result.lx_source_count,
                                ),
                            )
                        };
                        status.set(Some(message));
                    }
                    Err(error) => {
                        status.set(Some((false, format!("恢复失败，当前数据未更改：{error}"))));
                    }
                }
                is_restoring.set(false);
            });
        }
    };

    rsx! {
        div { class: "settings-modal-backdrop", role: "presentation",
            div {
                class: "settings-modal",
                role: "dialog",
                aria_modal: "true",
                aria_label: "备份与恢复",
                div { class: "settings-modal-header",
                    div {
                        h2 { "备份与恢复" }
                        p { "只处理在线收藏、在线歌单、网易云登录状态和 LX 音源，不包含本地音频文件或普通设置。" }
                    }
                    button {
                        class: "settings-modal-close",
                        aria_label: "关闭备份窗口",
                        disabled: is_restoring(),
                        onclick: move |_| on_close.call(()),
                        "×"
                    }
                }
                div { class: "settings-backup-grid",
                    for item in BackupItem::ALL {
                        label { class: "settings-backup-option",
                            input {
                                r#type: "checkbox",
                                disabled: is_restoring(),
                                checked: selection().enabled(item),
                                onchange: move |event| {
                                    let mut next = selection();
                                    next.set(item, event.checked());
                                    selection.set(next);
                                },
                            }
                            span {
                                strong { "{item.label()}" }
                                small { "{item.description()}" }
                            }
                        }
                    }
                }
                div { class: "settings-muted",
                    "当前数据：{source_counts.0} 条在线收藏，{source_counts.1} 个在线歌单，{source_counts.2} 个 LX 音源，"
                    if source_counts.3 { "已保存 Cookie" } else { "没有 Cookie" }
                }
                div { class: "settings-actions",
                    button {
                        class: "button button-primary",
                        disabled: is_restoring() || selection().selected_count() == 0,
                        onclick: export,
                        "生成离线备份"
                    }
                    span { class: "settings-muted", "选择 {selection().selected_count()} 项" }
                }
                if !export_text().is_empty() {
                    label { class: "settings-label", "导出内容"
                        textarea {
                            readonly: true,
                            disabled: is_restoring(),
                            value: "{export_text}",
                        }
                    }
                }
                div { class: "settings-stack",
                    label { class: "settings-label", "导入离线备份"
                        textarea {
                            disabled: is_restoring(),
                            value: "{import_text}",
                            placeholder: "粘贴由本应用生成的 JSON…",
                            oninput: move |event| {
                                import_text.set(event.value());
                                validated_text.set(None);
                                parsed_backup.set(None);
                            },
                        }
                    }
                    div { class: "settings-actions",
                        button {
                            class: "button button-secondary",
                            disabled: is_restoring() || import_text().trim().is_empty(),
                            onclick: validate_import,
                            "验证备份"
                        }
                        button {
                            class: "button button-primary",
                            disabled: !restore_available || is_restoring() || validated_text().is_none() || selection().selected_count() == 0,
                            onclick: restore,
                            if is_restoring() { "正在恢复…" } else { "恢复所选项目" }
                        }
                    }
                }
                if restore_available {
                    div { class: "settings-capability available",
                        strong { "本地恢复" }
                        span { "恢复内容会原子写入本地文档；写盘失败时当前会话保持不变。" }
                    }
                } else {
                    div { class: "settings-capability unsupported",
                        strong { "本地恢复不可用" }
                        span { "当前 Web 宿主没有耐久备份写入服务；可验证备份，但不能恢复。" }
                    }
                }
                div { class: "settings-capability unsupported",
                    strong { "WebDAV / 云端备份" }
                    span { "WebDAV service 已有网络实现，但 UI host 尚未提供安全配置读写和远端文件 facade，因此不会在此发起云端请求。" }
                }
                if let Some((success, message)) = status() {
                    div { class: if success { "settings-status success" } else { "settings-status error" }, role: "status", "{message}" }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{BackupItem, Selection};

    #[test]
    fn selection_patch_preserves_each_checkbox() {
        let selection = Selection {
            online_favorites: true,
            online_playlists: false,
            netease_cookie: true,
            lx_sources: false,
        };
        let patch = selection.patch();
        assert_eq!(patch.online_favorites, Some(true));
        assert_eq!(patch.online_playlists, Some(false));
        assert_eq!(patch.netease_cookie, Some(true));
        assert_eq!(patch.lx_sources, Some(false));
        assert_eq!(selection.selected_count(), 2);
    }

    #[test]
    fn selection_changes_only_the_requested_backup_item() {
        let mut selection = Selection::all();
        selection.set(BackupItem::NeteaseCookie, false);
        assert!(selection.enabled(BackupItem::OnlineFavorites));
        assert!(selection.enabled(BackupItem::OnlinePlaylists));
        assert!(!selection.enabled(BackupItem::NeteaseCookie));
        assert!(selection.enabled(BackupItem::LxSources));
        assert_eq!(selection.selected_count(), 3);
    }
}
