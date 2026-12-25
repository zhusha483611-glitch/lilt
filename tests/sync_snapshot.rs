use lilt::model::data_sync::{DataSyncSnapshotData, DataSyncTheme};
use lilt::sync::snapshot::{clone_snapshot, default_snapshot, stable_equal};
use serde_json::json;

#[test]
fn default_snapshot_matches_renderer_and_lx_compat_defaults() {
    let snapshot = default_snapshot();

    assert!(snapshot.user.favorites.is_empty());
    assert_eq!(
        snapshot.user.playlist_section_order,
        ["custom", "local", "online"]
    );
    assert_eq!(snapshot.ui.theme, DataSyncTheme::Dark);
    assert_eq!(snapshot.ui.global_font_size, Some(16.0));
    assert_eq!(snapshot.ui.lyrics_player_mode, "default");
    assert_eq!(snapshot.ui.player_backdrop_mode, "dynamic");
    assert_eq!(
        snapshot.download.download_file_name_parts,
        ["artist", "title"]
    );
    assert_eq!(snapshot.download.download_file_name_separator, "-");
    assert_eq!(
        snapshot.source_switch.platform_order,
        ["kuwo", "kugou", "migu", "netease", "qq"]
    );
    assert!(snapshot.source_switch.enabled);
    assert!(snapshot.source_switch.remember_toggle_choices);
}

#[test]
fn clone_snapshot_fills_missing_global_font_size_and_copies_nested_json() {
    let mut snapshot = default_snapshot();
    snapshot.ui.global_font_size = None;
    snapshot
        .user
        .favorites
        .push(json!({"id":"one", "extra":{"value":1}}));

    let cloned = clone_snapshot(&snapshot);

    assert_eq!(cloned.ui.global_font_size, Some(16.0));
    assert_eq!(cloned.user.favorites, snapshot.user.favorites);
    assert_ne!(cloned.ui.global_font_size, snapshot.ui.global_font_size);
    let mut cloned = cloned;
    cloned.user.favorites[0]["extra"]["value"] = json!(2);
    assert_eq!(snapshot.user.favorites[0]["extra"]["value"], json!(1));
}

#[test]
fn stable_equality_ignores_object_key_order_but_preserves_arrays_and_types() {
    assert!(stable_equal(
        &json!({"nested":{"a":1, "b":[1, "1"]}}),
        &json!({"nested":{"b":[1, "1"], "a":1}})
    ));
    assert!(!stable_equal(&json!([1, 2]), &json!([2, 1])));
    assert!(!stable_equal(&json!({"value":1}), &json!({"value":"1"})));
    assert!(!stable_equal(&json!({"value":1}), &json!({"value":1.5})));
}

#[test]
fn snapshot_data_round_trips_every_known_section_and_user_payload() {
    let input = json!({
        "user": {"favorites":[{"id":"42","newField":true}],"playlists":[],"onlinePlaylists":[],"recentlyPlayed":[],"playHistory":[],"playlistSectionOrder":["online","local","custom"]},
        "feature": {"dislikeRules":"artist:bad","searchHistory":["song"]},
        "ui": {"theme":"system","fontFamily":"Sans","customFontDataUrl":"data:font","globalFontSize":18,"closeBehavior":"background","backgroundSettings":{"nested":{"opacity":0.5}},"lyricsPlayerMode":"amll","playerBackdropMode":"static"},
        "download": {"downloadFileNameRuleEnabled":true,"downloadFileNameParts":["title","artist"],"downloadFileNameSeparator":"_","saveExternalMetadataFiles":true},
        "sourceSwitch": {"enabled":false,"rememberToggleChoices":false,"stages":[{"id":"scripts","enabled":false}],"platformOrder":["qq"],"platformEnabled":{"qq":false},"scriptOrder":["script"],"scriptEnabled":{"script":false}}
    });

    let parsed: DataSyncSnapshotData = serde_json::from_value(input.clone()).unwrap();
    assert!(stable_equal(&serde_json::to_value(parsed).unwrap(), &input));
}
