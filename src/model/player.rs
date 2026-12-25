use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::song::Song;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LyricsPlayerMode {
    Default,
    Amll,
    Mineradio,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PlayMode {
    #[default]
    Sequence,
    Loop,
    Single,
    Shuffle,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerState {
    pub current_song: Option<Song>,
    pub playlist: Vec<Song>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub playlist_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub playlist_name: Option<String>,
    pub is_playing: bool,
    pub current_time: f64,
    pub duration: f64,
    pub volume: f64,
    pub is_muted: bool,
    pub play_mode: PlayMode,
    pub is_loading: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioEffectsState {
    pub audio_visualization_enabled: bool,
    pub eq_enabled: bool,
    pub eq_preset_id: String,
    pub eq_gains: BTreeMap<i32, f64>,
    pub reverb_enabled: bool,
    pub reverb_preset_id: String,
    pub reverb_main_gain: f64,
    pub reverb_send_gain: f64,
    pub spatial_audio_enabled: bool,
    pub spatial_audio_radius: f64,
    pub spatial_audio_speed: f64,
    pub playback_rate: f64,
    pub loudness_eq_enabled: bool,
    pub loudness_target_db: f64,
}

impl PlayMode {
    /// Cycle order used by the player bar button: sequence → loop → single →
    /// shuffle → sequence.
    pub fn next(self) -> Self {
        match self {
            Self::Sequence => Self::Loop,
            Self::Loop => Self::Single,
            Self::Single => Self::Shuffle,
            Self::Shuffle => Self::Sequence,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Sequence => "顺序播放",
            Self::Loop => "列表循环",
            Self::Single => "单曲循环",
            Self::Shuffle => "随机播放",
        }
    }
}

pub const DEFAULT_VOLUME: f64 = 0.8;
pub const DEFAULT_QUALITY: &str = "320k";
pub const DEFAULT_AUDIO_OUTPUT_DEVICE: &str = "default";
pub const MAX_PRELOAD_SONG_COUNT: u32 = 3;

/// Persisted subset of the player store, matching `partializePlayerState` in
/// `src/stores/playerStore.ts`.  Runtime-only URLs are stripped before writing.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedPlayerState {
    pub volume: f64,
    pub is_muted: bool,
    pub play_mode: PlayMode,
    pub quality: String,
    #[serde(default)]
    pub preload_song_count: u32,
    #[serde(default = "default_auto_temporary_source_switch")]
    pub auto_temporary_source_switch: bool,
    pub audio_effects: AudioEffectsState,
    #[serde(default = "default_audio_output_device_id")]
    pub audio_output_device_id: String,
    #[serde(default)]
    pub playlist_id: Option<String>,
    #[serde(default)]
    pub playlist_name: Option<String>,
    #[serde(default)]
    pub playlist: Vec<Song>,
    #[serde(default)]
    pub current_song: Option<Song>,
}

fn default_auto_temporary_source_switch() -> bool {
    true
}

fn default_audio_output_device_id() -> String {
    DEFAULT_AUDIO_OUTPUT_DEVICE.to_owned()
}

impl Default for PersistedPlayerState {
    fn default() -> Self {
        Self {
            volume: DEFAULT_VOLUME,
            is_muted: false,
            play_mode: PlayMode::Sequence,
            quality: DEFAULT_QUALITY.to_owned(),
            preload_song_count: 0,
            auto_temporary_source_switch: true,
            audio_effects: AudioEffectsState::default(),
            audio_output_device_id: DEFAULT_AUDIO_OUTPUT_DEVICE.to_owned(),
            playlist_id: None,
            playlist_name: None,
            playlist: Vec::new(),
            current_song: None,
        }
    }
}

impl PersistedPlayerState {
    /// Parse the persisted `player` document (Zustand envelope or raw state).
    ///
    /// Missing fields use the legacy defaults; invalid volume is clamped to
    /// `0..=1`; preload count is clamped to `0..=3`; runtime URL fields are
    /// dropped as they may have expired.
    pub fn from_document(value: Option<&serde_json::Value>) -> Self {
        let Some(value) = value else {
            return Self::default();
        };
        let raw = value.get("state").unwrap_or(value);
        let defaults = Self::default();
        let volume = raw
            .get("volume")
            .and_then(serde_json::Value::as_f64)
            .filter(|value| value.is_finite())
            .map(|value| value.clamp(0.0, 1.0))
            .unwrap_or(defaults.volume);
        let play_mode = raw
            .get("playMode")
            .and_then(|value| serde_json::from_value::<PlayMode>(value.clone()).ok())
            .unwrap_or(defaults.play_mode);
        let quality = raw
            .get("quality")
            .and_then(serde_json::Value::as_str)
            .filter(|value| !value.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or(defaults.quality);
        let preload_song_count = raw
            .get("preloadSongCount")
            .and_then(|value| value.as_u64())
            .map(|value| (value as u32).min(MAX_PRELOAD_SONG_COUNT))
            .unwrap_or(defaults.preload_song_count);
        let audio_effects = raw
            .get("audioEffects")
            .and_then(|value| serde_json::from_value::<AudioEffectsState>(value.clone()).ok())
            .map(normalize_persisted_effects)
            .unwrap_or_default();
        let audio_output_device_id = raw
            .get("audioOutputDeviceId")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .unwrap_or(defaults.audio_output_device_id);
        let playlist = raw
            .get("playlist")
            .and_then(serde_json::Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| serde_json::from_value::<Song>(item.clone()).ok())
                    .map(strip_runtime_url)
                    .collect()
            })
            .unwrap_or_default();
        let current_song = raw
            .get("currentSong")
            .and_then(|item| serde_json::from_value::<Song>(item.clone()).ok())
            .map(strip_runtime_url);
        let playlist_id = raw
            .get("playlistId")
            .and_then(serde_json::Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        let playlist_name = raw
            .get("playlistName")
            .and_then(serde_json::Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        let auto_temporary_source_switch = raw
            .get("autoTemporarySourceSwitch")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(defaults.auto_temporary_source_switch);
        Self {
            volume,
            is_muted: raw
                .get("isMuted")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            play_mode,
            quality,
            preload_song_count,
            auto_temporary_source_switch,
            audio_effects,
            audio_output_device_id,
            playlist_id,
            playlist_name,
            playlist,
            current_song,
        }
    }

    /// Serialize the persisted state in the Zustand envelope shape, stripping
    /// runtime URLs from songs.
    pub fn to_document(&self) -> serde_json::Value {
        let sanitized = Self {
            playlist: self
                .playlist
                .iter()
                .cloned()
                .map(strip_runtime_url)
                .collect(),
            current_song: self.current_song.clone().map(strip_runtime_url),
            ..self.clone()
        };
        serde_json::json!({
            "state": sanitized,
            "version": 0,
        })
    }
}

fn strip_runtime_url(mut song: Song) -> Song {
    song.url = None;
    song
}

fn normalize_persisted_effects(mut effects: AudioEffectsState) -> AudioEffectsState {
    let defaults = AudioEffectsState::default();
    let mut gains = defaults.eq_gains.clone();
    for (frequency, gain) in &effects.eq_gains {
        if crate::playback::effects::EQ_FREQUENCIES.contains(frequency) && gain.is_finite() {
            gains.insert(*frequency, gain.clamp(-12.0, 12.0));
        }
    }
    effects.eq_gains = gains;
    effects.playback_rate = if effects.playback_rate.is_finite() {
        ((effects.playback_rate * 100.0).round() / 100.0).clamp(0.5, 1.5)
    } else {
        1.0
    };
    effects.loudness_target_db =
        crate::playback::effects::normalize_loudness_target_db(effects.loudness_target_db);
    effects.reverb_main_gain = if effects.reverb_main_gain.is_finite() {
        effects.reverb_main_gain.clamp(0.0, 100.0)
    } else {
        defaults.reverb_main_gain
    };
    effects.reverb_send_gain = if effects.reverb_send_gain.is_finite() {
        effects.reverb_send_gain.clamp(0.0, 100.0)
    } else {
        defaults.reverb_send_gain
    };
    effects.spatial_audio_radius = if effects.spatial_audio_radius.is_finite() {
        effects.spatial_audio_radius.clamp(0.0, 100.0)
    } else {
        defaults.spatial_audio_radius
    };
    effects.spatial_audio_speed = if effects.spatial_audio_speed.is_finite() {
        effects.spatial_audio_speed.clamp(0.0, 100.0)
    } else {
        defaults.spatial_audio_speed
    };
    effects
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persisted_playback_rate_matches_legacy_bounds() {
        let mut document = PersistedPlayerState::default().to_document();
        document["state"]["audioEffects"]["playbackRate"] = serde_json::json!(4.0);
        let high = PersistedPlayerState::from_document(Some(&document));
        assert_eq!(high.audio_effects.playback_rate, 1.5);

        document["state"]["audioEffects"]["playbackRate"] = serde_json::json!(0.1);
        let low = PersistedPlayerState::from_document(Some(&document));
        assert_eq!(low.audio_effects.playback_rate, 0.5);

        document["state"]["audioEffects"]["playbackRate"] = serde_json::json!(1.236);
        let rounded = PersistedPlayerState::from_document(Some(&document));
        assert_eq!(rounded.audio_effects.playback_rate, 1.24);
    }
}
