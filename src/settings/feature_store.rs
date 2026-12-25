//! Feature store state (`feature` document) and UI settings defaults.
//!
//! Mirrors `src/stores/featureStore.ts` and the persisted shape of `ui`,
//! `download` and `toggle-source` documents that the legacy app stores under
//! `~/.sollin/store/<name>.json` or localStorage.  The reducer methods return
//! the same normalized `dislikeRules` string and search history as the
//! original store; persistence is done by the host through [`to_persisted`]
//! and [`from_persisted`].

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::domain::dislike_rules::parse_dislike_rules;
use crate::domain::search_history::SearchHistory;

pub const FEATURE_PERSISTENCE_KEY: &str = "feature";
pub const FEATURE_PERSISTENCE_VERSION: u64 = 1;
pub const UI_PERSISTENCE_KEY: &str = "ui";
/// The current Zustand `ui` document version.  The React store has applied
/// migrations through v9; Rust writes that same envelope so either runtime
/// can hydrate the document without treating it as an older store.
pub const UI_PERSISTENCE_VERSION: u64 = 9;
pub const DOWNLOAD_PERSISTENCE_KEY: &str = "download";

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FeatureState {
    #[serde(default)]
    pub dislike_rules: String,
    #[serde(default)]
    pub search_history: Vec<String>,
}

impl FeatureState {
    pub fn set_dislike_rules(&mut self, rules: &str) {
        self.dislike_rules = parse_dislike_rules(rules).rules;
    }

    /// Append one or more rules, normalize, and return the total rule count.
    pub fn add_dislike_rules(&mut self, rules: &[String]) -> usize {
        let combined = std::iter::once(self.dislike_rules.as_str())
            .chain(rules.iter().map(String::as_str))
            .filter(|value| !value.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        let parsed = parse_dislike_rules(&combined);
        self.dislike_rules = parsed.rules.clone();
        parsed.count()
    }

    pub fn clear_dislike_rules(&mut self) {
        self.dislike_rules.clear();
    }

    pub fn add_search_history(&mut self, query: &str) {
        let mut history = SearchHistory::from_queries(self.search_history.iter().cloned());
        history.add(query.to_owned());
        self.search_history = history.queries().to_vec();
    }

    pub fn remove_search_history(&mut self, query: &str) {
        let mut history = SearchHistory::from_queries(self.search_history.iter().cloned());
        history.remove(query.to_owned());
        self.search_history = history.queries().to_vec();
    }

    pub fn clear_search_history(&mut self) {
        self.search_history.clear();
    }

    /// Parse the persisted Zustand envelope (or raw state) with the legacy
    /// defaults for missing fields.
    pub fn from_persisted(value: &Value) -> Self {
        let value = value.get("state").unwrap_or(value);
        let Some(object) = value.as_object() else {
            return Self::default();
        };
        let dislike_rules = object
            .get("dislikeRules")
            .and_then(Value::as_str)
            .map(|rules| parse_dislike_rules(rules).rules)
            .unwrap_or_default();
        let search_history = object
            .get("searchHistory")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        Self {
            dislike_rules,
            search_history,
        }
    }

    pub fn to_persisted(&self) -> Value {
        serde_json::json!({
            "state": self,
            "version": FEATURE_PERSISTENCE_VERSION,
        })
    }
}

/// Apple-Music-like lyrics settings persisted by `uiStore`.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AmllLyricSettings {
    pub font_size: f64,
    pub line_height: f64,
    pub line_gap: f64,
    pub align_position: f64,
    pub enable_blur: bool,
    pub enable_scale: bool,
}

impl Default for AmllLyricSettings {
    fn default() -> Self {
        Self {
            font_size: 40.0,
            line_height: 1.2,
            line_gap: 0.5,
            align_position: 0.45,
            enable_blur: true,
            enable_scale: true,
        }
    }
}

