use lilt::model::song::Platform;
use lilt::settings::source_switch::{SourceSwitchSettings, SourceSwitchStageId};
use serde_json::json;

#[test]
fn defaults_keep_existing_stage_and_platform_order() {
    let settings = SourceSwitchSettings::default();

    assert!(settings.enabled);
    assert!(settings.remember_toggle_choices);
    assert_eq!(
        settings
            .stages
            .iter()
            .map(|stage| stage.id)
            .collect::<Vec<_>>(),
        vec![
            SourceSwitchStageId::Origin,
            SourceSwitchStageId::FindMusic,
            SourceSwitchStageId::Scripts,
        ]
    );
    assert_eq!(
        settings.platform_order,
        vec![
            Platform::Kuwo,
            Platform::Kugou,
            Platform::Migu,
            Platform::Netease,
            Platform::Qq
        ]
    );
    assert_eq!(settings.enabled_platform_order(), settings.platform_order);
}

#[test]
fn source_switch_settings_keep_the_independent_zustand_persistence_contract() {
    let settings = SourceSwitchSettings::default();
    let persisted = settings.to_persisted();

    assert_eq!(SourceSwitchSettings::PERSISTENCE_KEY, "source-switch");
    assert_eq!(persisted["version"], 1);
    assert_eq!(SourceSwitchSettings::from_persisted(&persisted), settings);
    assert_eq!(
        SourceSwitchSettings::from_persisted(&persisted["state"]),
        settings
    );
}

#[test]
fn persisted_stages_and_platforms_deduplicate_and_append_missing_defaults() {
    let settings = SourceSwitchSettings::from_persisted(&json!({
        "enabled": false,
        "stages": [
            { "id": "scripts", "enabled": false },
            { "id": "unknown", "enabled": false },
            { "id": "scripts", "enabled": true },
            { "id": "origin", "enabled": "false" }
        ],
        "platformOrder": ["qq", "invalid", "qq", "netease"],
        "platformEnabled": { "qq": false, "futurePlatform": true }
    }));

    assert!(!settings.enabled);
    assert_eq!(settings.stages.len(), 3);
    assert_eq!(settings.stages[0].id, SourceSwitchStageId::Scripts);
    assert!(!settings.stages[0].enabled);
    assert_eq!(settings.stages[1].id, SourceSwitchStageId::Origin);
    assert!(settings.stages[1].enabled);
    assert_eq!(
        settings.platform_order,
        vec![
            Platform::Qq,
            Platform::Netease,
            Platform::Kuwo,
            Platform::Kugou,
            Platform::Migu
        ]
    );
    assert_eq!(
        settings.enabled_platform_order(),
        vec![
            Platform::Netease,
            Platform::Kuwo,
            Platform::Kugou,
            Platform::Migu
        ]
    );
    assert_eq!(settings.platform_enabled["futurePlatform"], true);
}

#[test]
fn moving_items_stops_at_list_edges_and_toggle_queries_respect_global_enable() {
    let mut settings = SourceSwitchSettings::default();
    settings.move_stage(SourceSwitchStageId::Origin, -1);
    assert_eq!(settings.stages[0].id, SourceSwitchStageId::Origin);
    settings.move_stage(SourceSwitchStageId::Origin, 1);
    assert_eq!(settings.stages[1].id, SourceSwitchStageId::Origin);
    settings.set_stage_enabled(SourceSwitchStageId::Scripts, false);
    assert_eq!(
        settings.enabled_stages_in_order(),
        vec![SourceSwitchStageId::FindMusic, SourceSwitchStageId::Origin]
    );
    settings.set_enabled(false);
    assert!(settings.enabled_stages_in_order().is_empty());
    assert!(!settings.stage_enabled(SourceSwitchStageId::FindMusic));
}

#[test]
fn script_sync_keeps_existing_order_and_choices_then_appends_enabled_scripts() {
    let mut settings = SourceSwitchSettings::from_persisted(&json!({
        "scriptOrder": ["b", "removed", "a", "b"],
        "scriptEnabled": { "a": false, "b": true, "removed": false }
    }));
    settings.sync_scripts(&["a".into(), "c".into(), "c".into()]);

    assert_eq!(settings.script_order, vec!["a", "c"]);
    assert_eq!(settings.script_enabled["a"], false);
    assert_eq!(settings.script_enabled["c"], true);
    let (order, include_unlisted) = settings.enabled_script_order();
    assert_eq!(order, vec!["c"]);
    assert!(include_unlisted);
}

#[test]
fn platform_and_script_moves_respect_edges_and_enable_choices() {
    let mut settings = SourceSwitchSettings::default();
    settings.move_platform(Platform::Kuwo, -1);
    assert_eq!(settings.platform_order[0], Platform::Kuwo);
    settings.move_platform(Platform::Kuwo, 1);
    assert_eq!(settings.platform_order[1], Platform::Kuwo);
    settings.set_platform_enabled(Platform::Kuwo, false);
    assert!(!settings.enabled_platform_order().contains(&Platform::Kuwo));

    settings.script_order = vec!["first".into(), "second".into()];
    settings.move_script("second", 1);
    assert_eq!(settings.script_order, vec!["first", "second"]);
    settings.move_script("second", -1);
    assert_eq!(settings.script_order, vec!["second", "first"]);
    settings.set_script_enabled("second", false);
    assert_eq!(settings.enabled_script_order().0, vec!["first"]);
}

#[test]
fn malformed_persisted_state_uses_defaults_without_duplicating_known_entries() {
    let settings = SourceSwitchSettings::from_persisted(&json!({
        "enabled": 1,
        "rememberToggleChoices": null,
        "stages": "bad",
        "platformOrder": ["not-a-platform"],
        "scriptOrder": ["", 1, "new", "new"],
        "scriptEnabled": [true]
    }));

    assert!(settings.enabled);
    assert!(settings.remember_toggle_choices);
    assert_eq!(settings.stages.len(), 3);
    assert_eq!(settings.platform_order.len(), 5);
    assert_eq!(settings.script_order, vec!["new", "new"]);
    assert!(settings.script_enabled.is_empty());
}
