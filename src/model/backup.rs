use serde::{Deserialize, Serialize};

fn deserialize_optional_nullable<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebDavBackupConfig {
    pub server_url: String,
    pub username: String,
    pub password: String,
    pub remote_directory: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebDavRemoteFile {
    pub name: String,
    pub href: String,
    pub size: u64,
    pub modified_at: Option<String>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub etag: Option<Option<String>>,
    pub is_directory: bool,
    pub url: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum BackupItemKey {
    OnlineFavorites,
    OnlinePlaylists,
    NeteaseCookie,
    LxSources,
}

impl BackupItemKey {
    pub const ORDERED: [Self; 4] = [
        Self::OnlineFavorites,
        Self::OnlinePlaylists,
        Self::NeteaseCookie,
        Self::LxSources,
    ];

    pub fn from_literal(value: &str) -> Option<Self> {
        match value {
            "onlineFavorites" => Some(Self::OnlineFavorites),
            "onlinePlaylists" => Some(Self::OnlinePlaylists),
            "neteaseCookie" => Some(Self::NeteaseCookie),
            "lxSources" => Some(Self::LxSources),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct BackupSelection {
    #[serde(rename = "onlineFavorites")]
    pub online_favorites: bool,
    #[serde(rename = "onlinePlaylists")]
    pub online_playlists: bool,
    #[serde(rename = "neteaseCookie")]
    pub netease_cookie: bool,
    #[serde(rename = "lxSources")]
    pub lx_sources: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum BackupPreferenceValueType {
    String,
    Bool,
    Int,
    Double,
    StringList,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(untagged)]
pub enum BackupPreferenceValue {
    StringList(Vec<String>),
    String(String),
    Bool(bool),
    Number(serde_json::Number),
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupPreferenceEntry {
    pub key: String,
    #[serde(rename = "type")]
    pub value_type: BackupPreferenceValueType,
    pub value: BackupPreferenceValue,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupSongRef {
    pub source: String,
    pub song_id: String,
    pub added_at_ms: f64,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub name: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub artist: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub album: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub cover: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub duration_ms: Option<Option<f64>>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupOnlinePlaylist {
    pub id: String,
    pub name: String,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub description: Option<Option<String>>,
    pub songs: Vec<BackupSongRef>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub external_source: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub external_type: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub external_id: Option<Option<String>>,
    pub created_at_ms: f64,
    pub updated_at_ms: f64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupLxScriptInfo {
    pub name: String,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub description: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub version: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub author: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub homepage: Option<Option<String>>,
    pub raw_script: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupLxSource {
    pub id: String,
    pub info: BackupLxScriptInfo,
    pub added_at: String,
    pub is_active: bool,
    pub allow_show_update_alert: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebDavBackupSummary {
    pub local_favorites_count: u64,
    pub local_playlists_count: u64,
    pub online_favorites_count: u64,
    pub online_playlists_count: u64,
    pub collected_online_playlists_count: u64,
    pub custom_online_playlists_count: u64,
    pub settings_count: u64,
    pub lx_source_count: u64,
    pub has_netease_cookie: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebDavBackupPayload {
    pub local_favorite_song_ids: Vec<f64>,
    pub local_playlists: Vec<serde_json::Value>,
    pub online_favorites: Vec<BackupSongRef>,
    pub online_playlists: Vec<BackupOnlinePlaylist>,
    pub settings: Vec<BackupPreferenceEntry>,
    pub netease_cookie: Option<String>,
    pub lx_sources: Vec<BackupLxSource>,
    pub active_lx_source_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebDavBackupData {
    pub schema_version: i64,
    pub created_at: String,
    pub app_version: String,
    pub platform: String,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub included_items: Option<Option<Vec<BackupItemKey>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<WebDavBackupSummary>,
    pub data: WebDavBackupPayload,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum LegacyBackupVersion {
    String(String),
    Number(serde_json::Number),
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacyBackupSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_temporary_source_switch: Option<bool>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacyLocalBackupData {
    pub version: LegacyBackupVersion,
    pub export_date: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playlists: Option<Vec<serde_json::Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub favorites: Option<Vec<serde_json::Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub play_history: Option<Vec<serde_json::Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_queue: Option<Vec<serde_json::Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<LegacyBackupSettings>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LxBackupState {
    pub sources: Vec<BackupLxSource>,
    pub active_source_id: Option<String>,
}