/// Persisted UI settings used by the shell and settings pages, matching the
/// `uiStore` `partialize` result. Transient layout and modal state is omitted.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiSettingsState {
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default)]
    pub font_family: String,
    #[serde(default)]
    pub custom_font_data_url: String,
    #[serde(default = "default_font_size")]
    pub global_font_size: f64,
    #[serde(default)]
    pub sidebar_collapsed: bool,
    #[serde(default)]
    pub main_window_always_on_top: bool,
    #[serde(default = "default_current_view")]
    pub current_view: String,
    #[serde(default = "default_home_platform")]
    pub home_platform: String,
    #[serde(default)]
    pub home_scroll_top: f64,
    #[serde(default = "default_close_behavior")]
    pub close_behavior: String,
    #[serde(default = "default_create_playlist_mode")]
    pub create_playlist_mode: String,
    #[serde(default = "default_lyrics_panel_tab")]
    pub lyrics_panel_tab: String,
    #[serde(default)]
    pub lyrics_left_panel_collapsed: bool,
    #[serde(default = "default_lyrics_player_mode")]
    pub lyrics_player_mode: String,
    #[serde(default = "default_player_backdrop_mode")]
    pub player_backdrop_mode: String,
    #[serde(default)]
    pub amll_lyric_settings: AmllLyricSettings,
    #[serde(default = "default_background_settings")]
    pub background_settings: serde_json::Map<String, Value>,
}

fn default_theme() -> String {
    "dark".to_owned()
}

fn default_font_size() -> f64 {
    16.0
}

fn default_current_view() -> String {
    "home".to_owned()
}

fn default_home_platform() -> String {
    "netease".to_owned()
}

fn default_close_behavior() -> String {
    "ask".to_owned()
}

fn default_create_playlist_mode() -> String {
    "default".to_owned()
}

fn default_lyrics_panel_tab() -> String {
    "lyrics".to_owned()
}

fn default_lyrics_player_mode() -> String {
    "default".to_owned()
}

fn default_player_backdrop_mode() -> String {
    "dynamic".to_owned()
}

fn default_background_settings() -> serde_json::Map<String, Value> {
    let mut settings = serde_json::Map::new();
    settings.insert("mode".to_owned(), Value::String("album".to_owned()));
    settings.insert("solidColor".to_owned(), Value::String("#1a1a2e".to_owned()));
    settings.insert(
        "gradientColor1".to_owned(),
        Value::String("#1a1a2e".to_owned()),
    );
    settings.insert(
        "gradientColor2".to_owned(),
        Value::String("#16213e".to_owned()),
    );
    settings.insert("gradientAngle".to_owned(), Value::from(135));
    settings.insert("customImagePath".to_owned(), Value::String(String::new()));
    settings.insert(
        "overlayColor".to_owned(),
        Value::String("#000000".to_owned()),
    );
    settings.insert("overlayOpacity".to_owned(), Value::from(0));
    settings.insert("blurIntensity".to_owned(), Value::from(118));
    settings.insert("applyToHome".to_owned(), Value::Bool(true));
    settings
}

impl Default for UiSettingsState {
    fn default() -> Self {
        Self {
            theme: default_theme(),
            font_family: String::new(),
            custom_font_data_url: String::new(),
            global_font_size: default_font_size(),
            sidebar_collapsed: false,
            main_window_always_on_top: false,
            current_view: default_current_view(),
            home_platform: default_home_platform(),
            home_scroll_top: 0.0,
            close_behavior: default_close_behavior(),
            create_playlist_mode: default_create_playlist_mode(),
            lyrics_panel_tab: default_lyrics_panel_tab(),
            lyrics_left_panel_collapsed: false,
            lyrics_player_mode: default_lyrics_player_mode(),
            player_backdrop_mode: default_player_backdrop_mode(),
            amll_lyric_settings: AmllLyricSettings::default(),
            background_settings: default_background_settings(),
        }
    }
}

fn persisted_number(value: Option<&Value>, fallback: f64) -> f64 {
    let number = match value {
        Some(Value::Number(value)) => value.as_f64(),
        Some(Value::String(value)) if value.trim().is_empty() => Some(0.0),
        Some(Value::String(value)) => value.parse::<f64>().ok(),
        Some(Value::Bool(value)) => Some(if *value { 1.0 } else { 0.0 }),
        Some(Value::Null) => Some(0.0),
        _ => None,
    };
    number.filter(|value| value.is_finite()).unwrap_or(fallback)
}

fn clamp_persisted_number(value: Option<&Value>, fallback: f64, min: f64, max: f64) -> f64 {
    persisted_number(value, fallback).clamp(min, max)
}

fn persisted_text(object: &serde_json::Map<String, Value>, key: &str, fallback: &str) -> String {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| fallback.to_owned())
}

fn persisted_bool(object: &serde_json::Map<String, Value>, key: &str, fallback: bool) -> bool {
    object.get(key).and_then(Value::as_bool).unwrap_or(fallback)
}

