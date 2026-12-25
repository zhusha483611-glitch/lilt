use crate::model::data_sync::{
    DataSyncDownloadSnapshot, DataSyncFeatureSnapshot, DataSyncSnapshotData,
    DataSyncSourceSwitchSnapshot, DataSyncSourceSwitchStage, DataSyncTheme, DataSyncUiSnapshot,
    DataSyncUserSnapshot,
};
use serde_json::Value;
use std::collections::BTreeMap;

pub fn default_snapshot() -> DataSyncSnapshotData {
    DataSyncSnapshotData {
        user: DataSyncUserSnapshot {
            favorites: Vec::new(),
            playlists: Vec::new(),
            online_playlists: Vec::new(),
            recently_played: Vec::new(),
            play_history: Vec::new(),
            playlist_section_order: vec!["custom".into(), "local".into(), "online".into()],
        },
        feature: DataSyncFeatureSnapshot {
            dislike_rules: String::new(),
            search_history: Vec::new(),
        },
        ui: DataSyncUiSnapshot {
            theme: DataSyncTheme::Dark,
            font_family: String::new(),
            custom_font_data_url: String::new(),
            global_font_size: Some(16.0),
            close_behavior: crate::model::data_sync::DataSyncCloseBehavior::Ask,
            background_settings: BTreeMap::new(),
            lyrics_player_mode: "default".into(),
            player_backdrop_mode: "dynamic".into(),
        },
        download: DataSyncDownloadSnapshot {
            download_file_name_rule_enabled: false,
            download_file_name_parts: vec!["artist".into(), "title".into()],
            download_file_name_separator: "-".into(),
            save_external_metadata_files: false,
        },
        source_switch: DataSyncSourceSwitchSnapshot {
            enabled: true,
            remember_toggle_choices: true,
            stages: ["origin", "findMusic", "scripts"]
                .into_iter()
                .map(|id| DataSyncSourceSwitchStage {
                    id: id.into(),
                    enabled: true,
                })
                .collect(),
            platform_order: ["kuwo", "kugou", "migu", "netease", "qq"]
                .into_iter()
                .map(str::to_owned)
                .collect(),
            platform_enabled: ["netease", "qq", "kuwo", "kugou", "migu"]
                .into_iter()
                .map(|platform| (platform.to_owned(), true))
                .collect(),
            script_order: Vec::new(),
            script_enabled: BTreeMap::new(),
        },
    }
}

pub fn clone_snapshot(snapshot: &DataSyncSnapshotData) -> DataSyncSnapshotData {
    let mut cloned = snapshot.clone();
    if cloned.ui.global_font_size.is_none() {
        cloned.ui.global_font_size = Some(16.0);
    }
    cloned
}

pub fn stable_equal(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Null, Value::Null) => true,
        (Value::Bool(left), Value::Bool(right)) => left == right,
        (Value::Number(left), Value::Number(right)) => left.as_f64() == right.as_f64(),
        (Value::String(left), Value::String(right)) => left == right,
        (Value::Array(left), Value::Array(right)) => {
            left.len() == right.len()
                && left
                    .iter()
                    .zip(right)
                    .all(|(left, right)| stable_equal(left, right))
        }
        (Value::Object(left), Value::Object(right)) => {
            left.len() == right.len()
                && left.iter().all(|(key, left_value)| {
                    right
                        .get(key)
                        .is_some_and(|right_value| stable_equal(left_value, right_value))
                })
        }
        _ => false,
    }
}
