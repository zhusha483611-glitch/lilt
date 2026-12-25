use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DataSyncMode {
    Server,
    Client,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum DataSyncConflictResolutionMode {
    #[serde(rename = "merge_local_remote")]
    MergeLocalRemote,
    #[serde(rename = "merge_remote_local")]
    MergeRemoteLocal,
    #[serde(rename = "overwrite_local_remote")]
    OverwriteLocalRemote,
    #[serde(rename = "overwrite_remote_local")]
    OverwriteRemoteLocal,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataSyncDeviceInfo {
    pub device_id: String,
    pub device_name: String,
    pub platform: String,
    pub version: String,
    pub connected_at: f64,
    pub last_seen_at: f64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataSyncSnapshotData {
    pub user: DataSyncUserSnapshot,
    pub feature: DataSyncFeatureSnapshot,
    pub ui: DataSyncUiSnapshot,
    pub download: DataSyncDownloadSnapshot,
    pub source_switch: DataSyncSourceSwitchSnapshot,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataSyncUserSnapshot {
    pub favorites: Vec<Value>,
    pub playlists: Vec<Value>,
    pub online_playlists: Vec<Value>,
    pub recently_played: Vec<Value>,
    pub play_history: Vec<Value>,
    pub playlist_section_order: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataSyncFeatureSnapshot {
    pub dislike_rules: String,
    pub search_history: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum DataSyncTheme {
    #[serde(rename = "light")]
    Light,
    #[serde(rename = "dark")]
    #[default]
    Dark,
    #[serde(rename = "system")]
    System,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum DataSyncCloseBehavior {
    #[serde(rename = "ask")]
    #[default]
    Ask,
    #[serde(rename = "background")]
    Background,
    #[serde(rename = "quit")]
    Quit,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataSyncUiSnapshot {
    pub theme: DataSyncTheme,
    pub font_family: String,
    pub custom_font_data_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub global_font_size: Option<f64>,
    pub close_behavior: DataSyncCloseBehavior,
    pub background_settings: BTreeMap<String, Value>,
    pub lyrics_player_mode: String,
    pub player_backdrop_mode: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataSyncDownloadSnapshot {
    pub download_file_name_rule_enabled: bool,
    pub download_file_name_parts: Vec<String>,
    pub download_file_name_separator: String,
    pub save_external_metadata_files: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataSyncSourceSwitchStage {
    pub id: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataSyncSourceSwitchSnapshot {
    pub enabled: bool,
    pub remember_toggle_choices: bool,
    pub stages: Vec<DataSyncSourceSwitchStage>,
    pub platform_order: Vec<String>,
    pub platform_enabled: BTreeMap<String, bool>,
    pub script_order: Vec<String>,
    pub script_enabled: BTreeMap<String, bool>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataSyncSnapshot {
    pub revision: f64,
    pub source_id: String,
    pub source_name: String,
    pub updated_at: f64,
    pub data: DataSyncSnapshotData,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataSyncStatus {
    pub available: bool,
    pub enabled: bool,
    pub mode: DataSyncMode,
    pub auto_resolve_sync_conflicts: bool,
    pub conflict_resolution_mode: DataSyncConflictResolutionMode,
    pub server_running: bool,
    pub client_connected: bool,
    pub server_port: f64,
    pub server_addresses: Vec<String>,
    pub client_host: String,
    pub connection_code: String,
    pub revision: f64,
    pub device_id: String,
    pub device_name: String,
    pub connected_devices: Vec<DataSyncDeviceInfo>,
    pub trusted_devices: Vec<DataSyncDeviceInfo>,
    pub last_error: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataSyncConfig {
    pub enabled: bool,
    pub mode: DataSyncMode,
    pub auto_resolve_sync_conflicts: bool,
    pub conflict_resolution_mode: DataSyncConflictResolutionMode,
    pub server_port: f64,
    pub client_host: String,
    pub connection_code: String,
}

/// Partial update for [`DataSyncConfig`] used by the settings UI.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DataSyncConfigPatch {
    pub enabled: Option<bool>,
    pub mode: Option<DataSyncMode>,
    pub auto_resolve_sync_conflicts: Option<bool>,
    pub conflict_resolution_mode: Option<DataSyncConflictResolutionMode>,
    pub server_port: Option<f64>,
    pub client_host: Option<String>,
    pub connection_code: Option<String>,
}
