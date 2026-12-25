//! LAN snapshot application orchestration and loop prevention.
//!
//! Mirrors `src/services/dataSyncState.ts` and `src/services/dataSync.ts`
//! without the Electron transport: [`DataSyncService`] owns the snapshot state
//! machine, applies remote snapshots to the local stores, tracks source-scoped
//! revisions, and ignores same-source or unchanged snapshots so broadcasts do
//! not loop.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::error::{AppError, AppResult};
use crate::model::data_sync::{
    DataSyncCloseBehavior, DataSyncConfig, DataSyncDownloadSnapshot, DataSyncFeatureSnapshot,
    DataSyncMode, DataSyncSnapshot, DataSyncSnapshotData, DataSyncSourceSwitchSnapshot,
    DataSyncSourceSwitchStage, DataSyncStatus, DataSyncTheme, DataSyncUiSnapshot,
    DataSyncUserSnapshot,
};
use crate::model::song::Platform;
use crate::sync::merge::{merge_online_favorites, prune_acknowledged_favorite_changes};
use crate::sync::snapshot::{default_snapshot, stable_equal};

/// A snapshot's identity and equality check used to drop no-op updates.
pub fn snapshot_data_is_empty(data: &DataSyncSnapshotData) -> bool {
    data.user.favorites.is_empty()
        && data.user.playlists.is_empty()
        && data.user.online_playlists.is_empty()
        && data.user.recently_played.is_empty()
        && data.user.play_history.is_empty()
        && data.feature.dislike_rules.trim().is_empty()
        && data.feature.search_history.is_empty()
}

/// Local stores the snapshot is applied to.
///
/// `favorites` is merged with pending changes and acknowledged journal entries
/// are pruned; every other field is overwritten with the snapshot value,
/// matching `applyDataSyncSnapshotData`.
#[derive(Clone, Debug, Default)]
pub struct SyncLocalState {
    pub favorites: Vec<Value>,
    pub favorite_sync_changes: BTreeMap<String, crate::sync::merge::FavoriteSyncChange>,
    pub playlists: Vec<Value>,
    pub online_playlists: Vec<Value>,
    pub recently_played: Vec<Value>,
    pub play_history: Vec<Value>,
    pub playlist_section_order: Vec<String>,
    pub dislike_rules: String,
    pub search_history: Vec<String>,
    pub theme: DataSyncTheme,
    pub font_family: String,
    pub custom_font_data_url: String,
    pub global_font_size: Option<f64>,
    pub close_behavior: DataSyncCloseBehavior,
    pub background_settings: BTreeMap<String, Value>,
    pub lyrics_player_mode: String,
    pub player_backdrop_mode: String,
    pub download: DataSyncDownloadSnapshot,
    pub source_switch: Option<DataSyncSourceSwitchSnapshot>,
}

impl Default for DataSyncDownloadSnapshot {
    fn default() -> Self {
        Self {
            download_file_name_rule_enabled: false,
            download_file_name_parts: vec!["artist".to_owned(), "title".to_owned()],
            download_file_name_separator: "-".to_owned(),
            save_external_metadata_files: false,
        }
    }
}

impl SyncLocalState {
    pub fn build_snapshot_data(
        &self,
        source_switch: &DataSyncSourceSwitchSnapshot,
    ) -> DataSyncSnapshotData {
        let defaults = default_snapshot();
        DataSyncSnapshotData {
            user: DataSyncUserSnapshot {
                favorites: self.favorites.clone(),
                playlists: self.playlists.clone(),
                online_playlists: self.online_playlists.clone(),
                recently_played: self.recently_played.clone(),
                play_history: self.play_history.clone(),
                playlist_section_order: if self.playlist_section_order.is_empty() {
                    defaults.user.playlist_section_order
                } else {
                    self.playlist_section_order.clone()
                },
            },
            feature: DataSyncFeatureSnapshot {
                dislike_rules: self.dislike_rules.clone(),
                search_history: self.search_history.clone(),
            },
            ui: DataSyncUiSnapshot {
                theme: self.theme,
                font_family: self.font_family.clone(),
                custom_font_data_url: self.custom_font_data_url.clone(),
                global_font_size: Some(
                    self.global_font_size
                        .unwrap_or(defaults.ui.global_font_size.unwrap_or(16.0)),
                ),
                close_behavior: self.close_behavior,
                background_settings: self.background_settings.clone(),
                lyrics_player_mode: if self.lyrics_player_mode.is_empty() {
                    defaults.ui.lyrics_player_mode.clone()
                } else {
                    self.lyrics_player_mode.clone()
                },
                player_backdrop_mode: if self.player_backdrop_mode.is_empty() {
                    defaults.ui.player_backdrop_mode.clone()
                } else {
                    self.player_backdrop_mode.clone()
                },
            },
            download: self.download.clone(),
            source_switch: source_switch.clone(),
        }
    }