fn parse_amll_settings(value: Option<&Value>) -> AmllLyricSettings {
    let Some(object) = value.and_then(Value::as_object) else {
        return AmllLyricSettings::default();
    };
    let defaults = AmllLyricSettings::default();
    AmllLyricSettings {
        font_size: clamp_persisted_number(object.get("fontSize"), defaults.font_size, 24.0, 72.0),
        line_height: clamp_persisted_number(
            object.get("lineHeight"),
            defaults.line_height,
            1.0,
            1.8,
        ),
        line_gap: clamp_persisted_number(object.get("lineGap"), defaults.line_gap, 0.2, 1.2),
        align_position: clamp_persisted_number(
            object.get("alignPosition"),
            defaults.align_position,
            0.25,
            0.65,
        ),
        enable_blur: persisted_bool(object, "enableBlur", defaults.enable_blur),
        enable_scale: persisted_bool(object, "enableScale", defaults.enable_scale),
    }
}

impl UiSettingsState {
    /// Read a Zustand envelope or its raw `state` object.  Primitive and
    /// malformed fields fall back independently, while an object-valued
    /// background document is retained verbatim so future background options
    /// survive a Rust round trip.
    pub fn from_persisted(value: &Value) -> Self {
        let envelope = value.get("state").is_some();
        let persisted_version = if envelope {
            value
                .get("version")
                .and_then(Value::as_u64)
                .unwrap_or_default()
        } else {
            UI_PERSISTENCE_VERSION
        };
        let Some(state) = value.get("state").unwrap_or(value).as_object() else {
            return Self::default();
        };
        let mut migrated_state = state.clone();
        if persisted_version < 3 {
            migrated_state.insert(
                "backgroundSettings".to_owned(),
                Value::Object(default_background_settings()),
            );
        }
        if persisted_version < 7 {
            migrated_state.insert(
                "lyricsPlayerMode".to_owned(),
                Value::String(default_lyrics_player_mode()),
            );
        }
        if persisted_version < 6 {
            migrated_state.insert(
                "playerBackdropMode".to_owned(),
                Value::String(default_player_backdrop_mode()),
            );
        }
        if persisted_version < 8 {
            migrated_state.insert(
                "amllLyricSettings".to_owned(),
                serde_json::json!({
                    "fontSize": 40,
                    "lineHeight": 1.2,
                    "lineGap": 0.5,
                    "alignPosition": 0.45,
                    "enableBlur": true,
                    "enableScale": true
                }),
            );
        }
        if persisted_version < 9 {
            migrated_state.insert("globalFontSize".to_owned(), Value::from(16));
        }
        let object = &migrated_state;
        let defaults = Self::default();
        let theme = persisted_text(object, "theme", &defaults.theme);
        let theme = if matches!(theme.as_str(), "light" | "dark" | "system") {
            theme
        } else {
            defaults.theme
        };
        let close_behavior = persisted_text(object, "closeBehavior", &defaults.close_behavior);
        let close_behavior = if matches!(close_behavior.as_str(), "ask" | "background" | "quit") {
            close_behavior
        } else {
            defaults.close_behavior
        };
        let lyrics_player_mode =
            persisted_text(object, "lyricsPlayerMode", &defaults.lyrics_player_mode);
        let lyrics_player_mode = if matches!(
            lyrics_player_mode.as_str(),
            "default" | "amll" | "mineradio"
        ) {
            lyrics_player_mode
        } else {
            defaults.lyrics_player_mode
        };
        let player_backdrop_mode =
            persisted_text(object, "playerBackdropMode", &defaults.player_backdrop_mode);
        let player_backdrop_mode = if matches!(player_backdrop_mode.as_str(), "static" | "amll") {
            player_backdrop_mode
        } else {
            defaults.player_backdrop_mode
        };
        let background_settings = object
            .get("backgroundSettings")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_else(default_background_settings);
        Self {
            theme,
            font_family: persisted_text(object, "fontFamily", &defaults.font_family),
            custom_font_data_url: persisted_text(
                object,
                "customFontDataUrl",
                &defaults.custom_font_data_url,
            ),
            global_font_size: persisted_number(
                object.get("globalFontSize"),
                defaults.global_font_size,
            )
            .round()
            .clamp(12.0, 30.0),
            sidebar_collapsed: persisted_bool(
                object,
                "sidebarCollapsed",
                defaults.sidebar_collapsed,
            ),
            main_window_always_on_top: persisted_bool(
                object,
                "mainWindowAlwaysOnTop",
                defaults.main_window_always_on_top,
            ),
            current_view: persisted_text(object, "currentView", &defaults.current_view),
            home_platform: persisted_text(object, "homePlatform", &defaults.home_platform),
            home_scroll_top: persisted_number(
                object.get("homeScrollTop"),
                defaults.home_scroll_top,
            ),
            close_behavior,
            create_playlist_mode: persisted_text(
                object,
                "createPlaylistMode",
                &defaults.create_playlist_mode,
            ),
            lyrics_panel_tab: persisted_text(object, "lyricsPanelTab", &defaults.lyrics_panel_tab),
            lyrics_left_panel_collapsed: persisted_bool(
                object,
                "lyricsLeftPanelCollapsed",
                defaults.lyrics_left_panel_collapsed,
            ),
            lyrics_player_mode,
            player_backdrop_mode,
            amll_lyric_settings: parse_amll_settings(object.get("amllLyricSettings")),
            background_settings,
        }
    }

