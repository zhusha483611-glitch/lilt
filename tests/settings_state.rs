use lilt::settings::feature_store::{AmllLyricSettings, UI_PERSISTENCE_VERSION, UiSettingsState};
use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/ui-settings-v9.json")).unwrap()
}

#[test]
fn defaults_match_the_ui_store_persisted_shape() {
    let settings = UiSettingsState::default();

    assert_eq!(settings.theme, "dark");
    assert_eq!(settings.font_family, "");
    assert_eq!(settings.custom_font_data_url, "");
    assert_eq!(settings.global_font_size, 16.0);
    assert!(!settings.sidebar_collapsed);
    assert!(!settings.main_window_always_on_top);
    assert_eq!(settings.current_view, "home");
    assert_eq!(settings.home_platform, "netease");
    assert_eq!(settings.home_scroll_top, 0.0);
    assert_eq!(settings.close_behavior, "ask");
    assert_eq!(settings.create_playlist_mode, "default");
    assert_eq!(settings.lyrics_panel_tab, "lyrics");
    assert!(!settings.lyrics_left_panel_collapsed);
    assert_eq!(settings.lyrics_player_mode, "default");
    assert_eq!(settings.player_backdrop_mode, "dynamic");
    assert_eq!(settings.amll_lyric_settings, AmllLyricSettings::default());
    assert_eq!(settings.background_settings["mode"], "album");
    assert_eq!(settings.background_settings["gradientAngle"], 135);
    assert_eq!(settings.background_settings["blurIntensity"], 118);
}

#[test]
fn full_legacy_ui_envelope_round_trips_without_losing_known_or_unknown_values() {
    let state = UiSettingsState::from_persisted(&fixture());

    assert_eq!(state.theme, "light");
    assert_eq!(state.global_font_size, 21.0);
    assert_eq!(state.current_view, "lyrics");
    assert_eq!(state.home_platform, "qq");
    assert_eq!(state.home_scroll_top, 143.5);
    assert_eq!(state.create_playlist_mode, "local");
    assert_eq!(state.lyrics_panel_tab, "comments");
    assert!(state.lyrics_left_panel_collapsed);
    assert!(state.main_window_always_on_top);
    assert_eq!(state.amll_lyric_settings.font_size, 48.0);
    assert!(!state.amll_lyric_settings.enable_blur);
    assert_eq!(
        state.background_settings["futureBackgroundOption"]["enabled"],
        true
    );

    let persisted = state.to_persisted();
    assert_eq!(persisted["version"], UI_PERSISTENCE_VERSION);
    assert_eq!(UiSettingsState::from_persisted(&persisted), state);
    assert_eq!(UiSettingsState::from_persisted(&persisted["state"]), state);
}

#[test]
fn persisted_keys_keep_camel_case_and_main_window_always_on_top_name() {
    let persisted = UiSettingsState::default().to_persisted();
    let state = persisted["state"].as_object().unwrap();

    for key in [
        "theme",
        "fontFamily",
        "customFontDataUrl",
        "globalFontSize",
        "sidebarCollapsed",
        "mainWindowAlwaysOnTop",
        "currentView",
        "homePlatform",
        "homeScrollTop",
        "closeBehavior",
        "createPlaylistMode",
        "lyricsPanelTab",
        "lyricsLeftPanelCollapsed",
        "lyricsPlayerMode",
        "playerBackdropMode",
        "amllLyricSettings",
        "backgroundSettings",
    ] {
        assert!(state.contains_key(key), "missing persisted key {key}");
    }
    assert!(!state.contains_key("windowAlwaysOnTop"));
    assert_eq!(state["fontFamily"], "");
    assert_eq!(state["customFontDataUrl"], "");
}

#[test]
fn global_font_size_rounds_and_clamps_to_the_legacy_bounds() {
    for (input, expected) in [
        (json!(-1), 12.0),
        (json!(12), 12.0),
        (json!(15.6), 16.0),
        (json!(30), 30.0),
        (json!(99), 30.0),
        (json!("29.6"), 30.0),
    ] {
        let settings = UiSettingsState::from_persisted(&json!({"globalFontSize": input}));
        assert_eq!(settings.global_font_size, expected, "input {input}");
    }
    assert_eq!(
        UiSettingsState::from_persisted(&json!({})).global_font_size,
        16.0
    );
}

#[test]
fn amll_values_are_independently_clamped_and_invalid_modes_use_defaults() {
    let state = UiSettingsState::from_persisted(&json!({
        "lyricsPlayerMode": "invalid",
        "playerBackdropMode": "invalid",
        "amllLyricSettings": {
            "fontSize": 100,
            "lineHeight": 0,
            "lineGap": 9,
            "alignPosition": -1,
            "enableBlur": "yes",
            "enableScale": false
        }
    }));

    assert_eq!(state.lyrics_player_mode, "default");
    assert_eq!(state.player_backdrop_mode, "dynamic");
    assert_eq!(state.amll_lyric_settings.font_size, 72.0);
    assert_eq!(state.amll_lyric_settings.line_height, 1.0);
    assert_eq!(state.amll_lyric_settings.line_gap, 1.2);
    assert_eq!(state.amll_lyric_settings.align_position, 0.25);
    assert!(state.amll_lyric_settings.enable_blur);
    assert!(!state.amll_lyric_settings.enable_scale);
}

#[test]
fn unknown_fields_are_ignored_and_malformed_documents_fall_back_to_defaults() {
    let state = UiSettingsState::from_persisted(&json!({
        "theme": "dark",
        "futureSetting": {"enabled": true},
        "backgroundSettings": {"mode": "solid", "future": 42}
    }));
    assert_eq!(state.theme, "dark");
    assert_eq!(state.background_settings["future"], 42);

    for value in [
        json!(null),
        json!([]),
        json!("broken"),
        json!({"state": []}),
    ] {
        assert_eq!(
            UiSettingsState::from_persisted(&value),
            UiSettingsState::default()
        );
    }

    let malformed = UiSettingsState::from_persisted(&json!({
        "theme": 1,
        "globalFontSize": {"value": 18},
        "amllLyricSettings": "broken",
        "backgroundSettings": true,
        "mainWindowAlwaysOnTop": "yes"
    }));
    assert_eq!(malformed.theme, "dark");
    assert_eq!(malformed.global_font_size, 16.0);
    assert_eq!(malformed.amll_lyric_settings, AmllLyricSettings::default());
    assert_eq!(
        malformed.background_settings,
        UiSettingsState::default().background_settings
    );
    assert!(!malformed.main_window_always_on_top);
}

#[test]
fn old_zustand_versions_apply_the_same_ui_migrations_before_sanitizing() {
    let state = UiSettingsState::from_persisted(&json!({
        "version": 2,
        "state": {
            "theme": "light",
            "backgroundSettings": {"mode": "image"},
            "lyricsPlayerMode": "mineradio",
            "playerBackdropMode": "static",
            "amllLyricSettings": {"fontSize": 72},
            "globalFontSize": 29
        }
    }));

    assert_eq!(state.theme, "light");
    assert_eq!(state.background_settings["mode"], "album");
    assert_eq!(state.lyrics_player_mode, "default");
    assert_eq!(state.player_backdrop_mode, "dynamic");
    assert_eq!(state.amll_lyric_settings, AmllLyricSettings::default());
    assert_eq!(state.global_font_size, 16.0);
}
