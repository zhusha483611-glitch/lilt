pub mod build;
pub mod entries;
#[path = "backup/normalize.rs"]
pub mod normalize;
pub mod parse;
pub mod restore;
pub mod service;
pub mod summary;
pub mod webdav;

pub use crate::model::backup::BackupItemKey;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct BackupSelectionPatch {
    pub online_favorites: Option<bool>,
    pub online_playlists: Option<bool>,
    pub netease_cookie: Option<bool>,
    pub lx_sources: Option<bool>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NormalizedBackupSelection {
    pub online_favorites: bool,
    pub online_playlists: bool,
    pub netease_cookie: bool,
    pub lx_sources: bool,
}

impl NormalizedBackupSelection {
    pub fn selected_items(&self) -> Vec<BackupItemKey> {
        BackupItemKey::ORDERED
            .into_iter()
            .filter(|item| match item {
                BackupItemKey::OnlineFavorites => self.online_favorites,
                BackupItemKey::OnlinePlaylists => self.online_playlists,
                BackupItemKey::NeteaseCookie => self.netease_cookie,
                BackupItemKey::LxSources => self.lx_sources,
            })
            .collect()
    }
}

pub fn normalize_selection(
    selection: Option<&BackupSelectionPatch>,
    default_value: bool,
) -> NormalizedBackupSelection {
    let fallback = |value: Option<bool>| value.unwrap_or(default_value);
    let selection = selection.cloned().unwrap_or_default();

    NormalizedBackupSelection {
        online_favorites: fallback(selection.online_favorites),
        online_playlists: fallback(selection.online_playlists),
        netease_cookie: fallback(selection.netease_cookie),
        lx_sources: fallback(selection.lx_sources),
    }
}

pub fn resolve_included_items(value: Option<&[&str]>) -> Vec<BackupItemKey> {
    let Some(values) = value else {
        return BackupItemKey::ORDERED.to_vec();
    };

    let mut items = Vec::new();
    for value in values {
        let Some(item) = BackupItemKey::from_literal(value) else {
            continue;
        };
        if !items.contains(&item) {
            items.push(item);
        }
    }
    items
}