    pub fn to_persisted(&self) -> Value {
        serde_json::json!({
            "state": self,
            "version": UI_PERSISTENCE_VERSION,
        })
    }

    pub fn cycle_theme(&mut self) -> &'static str {
        self.theme = match self.theme.as_str() {
            "light" => "dark".to_owned(),
            "dark" => "system".to_owned(),
            _ => "light".to_owned(),
        };
        match self.theme.as_str() {
            "light" => "light",
            "dark" => "dark",
            _ => "system",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dislike_rules_set_add_normalise_and_clear() {
        let mut state = FeatureState::default();
        state.set_dislike_rules("  Song@Artist  \n\n  song@artist ");
        assert_eq!(state.dislike_rules, "song@artist");
        assert_eq!(
            state.add_dislike_rules(&["其他@歌手".to_owned(), "".to_owned()]),
            2
        );
        assert_eq!(state.dislike_rules, "song@artist\n其他@歌手");
        state.clear_dislike_rules();
        assert!(state.dislike_rules.is_empty());
    }

    #[test]
    fn search_history_dedupes_casesensitively_and_caps_at_twenty() {
        let mut state = FeatureState::default();
        state.add_search_history("  Hello   World ");
        assert_eq!(state.search_history, vec!["Hello World"]);
        state.add_search_history("hello world");
        assert_eq!(state.search_history, vec!["hello world", "Hello World"]);
        for index in 0..25 {
            state.add_search_history(&format!("q{index}"));
        }
        assert_eq!(state.search_history.len(), 20);
        assert_eq!(state.search_history[0], "q24");
        state.remove_search_history("  q24 ");
        assert!(!state.search_history.contains(&"q24".to_owned()));
        state.clear_search_history();
        assert!(state.search_history.is_empty());
    }

    #[test]
    fn persisted_feature_round_trip_preserves_fields() {
        let state = FeatureState {
            dislike_rules: "song@singer".to_owned(),
            search_history: vec!["query".to_owned()],
        };
        let persisted = state.to_persisted();
        assert_eq!(persisted["version"], 1);
        assert_eq!(FeatureState::from_persisted(&persisted), state);
        assert_eq!(
            FeatureState::from_persisted(&serde_json::json!({})),
            FeatureState::default()
        );
        assert_eq!(
            FeatureState::from_persisted(&serde_json::json!({"state": {"dislikeRules": " A@B "}}))
                .dislike_rules,
            "a@b"
        );
    }

    #[test]
    fn ui_settings_defaults_and_fallbacks_match_legacy_store() {
        let defaults = UiSettingsState::default();
        assert_eq!(defaults.theme, "dark");
        assert_eq!(defaults.global_font_size, 16.0);
        assert_eq!(defaults.close_behavior, "ask");
        assert_eq!(defaults.lyrics_player_mode, "default");

        let restored = UiSettingsState::from_persisted(&serde_json::json!({
            "version": UI_PERSISTENCE_VERSION,
            "state": {
                "theme": "neon",
                "closeBehavior": "explode",
                "globalFontSize": 99,
                "lyricsPlayerMode": "amll",
                "miniPlayerMode": true
            }
        }));
        assert_eq!(restored.theme, "dark");
        assert_eq!(restored.close_behavior, "ask");
        assert_eq!(restored.global_font_size, 30.0);
        assert_eq!(restored.lyrics_player_mode, "amll");

        let round_trip = UiSettingsState::from_persisted(&restored.to_persisted());
        assert_eq!(round_trip, restored);
    }

    #[test]
    fn theme_cycles_light_dark_system() {
        let mut settings = UiSettingsState::default();
        assert_eq!(settings.cycle_theme(), "system");
        assert_eq!(settings.cycle_theme(), "light");
        assert_eq!(settings.cycle_theme(), "dark");
    }
}
