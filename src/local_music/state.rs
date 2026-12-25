use serde::{Deserialize, Serialize};

#[cfg(not(target_arch = "wasm32"))]
use icu_collator::{CollatorBorrowed, CollatorPreferences};
#[cfg(not(target_arch = "wasm32"))]
use icu_locale::locale;

use crate::local_music::library::normalize_folders;
use crate::model::song::{Song, SongPlatform};

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum LocalMusicTagPriority {
    #[default]
    EmbeddedFirst,
    ExternalFirst,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalMusicState {
    #[serde(default)]
    pub folders: Vec<String>,
    #[serde(default)]
    pub songs: Vec<Song>,
    #[serde(skip_serializing, default)]
    pub is_scanning: bool,
    #[serde(default)]
    pub last_scanned_at: Option<String>,
    #[serde(skip_serializing, default)]
    pub scan_error: Option<String>,
    #[serde(default)]
    pub tag_priority: LocalMusicTagPriority,
}

impl LocalMusicState {
    /// Parse the persisted `local-music` store document in the legacy shape:
    /// folders, songs, `lastScannedAt` and `tagPriority`.
    pub fn from_document(value: Option<&serde_json::Value>) -> Self {
        let Some(value) = value else {
            return Self::default();
        };
        let raw = value.get("state").unwrap_or(value);
        let folders = raw
            .get("folders")
            .and_then(serde_json::Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let songs = raw
            .get("songs")
            .and_then(serde_json::Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| serde_json::from_value::<Song>(item.clone()).ok())
                    .collect()
            })
            .unwrap_or_default();
        let last_scanned_at = raw
            .get("lastScannedAt")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        let tag_priority = raw
            .get("tagPriority")
            .and_then(|value| serde_json::from_value::<LocalMusicTagPriority>(value.clone()).ok())
            .unwrap_or_default();
        Self {
            folders,
            songs,
            last_scanned_at,
            tag_priority,
            ..Self::default()
        }
    }

    /// Serialize in the legacy Zustand envelope shape (volatile scan fields
    /// are intentionally omitted, matching `partialize`).
    pub fn to_document(&self) -> serde_json::Value {
        serde_json::json!({
            "state": {
                "folders": self.folders,
                "songs": self.songs,
                "lastScannedAt": self.last_scanned_at,
                "tagPriority": self.tag_priority,
            },
            "version": 0,
        })
    }
}

impl LocalMusicState {
    pub fn begin_scan(&mut self) {
        self.is_scanning = true;
        self.scan_error = None;
    }

    pub fn complete_scan(&mut self, folders: Vec<String>, songs: Vec<Song>, scanned_at: String) {
        self.folders = normalize_folders(&folders);
        #[cfg(not(target_arch = "wasm32"))]
        {
            let collator = CollatorBorrowed::try_new(
                CollatorPreferences::from(locale!("zh-CN")),
                Default::default(),
            )
            .expect("the compiled zh-CN collation data is available");
            self.folders
                .sort_by(|left, right| collator.compare(left, right));
        }
        #[cfg(target_arch = "wasm32")]
        self.folders.sort();
        self.songs = songs;
        self.last_scanned_at = Some(scanned_at);
        self.scan_error = None;
        self.is_scanning = false;
    }

    pub fn fail_scan(&mut self, message: String) {
        self.is_scanning = false;
        self.scan_error = Some(message);
    }

    pub fn clear_folders(&mut self) {
        self.folders.clear();
        self.songs.clear();
        self.is_scanning = false;
        self.last_scanned_at = None;
        self.scan_error = None;
    }

    pub fn replace_song(&mut self, song: &Song) -> bool {
        if song.platform != SongPlatform::Local
            || !song
                .local_path
                .as_deref()
                .is_some_and(|path| !path.is_empty())
        {
            return false;
        }

        let mut changed = false;
        for existing in &mut self.songs {
            if existing.platform != SongPlatform::Local || existing.local_path != song.local_path {
                continue;
            }

            changed = true;
            let mut updated = song.clone();
            if existing.url.as_deref().is_some_and(|url| !url.is_empty()) {
                updated.url.clone_from(&existing.url);
            }
            *existing = updated;
        }
        changed
    }
}

#[cfg(test)]
mod persistence_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn local_music_document_round_trips_folders_songs_and_priority() {
        let mut state = LocalMusicState::default();
        state.complete_scan(
            vec!["/music".to_owned()],
            vec![
                serde_json::from_value(json!({
                    "id": "local:/music/a.mp3",
                    "name": "A",
                    "artist": "Artist",
                    "album": "Album",
                    "duration": 12.0,
                    "platform": "local",
                    "localPath": "/music/a.mp3"
                }))
                .unwrap(),
            ],
            "2024-01-01T00:00:00.000Z".to_owned(),
        );
        state.tag_priority = LocalMusicTagPriority::ExternalFirst;
        let document = state.to_document();
        let restored = LocalMusicState::from_document(Some(&document));
        assert_eq!(restored.folders, state.folders);
        assert_eq!(restored.songs, state.songs);
        assert_eq!(restored.last_scanned_at, state.last_scanned_at);
        assert_eq!(restored.tag_priority, LocalMusicTagPriority::ExternalFirst);
        assert!(!restored.is_scanning);
        assert!(restored.scan_error.is_none());
    }

    #[test]
    fn local_music_document_defaults_when_empty_or_corrupt() {
        assert_eq!(
            LocalMusicState::from_document(None),
            LocalMusicState::default()
        );
        let restored = LocalMusicState::from_document(Some(&json!({
            "state": {"folders": ["/a"], "songs": [{"bad": true}], "tagPriority": "bogus"}
        })));
        assert_eq!(restored.folders, vec!["/a"]);
        assert!(restored.songs.is_empty());
        assert_eq!(restored.tag_priority, LocalMusicTagPriority::EmbeddedFirst);
    }
}