    /// Apply a snapshot to the local stores.  Online favorites are merged with
    /// pending sync changes, every other field is overwritten.
    pub fn apply(&mut self, data: &DataSyncSnapshotData) {
        self.favorites = merge_online_favorites(
            &self.favorites,
            &data.user.favorites,
            &self
                .favorite_sync_changes
                .iter()
                .map(|(key, change)| (key.clone(), change.clone()))
                .collect::<Vec<_>>(),
        );
        self.favorite_sync_changes =
            prune_acknowledged_favorite_changes(&self.favorite_sync_changes, &data.user.favorites);
        self.playlists = data.user.playlists.clone();
        self.online_playlists = data.user.online_playlists.clone();
        self.recently_played = data.user.recently_played.clone();
        self.play_history = data.user.play_history.clone();
        self.playlist_section_order = data.user.playlist_section_order.clone();
        self.dislike_rules = data.feature.dislike_rules.clone();
        self.search_history = data.feature.search_history.clone();
        self.theme = data.ui.theme;
        self.font_family = data.ui.font_family.clone();
        self.custom_font_data_url = data.ui.custom_font_data_url.clone();
        self.global_font_size = Some(data.ui.global_font_size.unwrap_or(16.0));
        self.close_behavior = data.ui.close_behavior;
        self.background_settings = data.ui.background_settings.clone();
        self.lyrics_player_mode = data.ui.lyrics_player_mode.clone();
        self.player_backdrop_mode = data.ui.player_backdrop_mode.clone();
        self.download = data.download.clone();
        self.source_switch = Some(data.source_switch.clone());
    }
}

/// Handles for broadcasting and applying snapshots; supplied by the host.
pub trait SyncTransport {
    fn send_snapshot(&mut self, snapshot: DataSyncSnapshot) -> Result<(), String>;
}

#[derive(Clone, Debug)]
pub struct DataSyncService<S: SyncTransport> {
    config: DataSyncConfig,
    local: SyncLocalState,
    transport: Option<S>,
    device_id: String,
    device_name: String,
    revision: f64,
    source_revisions: BTreeMap<String, f64>,
    last_error: Option<String>,
    server_running: bool,
    client_connected: bool,
    connected_devices: Vec<crate::model::data_sync::DataSyncDeviceInfo>,
    trusted_devices: Vec<crate::model::data_sync::DataSyncDeviceInfo>,
}

impl<S: SyncTransport> DataSyncService<S> {
    pub fn new(
        config: DataSyncConfig,
        local: SyncLocalState,
        device_id: impl Into<String>,
        device_name: impl Into<String>,
    ) -> Self {
        Self {
            config,
            local,
            transport: None,
            device_id: device_id.into(),
            device_name: device_name.into(),
            revision: 0.0,
            source_revisions: BTreeMap::new(),
            last_error: None,
            server_running: false,
            client_connected: false,
            connected_devices: Vec::new(),
            trusted_devices: Vec::new(),
        }
    }

    pub fn with_transport(mut self, transport: S) -> Self {
        self.transport = Some(transport);
        self
    }

    pub fn config(&self) -> &DataSyncConfig {
        &self.config
    }

    pub fn local(&self) -> &SyncLocalState {
        &self.local
    }

    pub fn local_mut(&mut self) -> &mut SyncLocalState {
        &mut self.local
    }

