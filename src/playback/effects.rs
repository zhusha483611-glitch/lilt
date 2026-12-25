//! Audio effect rules and state derived from `src/utils/audioEffects.ts`.
//!
//! The WebView owns the actual Web Audio graph.  This module owns the portable
//! policy: presets, loudness target clamping, ReplayGain conversion and the
//! concrete node parameters that an audio host applies to a playing source.

use std::collections::BTreeMap;

use crate::model::player::AudioEffectsState;
use crate::model::song::{Song, SongReplayGain};

pub const EQ_FREQUENCIES: [i32; 10] = [31, 62, 125, 250, 500, 1_000, 2_000, 4_000, 8_000, 16_000];
pub const LOUDNESS_TARGET_DB_MIN: f64 = -24.0;
pub const LOUDNESS_TARGET_DB_MAX: f64 = -8.0;
pub const LOUDNESS_TARGET_DB_DEFAULT: f64 = -14.0;

/// ReplayGain tags are defined relative to ~-18 LUFS.
const REPLAYGAIN_REFERENCE_DB: f64 = -18.0;
const LOUDNESS_MAX_LINEAR: f64 = 5.623_413_250_780_449; // 10^(15/20)

#[derive(Clone, Debug, PartialEq)]
pub struct EqPreset {
    pub id: &'static str,
    pub name: &'static str,
    pub gains: BTreeMap<i32, f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReverbPreset {
    pub id: &'static str,
    pub name: &'static str,
    pub seconds: f64,
    pub decay: f64,
    pub reverse: bool,
    pub main_gain: f64,
    pub send_gain: f64,
}

fn gains(values: [f64; 10]) -> BTreeMap<i32, f64> {
    EQ_FREQUENCIES.into_iter().zip(values).collect()
}

pub fn eq_presets() -> Vec<EqPreset> {
    vec![
        EqPreset {
            id: "default",
            name: "默认",
            gains: gains([0.0; 10]),
        },
        EqPreset {
            id: "pop",
            name: "流行",
            gains: gains([6.0, 5.0, -3.0, -2.0, 5.0, 4.0, -4.0, -3.0, 6.0, 4.0]),
        },
        EqPreset {
            id: "dance",
            name: "舞曲",
            gains: gains([4.0, 3.0, -4.0, -6.0, 0.0, 0.0, 3.0, 4.0, 4.0, 5.0]),
        },
        EqPreset {
            id: "rock",
            name: "摇滚",
            gains: gains([7.0, 6.0, 2.0, 1.0, -3.0, -4.0, 2.0, 1.0, 4.0, 5.0]),
        },
        EqPreset {
            id: "classical",
            name: "古典",
            gains: gains([6.0, 7.0, 1.0, 2.0, -1.0, 1.0, -4.0, -6.0, -7.0, -8.0]),
        },
        EqPreset {
            id: "vocal",
            name: "人声",
            gains: gains([-5.0, -6.0, -4.0, -3.0, 3.0, 4.0, 5.0, 4.0, -3.0, -3.0]),
        },
        EqPreset {
            id: "electronic",
            name: "电子",
            gains: gains([6.0, 5.0, 0.0, -5.0, -4.0, 0.0, 6.0, 8.0, 8.0, 7.0]),
        },
    ]
}

pub fn reverb_presets() -> Vec<ReverbPreset> {
    vec![
        ReverbPreset {
            id: "room",
            name: "小房间",
            seconds: 1.6,
            decay: 1.8,
            reverse: false,
            main_gain: 0.82,
            send_gain: 0.42,
        },
        ReverbPreset {
            id: "hall",
            name: "大厅",
            seconds: 2.8,
            decay: 2.4,
            reverse: false,
            main_gain: 0.7,
            send_gain: 0.56,
        },
        ReverbPreset {
            id: "church",
            name: "教堂",
            seconds: 4.6,
            decay: 3.1,
            reverse: false,
            main_gain: 0.62,
            send_gain: 0.68,
        },
        ReverbPreset {
            id: "plate",
            name: "金属板",
            seconds: 2.2,
            decay: 2.1,
            reverse: true,
            main_gain: 0.76,
            send_gain: 0.48,
        },
    ]
}

pub fn eq_gains_for_preset(preset_id: &str) -> Option<BTreeMap<i32, f64>> {
    eq_presets()
        .into_iter()
        .find(|preset| preset.id == preset_id)
        .map(|preset| preset.gains)
}

pub fn reverb_preset(id: &str) -> Option<ReverbPreset> {
    reverb_presets().into_iter().find(|preset| preset.id == id)
}

impl Default for AudioEffectsState {
    fn default() -> Self {
        Self {
            audio_visualization_enabled: false,
            eq_enabled: false,
            eq_preset_id: "default".to_owned(),
            eq_gains: eq_gains_for_preset("default").expect("default EQ preset exists"),
            reverb_enabled: false,
            reverb_preset_id: "room".to_owned(),
            reverb_main_gain: 82.0,
            reverb_send_gain: 42.0,
            spatial_audio_enabled: false,
            spatial_audio_radius: 50.0,
            spatial_audio_speed: 50.0,
            playback_rate: 1.0,
            loudness_eq_enabled: false,
            loudness_target_db: LOUDNESS_TARGET_DB_DEFAULT,
        }
    }
}

pub fn normalize_loudness_target_db(value: f64) -> f64 {
    if !value.is_finite() {
        return LOUDNESS_TARGET_DB_DEFAULT;
    }
    value
        .round()
        .clamp(LOUDNESS_TARGET_DB_MIN, LOUDNESS_TARGET_DB_MAX)
}

fn db_to_linear(db: f64) -> f64 {
    10_f64.powf(db / 20.0)
}

/// Resolve ReplayGain tags into a linear gain, or `None` when no usable tag is
/// present.  Mirrors `computeReplayGainLinear` in `audioEffects.ts`.
pub fn compute_replay_gain_linear(
    replay_gain: Option<&SongReplayGain>,
    target_db: f64,
) -> Option<f64> {
    let rg = replay_gain?;
    let has_track = rg.track_gain_db.is_some_and(|value| value.is_finite());
    let has_album = rg.album_gain_db.is_some_and(|value| value.is_finite());
    if !has_track && !has_album {
        return None;
    }
    let tag_gain_db = if has_track {
        rg.track_gain_db.unwrap_or_default()
    } else {
        rg.album_gain_db.unwrap_or_default()
    };
    let target_offset_db = normalize_loudness_target_db(target_db) - REPLAYGAIN_REFERENCE_DB;
    let mut linear = db_to_linear(tag_gain_db + target_offset_db);

    let positive = |value: Option<f64>| value.filter(|value| value.is_finite() && *value > 0.0);
    let peak = if has_track {
        positive(rg.track_peak).or_else(|| positive(rg.album_peak))
    } else {
        positive(rg.album_peak).or_else(|| positive(rg.track_peak))
    };
    if let Some(peak) = peak {
        linear = linear.min(0.95 / peak);
    }
    Some(linear.clamp(0.05, LOUDNESS_MAX_LINEAR))
}

pub fn replay_gain_linear_for_song(song: &Song, target_db: f64) -> Option<f64> {
    compute_replay_gain_linear(song.replay_gain.as_ref(), target_db)
}

#[derive(Clone, Debug, PartialEq)]
pub struct EffectsChainParameters {
    pub eq_enabled: bool,
    pub eq_gains: BTreeMap<i32, f64>,
    pub reverb_enabled: bool,
    pub reverb_seconds: f64,
    pub reverb_decay: f64,
    pub reverb_reverse: bool,
    pub reverb_main_gain: f64,
    pub reverb_send_gain: f64,
    pub spatial_enabled: bool,
    pub spatial_radius: f64,
    pub spatial_speed: f64,
    pub playback_rate: f64,
    pub loudness_enabled: bool,
    pub loudness_target_db: f64,
}

/// Whether the Web Audio effect graph needs to be created at all.
pub fn should_init_audio_engine(settings: &AudioEffectsState) -> bool {
    settings.audio_visualization_enabled
        || settings.eq_enabled
        || settings.reverb_enabled
        || settings.spatial_audio_enabled
        || settings.loudness_eq_enabled
}

/// Resolve the state into concrete parameters the host applies to its nodes.
/// Unknown presets fall back to the stored values without failing playback.
pub fn resolve_chain_parameters(settings: &AudioEffectsState) -> EffectsChainParameters {
    let eq_gains = if settings.eq_gains.is_empty() {
        eq_gains_for_preset(&settings.eq_preset_id)
            .unwrap_or_else(|| eq_gains_for_preset("default").expect("default EQ preset exists"))
    } else {
        settings.eq_gains.clone()
    };
    let preset = reverb_preset(&settings.reverb_preset_id)
        .unwrap_or_else(|| reverb_preset("room").expect("room reverb preset exists"));
    let main_gain = normalize_percent_gain(settings.reverb_main_gain, 82.0);
    let send_gain = normalize_percent_gain(settings.reverb_send_gain, 42.0);
    EffectsChainParameters {
        eq_enabled: settings.eq_enabled,
        eq_gains,
        reverb_enabled: settings.reverb_enabled,
        reverb_seconds: preset.seconds,
        reverb_decay: preset.decay,
        reverb_reverse: preset.reverse,
        reverb_main_gain: main_gain,
        reverb_send_gain: send_gain,
        spatial_enabled: settings.spatial_audio_enabled,
        spatial_radius: clamp_percent(settings.spatial_audio_radius),
        spatial_speed: clamp_percent(settings.spatial_audio_speed),
        playback_rate: clamp_playback_rate(settings.playback_rate),
        loudness_enabled: settings.loudness_eq_enabled,
        loudness_target_db: normalize_loudness_target_db(settings.loudness_target_db),
    }
}

fn normalize_percent_gain(value: f64, fallback: f64) -> f64 {
    if !value.is_finite() {
        return fallback / 100.0;
    }
    (value / 100.0).clamp(0.0, 1.4)
}

fn clamp_percent(value: f64) -> f64 {
    let value = if value.is_finite() { value } else { 50.0 };
    value.clamp(0.0, 100.0)
}

fn clamp_playback_rate(value: f64) -> f64 {
    let value = if value.is_finite() { value } else { 1.0 };
    ((value * 100.0).round() / 100.0).clamp(0.5, 1.5)
}

/// Maximum loudness gain the real-time meter may apply (matches the old
/// `setLoudnessGainLinear` clamp).
pub fn clamp_loudness_gain(linear: f64) -> f64 {
    let linear = if linear.is_finite() { linear } else { 1.0 };
    linear.clamp(0.05, LOUDNESS_MAX_LINEAR)
}

/// Stateful effect controller implementing the playback runtime's
/// [`crate::playback::runtime::PlaybackEffectAttachment`] contract.  It tracks
/// the active request/source and whether each attachment succeeded, so stale
/// requests cannot update a newer session's effects.
#[derive(Clone, Debug, Default)]
pub struct EffectsController {
    active: Option<ActiveEffects>,
}

#[derive(Clone, Debug)]
struct ActiveEffects {
    request_id: u64,
    source: String,
    parameters: EffectsChainParameters,
}

impl EffectsController {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn active_request_id(&self) -> Option<u64> {
        self.active.as_ref().map(|active| active.request_id)
    }

