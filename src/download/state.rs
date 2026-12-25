use chrono::DateTime;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{AppError, AppResult};
use std::cmp::Ordering;

pub const DOWNLOAD_FILE_NAME_PARTS: [DownloadFileNamePart; 3] = [
    DownloadFileNamePart::Artist,
    DownloadFileNamePart::Album,
    DownloadFileNamePart::Title,
];
pub const DEFAULT_DOWNLOAD_FILE_NAME_PARTS: [DownloadFileNamePart; 2] =
    [DownloadFileNamePart::Artist, DownloadFileNamePart::Title];
pub const DEFAULT_DOWNLOAD_FILE_NAME_SEPARATOR: &str = "-";
const MAX_TASK_HISTORY: usize = 100;
const MAX_SEPARATOR_UTF16_UNITS: usize = 12;

pub const WEB_DOWNLOAD_UNSUPPORTED_MESSAGE: &str = "当前环境不支持下载功能，请在桌面端使用";

/// Whether the current target can perform native file downloads.
///
/// The Web build keeps download state for hydration/visibility, but must not
/// pretend that it can write a native target directory.
pub const fn download_supported() -> bool {
    cfg!(not(target_arch = "wasm32"))
}

pub fn ensure_download_supported() -> AppResult<()> {
    if download_supported() {
        return Ok(());
    }
    Err(AppError::InvalidInput(
        WEB_DOWNLOAD_UNSUPPORTED_MESSAGE.to_owned(),
    ))
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DownloadTaskStatus {
    Pending,
    Downloading,
    Completed,
    Failed,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DownloadFileNamePart {
    Artist,
    Album,
    Title,
}

impl DownloadFileNamePart {
    fn from_value(value: &Value) -> Option<Self> {
        match value.as_str()? {
            "artist" => Some(Self::Artist),
            "album" => Some(Self::Album),
            "title" => Some(Self::Title),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadTask {
    pub id: String,
    pub song_id: String,
    pub song_name: String,
    pub artist: String,
    pub album: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<String>,
    pub status: DownloadTaskStatus,
    pub progress: f64,
    pub target_directory: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DownloadTaskPatch {
    pub song_id: Option<String>,
    pub song_name: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub quality: Option<Option<String>>,
    pub status: Option<DownloadTaskStatus>,
    pub progress: Option<f64>,
    pub target_directory: Option<String>,
    pub file_path: Option<Option<String>>,
    pub error: Option<Option<String>>,
    pub warning: Option<Option<String>>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadState {
    pub default_download_directory: String,
    pub download_directory: String,
    pub download_file_name_rule_enabled: bool,
    pub download_file_name_parts: Vec<DownloadFileNamePart>,
    pub download_file_name_separator: String,
    pub save_external_metadata_files: bool,
    pub tasks: Vec<DownloadTask>,
}

impl Default for DownloadState {
    fn default() -> Self {
        Self {
            default_download_directory: String::new(),
            download_directory: String::new(),
            download_file_name_rule_enabled: false,
            download_file_name_parts: DEFAULT_DOWNLOAD_FILE_NAME_PARTS.to_vec(),
            download_file_name_separator: DEFAULT_DOWNLOAD_FILE_NAME_SEPARATOR.to_owned(),
            save_external_metadata_files: false,
            tasks: Vec::new(),
        }
    }
}

pub fn normalize_download_file_name_parts(value: Option<&Value>) -> Vec<DownloadFileNamePart> {
    let Some(values) = value.and_then(Value::as_array) else {
        return DEFAULT_DOWNLOAD_FILE_NAME_PARTS.to_vec();
    };
    let mut parts = Vec::new();
    for value in values {
        let Some(part) = DownloadFileNamePart::from_value(value) else {
            continue;
        };
        if !parts.contains(&part) {
            parts.push(part);
        }
    }
    if parts.is_empty() {
        return DEFAULT_DOWNLOAD_FILE_NAME_PARTS.to_vec();
    }
    parts
}

pub fn normalize_download_file_name_separator(value: Option<&Value>) -> String {
    let Some(separator) = value.and_then(Value::as_str) else {
        return DEFAULT_DOWNLOAD_FILE_NAME_SEPARATOR.to_owned();
    };
    let mut normalized = String::new();
    let mut units = 0;
    for character in separator.chars() {
        if matches!(character, '<' | '>' | ':' | '"' | '/' | '\\' | '?' | '*')
            || ('\u{0000}'..='\u{001f}').contains(&character)
        {
            continue;
        }
        let character = if character == '|' { '｜' } else { character };
        let next_units = character.len_utf16();
        if units + next_units > MAX_SEPARATOR_UTF16_UNITS {
            break;
        }
        normalized.push(character);
        units += next_units;
    }
    if normalized.is_empty() {
        return DEFAULT_DOWNLOAD_FILE_NAME_SEPARATOR.to_owned();
    }
    normalized
}

impl DownloadState {
    pub fn set_default_download_directory(&mut self, path: String) {
        self.default_download_directory = path.clone();
        if self.download_directory.is_empty() {
            self.download_directory = path;
        }
    }

    pub fn set_download_directory(&mut self, path: String) {
        self.download_directory = path;
    }

    pub fn set_download_file_name_rule_enabled(&mut self, enabled: bool) {
        self.download_file_name_rule_enabled = enabled;
    }

    pub fn set_download_file_name_parts(&mut self, parts: Option<&Value>) {
        self.download_file_name_parts = normalize_download_file_name_parts(parts);
    }

    pub fn set_download_file_name_separator(&mut self, separator: Option<&Value>) {
        self.download_file_name_separator = normalize_download_file_name_separator(separator);
    }

    pub fn set_save_external_metadata_files(&mut self, enabled: bool) {
        self.save_external_metadata_files = enabled;
    }

    pub fn reset_download_file_name_rule(&mut self) {
        self.download_file_name_parts = DEFAULT_DOWNLOAD_FILE_NAME_PARTS.to_vec();
        self.download_file_name_separator = DEFAULT_DOWNLOAD_FILE_NAME_SEPARATOR.to_owned();
    }

    pub fn upsert_task(&mut self, task: DownloadTask) {
        if let Some(existing) = self
            .tasks
            .iter_mut()
            .find(|existing| existing.id == task.id)
        {
            *existing = task;
        } else {
            self.tasks.push(task);
        }
        self.sort_tasks();
    }

    pub fn update_task(&mut self, task_id: &str, patch: DownloadTaskPatch, now: &str) {
        let Some(task) = self.tasks.iter_mut().find(|task| task.id == task_id) else {
            return;
        };
        if let Some(song_id) = patch.song_id {
            task.song_id = song_id;
        }
        if let Some(song_name) = patch.song_name {
            task.song_name = song_name;
        }
        if let Some(artist) = patch.artist {
            task.artist = artist;
        }
        if let Some(album) = patch.album {
            task.album = album;
        }
        if let Some(quality) = patch.quality {
            task.quality = quality;
        }
        if let Some(status) = patch.status {
            task.status = status;
        }
        if let Some(progress) = patch.progress {
            task.progress = progress;
        }
        if let Some(target_directory) = patch.target_directory {
            task.target_directory = target_directory;
        }
        if let Some(file_path) = patch.file_path {
            task.file_path = file_path;
        }
        if let Some(error) = patch.error {
            task.error = error;
        }
        if let Some(warning) = patch.warning {
            task.warning = warning;
        }
        if let Some(created_at) = patch.created_at {
            task.created_at = created_at;
        }
        task.updated_at = patch
            .updated_at
            .filter(|updated_at| !updated_at.is_empty())
            .unwrap_or_else(|| now.to_owned());
        self.sort_tasks();
    }

    pub fn remove_task(&mut self, task_id: &str) {
        self.tasks.retain(|task| task.id != task_id);
    }

    pub fn clear_completed(&mut self) {
        self.tasks
            .retain(|task| task.status != DownloadTaskStatus::Completed);
    }

    pub fn clear_failed(&mut self) {
        self.tasks
            .retain(|task| task.status != DownloadTaskStatus::Failed);
    }

    pub fn clear_downloading(&mut self) {
        self.tasks.retain(|task| {
            !matches!(
                task.status,
                DownloadTaskStatus::Pending | DownloadTaskStatus::Downloading
            )
        });
    }

    fn sort_tasks(&mut self) {
        for index in 1..self.tasks.len() {
            let mut current = index;
            while current > 0 {
                let order = match (
                    parse_timestamp(&self.tasks[current].created_at),
                    parse_timestamp(&self.tasks[current - 1].created_at),
                ) {
                    (Some(current_time), Some(previous_time)) => previous_time.cmp(&current_time),
                    _ => Ordering::Equal,
                };
                if order != Ordering::Less {
                    break;
                }
                self.tasks.swap(current, current - 1);
                current -= 1;
            }
        }
        self.tasks.truncate(MAX_TASK_HISTORY);
    }
}

fn parse_timestamp(value: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|timestamp| timestamp.timestamp_millis())
}

/// Build the download file-name rule from the stored task preferences.
/// Mirrors `downloadManager.downloadSong` passing the flattened rule into
/// `startSongDownload`.
#[cfg(not(target_arch = "wasm32"))]
impl DownloadState {
    pub fn file_name_rule(&self) -> crate::download::files::DownloadFileNameRule {
        crate::download::files::DownloadFileNameRule {
            enabled: self.download_file_name_rule_enabled,
            parts: self.download_file_name_parts.clone(),
            separator: self.download_file_name_separator.clone(),
        }
    }

    /// Resolve the effective target directory (explicit directory, then the
    /// platform default), matching `resolveTaskDirectory`.
    pub fn resolve_target_directory(&self) -> Option<String> {
        let directory = if self.download_directory.trim().is_empty() {
            self.default_download_directory.trim()
        } else {
            self.download_directory.trim()
        };
        (!directory.is_empty()).then(|| directory.to_owned())
    }
}

impl DownloadState {
    /// Normalize a `{state, version}` persisted `download` document.
    ///
    /// Missing fields fall back to the legacy defaults; file name parts and
    /// separator are sanitized with the same helpers the legacy store uses;
    /// the task history is capped at 100 entries sorted by newest first.
    pub fn from_document(value: Option<&Value>) -> Self {
        let Some(value) = value else {
            return Self::default();
        };
        let raw = value.get("state").unwrap_or(value);
        let mut state = Self::default();
        let text = |key: &str| {
            raw.get(key)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .unwrap_or_default()
        };
        state.default_download_directory = text("defaultDownloadDirectory");
        state.download_directory = text("downloadDirectory");
        state.download_file_name_rule_enabled = raw
            .get("downloadFileNameRuleEnabled")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        state.download_file_name_parts =
            normalize_download_file_name_parts(raw.get("downloadFileNameParts"));
        state.download_file_name_separator =
            normalize_download_file_name_separator(raw.get("downloadFileNameSeparator"));
        state.save_external_metadata_files = raw
            .get("saveExternalMetadataFiles")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if let Some(tasks) = raw.get("tasks").and_then(Value::as_array) {
            let mut parsed = tasks
                .iter()
                .filter_map(|task| serde_json::from_value::<DownloadTask>(task.clone()).ok())
                .collect::<Vec<_>>();
            parsed.sort_by(|left, right| {
                match (
                    parse_timestamp(&right.created_at),
                    parse_timestamp(&left.created_at),
                ) {
                    (Some(right_time), Some(left_time)) => right_time.cmp(&left_time),
                    _ => Ordering::Equal,
                }
            });
            parsed.truncate(MAX_TASK_HISTORY);
            state.tasks = parsed;
        }
        state
    }

    /// Serialize in the Zustand envelope shape used by the legacy `download`
    /// document.
    pub fn to_document(&self) -> Value {
        serde_json::json!({
            "state": {
                "defaultDownloadDirectory": self.default_download_directory,
                "downloadDirectory": self.download_directory,
                "downloadFileNameRuleEnabled": self.download_file_name_rule_enabled,
                "downloadFileNameParts": self.download_file_name_parts,
                "downloadFileNameSeparator": self.download_file_name_separator,
                "saveExternalMetadataFiles": self.save_external_metadata_files,
                "tasks": self.tasks,
            },
            "version": 0,
        })
    }
}

#[cfg(test)]
mod persistence_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn download_state_document_round_trip_sanitizes_rule_and_caps_history() {
        let state = DownloadState::from_document(Some(&json!({
            "state": {
                "defaultDownloadDirectory": "/home/me/Music",
                "downloadDirectory": "/data",
                "downloadFileNameRuleEnabled": true,
                "downloadFileNameParts": ["artist", "artist", "bogus", "title"],
                "downloadFileNameSeparator": "a/b\\c",
                "saveExternalMetadataFiles": true,
                "tasks": [
                    {"id": "old", "songId": "1", "songName": "Old", "artist": "A", "album": "AL", "status": "completed", "progress": 100.0, "targetDirectory": "/data", "createdAt": "2024-01-01T00:00:00.000Z", "updatedAt": "2024-01-01T00:00:00.000Z"},
                    {"id": "new", "songId": "2", "songName": "New", "artist": "B", "album": "AL", "status": "failed", "progress": 0.0, "targetDirectory": "/data", "createdAt": "2024-02-01T00:00:00.000Z", "updatedAt": "2024-02-01T00:00:00.000Z"}
                ]
            }
        })));
        assert_eq!(
            state.download_file_name_parts,
            vec![DownloadFileNamePart::Artist, DownloadFileNamePart::Title]
        );
        assert_eq!(state.download_file_name_separator, "abc");
        assert!(state.download_file_name_rule_enabled);
        assert!(state.save_external_metadata_files);
        assert_eq!(state.tasks[0].id, "new");
        assert_eq!(state.tasks[1].id, "old");

        let restored = DownloadState::from_document(Some(&state.to_document()));
        assert_eq!(restored, state);
    }

    #[test]
    fn download_state_defaults_on_missing_or_corrupt_input() {
        let state = DownloadState::from_document(None);
        assert_eq!(
            state.download_file_name_parts,
            DEFAULT_DOWNLOAD_FILE_NAME_PARTS.to_vec()
        );
        assert_eq!(
            state.download_file_name_separator,
            DEFAULT_DOWNLOAD_FILE_NAME_SEPARATOR
        );
        assert!(state.tasks.is_empty());
        let corrupt = DownloadState::from_document(Some(&json!({"state": "nope"})));
        assert_eq!(corrupt, DownloadState::default());
    }
}