    pub fn update_config(
        &mut self,
        patch: crate::model::data_sync::DataSyncConfigPatch,
    ) -> &DataSyncConfig {
        if let Some(enabled) = patch.enabled {
            self.config.enabled = enabled;
        }
        if let Some(mode) = patch.mode {
            self.config.mode = mode;
        }
        if let Some(value) = patch.auto_resolve_sync_conflicts {
            self.config.auto_resolve_sync_conflicts = value;
        }
        if let Some(value) = patch.conflict_resolution_mode {
            self.config.conflict_resolution_mode = value;
        }
        if let Some(port) = patch.server_port {
            if (1024.0..=65_535.0).contains(&port) {
                self.config.server_port = port;
            } else {
                self.last_error = Some("端口必须在 1024 到 65535 之间".to_owned());
            }
        }
        if let Some(host) = patch.client_host {
            self.config.client_host = host;
        }
        if let Some(code) = patch.connection_code {
            self.config.connection_code = code;
        }
        &self.config
    }

    pub fn status(&self) -> DataSyncStatus {
        DataSyncStatus {
            available: self.transport.is_some(),
            enabled: self.config.enabled,
            mode: self.config.mode,
            auto_resolve_sync_conflicts: self.config.auto_resolve_sync_conflicts,
            conflict_resolution_mode: self.config.conflict_resolution_mode,
            server_running: self.server_running,
            client_connected: self.client_connected,
            server_port: self.config.server_port,
            server_addresses: Vec::new(),
            client_host: self.config.client_host.clone(),
            connection_code: self.config.connection_code.clone(),
            revision: self.revision,
            device_id: self.device_id.clone(),
            device_name: self.device_name.clone(),
            connected_devices: self.connected_devices.clone(),
            trusted_devices: self.trusted_devices.clone(),
            last_error: self.last_error.clone(),
        }
    }

    /// Build the local snapshot from the current local stores.
    pub fn build_local_snapshot(
        &self,
        source_switch: &DataSyncSourceSwitchSnapshot,
        updated_at: f64,
    ) -> DataSyncSnapshot {
        DataSyncSnapshot {
            revision: self.revision,
            source_id: self.device_id.clone(),
            source_name: self.device_name.clone(),
            updated_at,
            data: self.local.build_snapshot_data(source_switch),
        }
    }

    /// Push the local snapshot through the transport.  Disabled sync or a
    /// missing transport is an explicit error.
    pub fn push_snapshot(
        &mut self,
        source_switch: &DataSyncSourceSwitchSnapshot,
        updated_at: f64,
    ) -> AppResult<DataSyncSnapshot> {
        if !self.config.enabled {
            return Err(AppError::Platform("局域网同步未启用".to_owned()));
        }
        self.revision += 1.0;
        let snapshot = self.build_local_snapshot(source_switch, updated_at);
        match &mut self.transport {
            Some(transport) => transport.send_snapshot(snapshot.clone()).map_err(|error| {
                self.last_error = Some(error.clone());
                AppError::Network(error)
            })?,
            None => {
                return Err(AppError::Platform("局域网同步不可用".to_owned()));
            }
        }
        self.last_error = None;
        Ok(snapshot)
    }

    /// Receive a remote snapshot.
    ///
    /// * same `source_id` → ignored (loop prevention);
    /// * unchanged merged data and favorite journal → ignored without applying
    ///   local stores (accepted revision bookkeeping still advances);
    /// * remote revision older than that source's last known revision → ignored;
    /// * otherwise the snapshot is applied locally and `Applied` is returned.
    pub fn receive_snapshot(&mut self, snapshot: DataSyncSnapshot) -> SnapshotOutcome {
        if !self.config.enabled {
            return SnapshotOutcome::IgnoredDisabled;
        }
        if snapshot.source_id == self.device_id {
            return SnapshotOutcome::IgnoredSameSource;
        }
        if self
            .source_revisions
            .get(&snapshot.source_id)
            .is_some_and(|revision| snapshot.revision < *revision)
        {
            return SnapshotOutcome::IgnoredStale;
        }
        let previous_favorite_changes = self.local.favorite_sync_changes.clone();
        let mut next_local = self.local.clone();
        next_local.apply(&snapshot.data);
        let favorite_changes_changed =
            next_local.favorite_sync_changes != previous_favorite_changes;
        let before = current_snapshot_from(&self.local);
        let after = current_snapshot_from(&next_local);
        let data_changed = !stable_equal(
            &serde_json::to_value(&before).unwrap_or(Value::Null),
            &serde_json::to_value(&after).unwrap_or(Value::Null),
        );
        if !data_changed && !favorite_changes_changed {
            self.revision = snapshot.revision;
            self.source_revisions
                .insert(snapshot.source_id.clone(), snapshot.revision);
            return SnapshotOutcome::IgnoredUnchanged;
        }
        self.local = next_local;
        self.revision = snapshot.revision;
        self.source_revisions
            .insert(snapshot.source_id.clone(), snapshot.revision);
        self.last_error = None;
        SnapshotOutcome::Applied
    }