    pub fn active_source(&self) -> Option<&str> {
        self.active.as_ref().map(|active| active.source.as_str())
    }

    pub fn parameters(&self) -> Option<&EffectsChainParameters> {
        self.active.as_ref().map(|active| &active.parameters)
    }
}

impl crate::playback::runtime::PlaybackEffectAttachment for EffectsController {
    fn attach(
        &mut self,
        request_id: u64,
        source: &str,
        effects: &AudioEffectsState,
    ) -> Result<(), String> {
        if self
            .active
            .as_ref()
            .is_some_and(|active| active.request_id != request_id)
        {
            return Err("effects controller already attached to another request".to_owned());
        }
        self.active = Some(ActiveEffects {
            request_id,
            source: source.to_owned(),
            parameters: resolve_chain_parameters(effects),
        });
        Ok(())
    }

    fn update(&mut self, request_id: u64, effects: &AudioEffectsState) -> Result<(), String> {
        let Some(active) = self.active.as_mut() else {
            return Err("effects controller is not attached".to_owned());
        };
        if active.request_id != request_id {
            return Err("effects update for a stale request".to_owned());
        }
        active.parameters = resolve_chain_parameters(effects);
        Ok(())
    }

    fn detach(&mut self, request_id: u64) {
        if self
            .active
            .as_ref()
            .is_some_and(|active| active.request_id == request_id)
        {
            self.active = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_settings_match_the_legacy_audio_effects_defaults() {
        let state = AudioEffectsState::default();
        assert!(!state.eq_enabled);
        assert_eq!(state.eq_preset_id, "default");
        assert_eq!(state.reverb_preset_id, "room");
        assert_eq!(state.reverb_main_gain, 82.0);
        assert_eq!(state.reverb_send_gain, 42.0);
        assert_eq!(state.playback_rate, 1.0);
        assert_eq!(state.loudness_target_db, -14.0);
        assert_eq!(state.eq_gains.len(), 10);
        assert!(state.eq_gains.values().all(|gain| *gain == 0.0));
        assert!(!should_init_audio_engine(&state));
    }

    #[test]
    fn presets_match_all_ten_legacy_bands() {
        let presets = eq_presets();
        assert_eq!(presets.len(), 7);
        let pop = eq_gains_for_preset("pop").unwrap();
        assert_eq!(
            EQ_FREQUENCIES.map(|frequency| pop[&frequency]),
            [6.0, 5.0, -3.0, -2.0, 5.0, 4.0, -4.0, -3.0, 6.0, 4.0]
        );
        assert!(eq_gains_for_preset("missing").is_none());
        assert!(reverb_preset("plate").unwrap().reverse);
    }

    #[test]
    fn loudness_target_is_rounded_and_clamped() {
        assert_eq!(normalize_loudness_target_db(f64::NAN), -14.0);
        assert_eq!(normalize_loudness_target_db(-100.0), -24.0);
        assert_eq!(normalize_loudness_target_db(0.0), -8.0);
        assert_eq!(normalize_loudness_target_db(-13.6), -14.0);
    }

    #[test]
    fn replay_gain_uses_track_gain_first_and_respects_peak_headroom() {
        let tags = SongReplayGain {
            track_gain_db: Some(-6.0),
            track_peak: Some(1.0),
            album_gain_db: Some(-3.0),
            album_peak: Some(1.0),
        };
        let linear = compute_replay_gain_linear(Some(&tags), -14.0).unwrap();
        let expected = db_to_linear(-6.0 + (-14.0 - -18.0));
        assert!((linear - expected).abs() < 1e-9);
        assert!(compute_replay_gain_linear(None, -14.0).is_none());

        let album_only = SongReplayGain {
            track_gain_db: None,
            track_peak: None,
            album_gain_db: Some(-2.0),
            album_peak: Some(2.0),
        };
        let linear = compute_replay_gain_linear(Some(&album_only), -14.0).unwrap();
        assert!((linear - 0.475).abs() < 1e-9);

        let hot_track = SongReplayGain {
            track_gain_db: Some(-6.0),
            track_peak: Some(100.0),
            album_gain_db: None,
            album_peak: None,
        };
        assert_eq!(
            compute_replay_gain_linear(Some(&hot_track), -14.0),
            Some(0.05)
        );
    }

    #[test]
    fn replay_gain_matches_legacy_minimum_and_maximum_clamps() {
        let quiet_track = SongReplayGain {
            track_gain_db: Some(-80.0),
            track_peak: None,
            album_gain_db: None,
            album_peak: None,
        };
        let loud_track = SongReplayGain {
            track_gain_db: Some(80.0),
            track_peak: None,
            album_gain_db: None,
            album_peak: None,
        };

        assert_eq!(
            compute_replay_gain_linear(Some(&quiet_track), -14.0),
            Some(0.05)
        );
        assert_eq!(
            compute_replay_gain_linear(Some(&loud_track), -14.0),
            Some(LOUDNESS_MAX_LINEAR)
        );
    }

    #[test]
    fn effects_controller_tracks_request_lifecycle() {
        use crate::playback::runtime::PlaybackEffectAttachment;

        let mut controller = EffectsController::new();
        let mut settings = AudioEffectsState {
            eq_enabled: true,
            ..AudioEffectsState::default()
        };
        assert!(
            controller
                .attach(7, "https://example.test/a.mp3", &settings)
                .is_ok()
        );
        assert_eq!(controller.active_request_id(), Some(7));
        assert_eq!(
            controller.active_source(),
            Some("https://example.test/a.mp3")
        );
        assert!(
            controller
                .parameters()
                .is_some_and(|parameters| parameters.eq_enabled)
        );

        settings.eq_enabled = false;
        assert!(controller.update(7, &settings).is_ok());
        assert!(!controller.parameters().unwrap().eq_enabled);
        assert!(controller.update(8, &settings).is_err());
        assert!(controller.attach(8, "other", &settings).is_err());

        controller.detach(8);
        assert_eq!(controller.active_request_id(), Some(7));
        controller.detach(7);
        assert!(controller.active_request_id().is_none());
        assert!(controller.update(7, &settings).is_err());
    }

    #[test]
    fn chain_parameters_resolve_presets_and_clamp_inputs() {
        let settings = AudioEffectsState {
            eq_enabled: true,
            reverb_enabled: true,
            reverb_preset_id: "hall".to_owned(),
            reverb_main_gain: 200.0,
            reverb_send_gain: -5.0,
            playback_rate: 99.0,
            loudness_target_db: -30.0,
            ..AudioEffectsState::default()
        };

        let params = resolve_chain_parameters(&settings);
        assert!(params.eq_enabled);
        assert!(params.reverb_enabled);
        assert_eq!(params.reverb_seconds, 2.8);
        assert_eq!(params.reverb_main_gain, 1.4);
        assert_eq!(params.reverb_send_gain, 0.0);
        assert_eq!(params.playback_rate, 1.5);
        assert_eq!(params.loudness_target_db, -24.0);
        assert!(should_init_audio_engine(&settings));
    }

    #[test]
    fn chain_parameters_match_legacy_reverb_and_playback_rate_ranges() {
        let settings = AudioEffectsState {
            reverb_enabled: true,
            reverb_main_gain: 140.0,
            reverb_send_gain: 125.0,
            playback_rate: 1.236,
            ..AudioEffectsState::default()
        };

        let params = resolve_chain_parameters(&settings);
        assert_eq!(params.reverb_main_gain, 1.4);
        assert_eq!(params.reverb_send_gain, 1.25);
        assert_eq!(params.playback_rate, 1.24);

        let settings = AudioEffectsState {
            playback_rate: 0.1,
            ..AudioEffectsState::default()
        };
        assert_eq!(resolve_chain_parameters(&settings).playback_rate, 0.5);
    }

    #[test]
    fn invalid_reverb_gains_use_legacy_defaults() {
        let settings = AudioEffectsState {
            reverb_main_gain: f64::NAN,
            reverb_send_gain: f64::INFINITY,
            ..AudioEffectsState::default()
        };

        let params = resolve_chain_parameters(&settings);
        assert_eq!(params.reverb_main_gain, 0.82);
        assert_eq!(params.reverb_send_gain, 0.42);
    }
}