    pub fn set_running(&mut self, server_running: bool, client_connected: bool) {
        self.server_running = server_running;
        self.client_connected = client_connected;
    }

    pub fn trust_device(&mut self, device: crate::model::data_sync::DataSyncDeviceInfo) {
        self.trusted_devices
            .retain(|item| item.device_id != device.device_id);
        self.trusted_devices.push(device);
    }

    pub fn untrust_device(&mut self, device_id: &str) {
        self.trusted_devices
            .retain(|item| item.device_id != device_id);
    }

    pub fn is_trusted(&self, device_id: &str) -> bool {
        self.trusted_devices
            .iter()
            .any(|device| device.device_id == device_id)
    }
}

fn current_snapshot_from(local: &SyncLocalState) -> DataSyncSnapshotData {
    let defaults = default_snapshot();
    DataSyncSnapshotData {
        user: DataSyncUserSnapshot {
            favorites: local.favorites.clone(),
            playlists: local.playlists.clone(),
            online_playlists: local.online_playlists.clone(),
            recently_played: local.recently_played.clone(),
            play_history: local.play_history.clone(),
            playlist_section_order: if local.playlist_section_order.is_empty() {
                defaults.user.playlist_section_order
            } else {
                local.playlist_section_order.clone()
            },
        },
        feature: DataSyncFeatureSnapshot {
            dislike_rules: local.dislike_rules.clone(),
            search_history: local.search_history.clone(),
        },
        ui: DataSyncUiSnapshot {
            theme: local.theme,
            font_family: local.font_family.clone(),
            custom_font_data_url: local.custom_font_data_url.clone(),
            global_font_size: Some(local.global_font_size.unwrap_or(16.0)),
            close_behavior: local.close_behavior,
            background_settings: local.background_settings.clone(),
            lyrics_player_mode: if local.lyrics_player_mode.is_empty() {
                defaults.ui.lyrics_player_mode.clone()
            } else {
                local.lyrics_player_mode.clone()
            },
            player_backdrop_mode: if local.player_backdrop_mode.is_empty() {
                defaults.ui.player_backdrop_mode.clone()
            } else {
                local.player_backdrop_mode.clone()
            },
        },
        download: local.download.clone(),
        source_switch: local
            .source_switch
            .clone()
            .unwrap_or(defaults.source_switch),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SnapshotOutcome {
    Applied,
    IgnoredDisabled,
    IgnoredSameSource,
    IgnoredUnchanged,
    IgnoredStale,
}

/// Build a source switch snapshot from the persisted settings state.
pub fn source_switch_snapshot(
    settings: &crate::settings::source_switch::SourceSwitchSettings,
) -> DataSyncSourceSwitchSnapshot {
    use crate::settings::source_switch::SourceSwitchStageId;
    let stage_id = |id: SourceSwitchStageId| match id {
        SourceSwitchStageId::Origin => "origin",
        SourceSwitchStageId::FindMusic => "findMusic",
        SourceSwitchStageId::Scripts => "scripts",
    };
    DataSyncSourceSwitchSnapshot {
        enabled: settings.enabled,
        remember_toggle_choices: settings.remember_toggle_choices,
        stages: settings
            .stages
            .iter()
            .map(|stage| DataSyncSourceSwitchStage {
                id: stage_id(stage.id).to_owned(),
                enabled: stage.enabled,
            })
            .collect(),
        platform_order: settings
            .platform_order
            .iter()
            .map(|platform| {
                match platform {
                    Platform::Netease => "netease",
                    Platform::Qq => "qq",
                    Platform::Kuwo => "kuwo",
                    Platform::Kugou => "kugou",
                    Platform::Migu => "migu",
                }
                .to_owned()
            })
            .collect(),
        platform_enabled: settings
            .platform_enabled
            .iter()
            .map(|(key, value)| (key.clone(), value.as_bool().unwrap_or(true)))
            .collect(),
        script_order: settings.script_order.clone(),
        script_enabled: settings
            .script_enabled
            .iter()
            .map(|(key, value)| (key.clone(), value.as_bool().unwrap_or(true)))
            .collect(),
    }
}

/// Convert a synced source switch snapshot back into persisted settings.
pub fn apply_source_switch_snapshot(
    current: &mut crate::settings::source_switch::SourceSwitchSettings,
    snapshot: &DataSyncSourceSwitchSnapshot,
) {
    current.enabled = snapshot.enabled;
    current.remember_toggle_choices = snapshot.remember_toggle_choices;
    for stage in &snapshot.stages {
        let id = match stage.id.as_str() {
            "origin" => crate::settings::source_switch::SourceSwitchStageId::Origin,
            "findMusic" => crate::settings::source_switch::SourceSwitchStageId::FindMusic,
            "scripts" => crate::settings::source_switch::SourceSwitchStageId::Scripts,
            _ => continue,
        };
        current.set_stage_enabled(id, stage.enabled);
    }
    current.platform_order = snapshot
        .platform_order
        .iter()
        .filter_map(|name| match name.as_str() {
            "netease" => Some(Platform::Netease),
            "qq" => Some(Platform::Qq),
            "kuwo" => Some(Platform::Kuwo),
            "kugou" => Some(Platform::Kugou),
            "migu" => Some(Platform::Migu),
            _ => None,
        })
        .collect();
    if !snapshot.script_order.is_empty() {
        current.sync_scripts(&snapshot.script_order);
    }
    for (id, enabled) in &snapshot.script_enabled {
        current.set_script_enabled(id, *enabled);
    }
    for (name, enabled) in &snapshot.platform_enabled {
        let platform = match name.as_str() {
            "netease" => Some(Platform::Netease),
            "qq" => Some(Platform::Qq),
            "kuwo" => Some(Platform::Kuwo),
            "kugou" => Some(Platform::Kugou),
            "migu" => Some(Platform::Migu),
            _ => None,
        };
        if let Some(platform) = platform {
            current.set_platform_enabled(platform, *enabled);
        }
    }
}

/// Default config for a desktop host (Electron default port 23332).
pub fn default_desktop_config() -> DataSyncConfig {
    DataSyncConfig {
        enabled: false,
        mode: DataSyncMode::Server,
        auto_resolve_sync_conflicts: false,
        conflict_resolution_mode:
            crate::model::data_sync::DataSyncConflictResolutionMode::MergeLocalRemote,
        server_port: crate::sync::protocol::ELECTRON_DEFAULT_DATA_SYNC_PORT as f64,
        client_host: String::new(),
        connection_code: String::new(),
    }
}

/// Default config for the renderer/web compatibility entry point (port 9527).
pub fn default_renderer_config() -> DataSyncConfig {
    DataSyncConfig {
        server_port: crate::sync::protocol::RENDERER_DEFAULT_DATA_SYNC_PORT as f64,
        ..default_desktop_config()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::protocol::ELECTRON_DEFAULT_DATA_SYNC_PORT;

    #[derive(Default)]
    struct RecordingTransport {
        sent: Vec<DataSyncSnapshot>,
    }

    impl SyncTransport for RecordingTransport {
        fn send_snapshot(&mut self, snapshot: DataSyncSnapshot) -> Result<(), String> {
            self.sent.push(snapshot);
            Ok(())
        }
    }

    fn local() -> SyncLocalState {
        SyncLocalState::default()
    }

    fn snapshot(source: &str, revision: f64, dislike: &str) -> DataSyncSnapshot {
        let mut data = default_snapshot();
        data.feature.dislike_rules = dislike.to_owned();
        data.feature.search_history = vec!["history".to_owned()];
        data.user.favorites =
            vec![serde_json::json!({"id": "1", "platform": "qq", "name": "Song"})];
        DataSyncSnapshot {
            revision,
            source_id: source.to_owned(),
            source_name: source.to_owned(),
            updated_at: 1.0,
            data,
        }
    }

    #[test]
    fn defaults_keep_the_two_distinct_ports() {
        assert_eq!(
            default_desktop_config().server_port as u16,
            ELECTRON_DEFAULT_DATA_SYNC_PORT
        );
        assert_eq!(default_renderer_config().server_port as u16, 9527);
        assert_ne!(
            default_desktop_config().server_port,
            default_renderer_config().server_port
        );
    }

    #[test]
    fn remote_snapshot_is_applied_once_and_loops_are_ignored() {
        let mut service: DataSyncService<RecordingTransport> = DataSyncService::new(
            DataSyncConfig {
                enabled: true,
                ..default_desktop_config()
            },
            local(),
            "device-a",
            "Device A",
        );
        let remote = snapshot("device-b", 1.0, "bad@song");
        assert_eq!(
            service.receive_snapshot(remote.clone()),
            SnapshotOutcome::Applied
        );
        assert_eq!(service.local().dislike_rules, "bad@song");
        assert_eq!(service.local().search_history, vec!["history"]);
        assert_eq!(service.local().favorites.len(), 1);

        // Re-receiving the same snapshot (bounce) is unchanged.
        assert_eq!(
            service.receive_snapshot(remote.clone()),
            SnapshotOutcome::IgnoredUnchanged
        );
        // Own snapshot is ignored.
        assert_eq!(
            service.receive_snapshot(snapshot("device-a", 2.0, "own")),
            SnapshotOutcome::IgnoredSameSource
        );
        // Older revision is stale.
        assert_eq!(
            service.receive_snapshot(snapshot("device-b", 0.5, "old")),
            SnapshotOutcome::IgnoredStale
        );
        assert_eq!(service.local().dislike_rules, "bad@song");
    }

    #[test]
    fn disabled_sync_ignores_snapshots_and_refuses_push() {
        let mut service: DataSyncService<RecordingTransport> =
            DataSyncService::new(default_desktop_config(), local(), "device-a", "Device A");
        assert_eq!(
            service.receive_snapshot(snapshot("device-b", 1.0, "rule")),
            SnapshotOutcome::IgnoredDisabled
        );
        let switch = default_snapshot().source_switch;
        assert!(matches!(
            service.push_snapshot(&switch, 1.0),
            Err(AppError::Platform(_))
        ));
    }

    #[test]
    fn push_snapshot_increments_revision_and_uses_transport() {
        let transport = RecordingTransport::default();
        let mut service = DataSyncService::new(
            DataSyncConfig {
                enabled: true,
                ..default_desktop_config()
            },
            local(),
            "device-a",
            "Device A",
        )
        .with_transport(transport);
        let switch = default_snapshot().source_switch;
        let first = service.push_snapshot(&switch, 10.0).unwrap();
        let second = service.push_snapshot(&switch, 11.0).unwrap();
        assert_eq!(first.revision, 1.0);
        assert_eq!(second.revision, 2.0);
        assert_eq!(first.source_id, "device-a");
        assert_eq!(service.status().revision, 2.0);
        assert!(service.status().available);
    }

    #[test]
    fn favorite_merge_keeps_local_pending_changes_and_new_remote_entries() {
        let mut service: DataSyncService<RecordingTransport> = DataSyncService::new(
            DataSyncConfig {
                enabled: true,
                ..default_desktop_config()
            },
            local(),
            "device-a",
            "Device A",
        );
        service.local_mut().favorites = vec![serde_json::json!({"id": "local", "platform": "qq"})];
        service.local_mut().favorite_sync_changes.insert(
            "qq:local".to_owned(),
            crate::sync::merge::FavoriteSyncChange::Remove,
        );
        let remote = snapshot("device-b", 1.0, "");
        assert_eq!(service.receive_snapshot(remote), SnapshotOutcome::Applied);
        let favorites = &service.local().favorites;
        assert!(favorites.iter().any(|item| item["id"] == "1"));
        assert!(!favorites.iter().any(|item| item["id"] == "local"));
    }

    #[test]
    fn feature_snapshot_includes_dislike_rules_and_round_trips_between_two_devices() {
        let mut a: DataSyncService<RecordingTransport> = DataSyncService::new(
            DataSyncConfig {
                enabled: true,
                ..default_desktop_config()
            },
            SyncLocalState {
                dislike_rules: "bad@song".to_owned(),
                search_history: vec!["q".to_owned()],
                ..SyncLocalState::default()
            },
            "device-a",
            "Device A",
        )
        .with_transport(RecordingTransport::default());
        let mut b: DataSyncService<RecordingTransport> = DataSyncService::new(
            DataSyncConfig {
                enabled: true,
                ..default_desktop_config()
            },
            SyncLocalState::default(),
            "device-b",
            "Device B",
        );
        let switch = default_snapshot().source_switch;
        let sent = a.push_snapshot(&switch, 5.0).unwrap();
        assert_eq!(sent.data.feature.dislike_rules, "bad@song");
        assert_eq!(b.receive_snapshot(sent), SnapshotOutcome::Applied);
        assert_eq!(b.local().dislike_rules, "bad@song");
        assert_eq!(b.local().search_history, vec!["q"]);
    }

    #[test]
    fn config_update_validates_port_and_tracks_trusted_devices() {
        let mut service: DataSyncService<RecordingTransport> =
            DataSyncService::new(default_desktop_config(), local(), "device-a", "Device A");
        service.update_config(crate::model::data_sync::DataSyncConfigPatch {
            server_port: Some(80.0),
            ..crate::model::data_sync::DataSyncConfigPatch::default()
        });
        assert_eq!(
            service.config().server_port as u16,
            ELECTRON_DEFAULT_DATA_SYNC_PORT
        );
        assert!(service.status().last_error.is_some());
        service.update_config(crate::model::data_sync::DataSyncConfigPatch {
            server_port: Some(24000.0),
            ..crate::model::data_sync::DataSyncConfigPatch::default()
        });
        assert_eq!(service.config().server_port, 24000.0);

        let device = crate::model::data_sync::DataSyncDeviceInfo {
            device_id: "device-b".to_owned(),
            device_name: "B".to_owned(),
            platform: "linux".to_owned(),
            version: "1.3.8".to_owned(),
            connected_at: 1.0,
            last_seen_at: 1.0,
        };
        assert!(!service.is_trusted("device-b"));
        service.trust_device(device);
        assert!(service.is_trusted("device-b"));
        service.untrust_device("device-b");
        assert!(!service.is_trusted("device-b"));
    }

    #[test]
    fn source_switch_settings_round_trip_through_sync_snapshot() {
        let mut settings = crate::settings::source_switch::SourceSwitchSettings::default();
        settings.set_enabled(true);
        settings.set_platform_enabled(Platform::Kugou, false);
        settings.platform_order = vec![
            Platform::Qq,
            Platform::Kuwo,
            Platform::Migu,
            Platform::Netease,
            Platform::Kugou,
        ];
        settings.sync_scripts(&["second".to_owned(), "first".to_owned()]);
        settings.set_script_enabled("first", false);
        let snapshot = source_switch_snapshot(&settings);
        assert_eq!(
            snapshot.platform_order,
            vec!["qq", "kuwo", "migu", "netease", "kugou"]
        );
        assert!(!snapshot.platform_enabled["kugou"]);
        assert_eq!(snapshot.script_order, vec!["second", "first"]);
        assert!(!snapshot.script_enabled["first"]);

        let mut restored = crate::settings::source_switch::SourceSwitchSettings::default();
        apply_source_switch_snapshot(&mut restored, &snapshot);
        assert!(restored.enabled);
        assert_eq!(restored.platform_order, settings.platform_order);
        assert!(!restored.platform_enabled["kugou"].as_bool().unwrap_or(true));
        assert_eq!(restored.script_order, vec!["second", "first"]);
        assert_eq!(restored.script_enabled["first"], serde_json::json!(false));
    }

    #[test]
    fn empty_snapshot_helpers_and_default_snapshot_shape() {
        let data = default_snapshot();
        assert!(snapshot_data_is_empty(&data));
        assert!(!snapshot_data_is_empty(&snapshot("b", 1.0, "rule").data));
        assert_eq!(
            data.user.playlist_section_order,
            vec!["custom", "local", "online"]
        );
        assert_eq!(data.ui.theme, DataSyncTheme::Dark);
    }
}
