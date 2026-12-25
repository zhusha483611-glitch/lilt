use lilt::backup::{
    BackupItemKey, BackupSelectionPatch, normalize_selection, resolve_included_items,
};

#[test]
fn default_selection_enables_all_four_existing_backup_items() {
    let selection = normalize_selection(None, true);

    assert_eq!(
        selection.selected_items(),
        [
            BackupItemKey::OnlineFavorites,
            BackupItemKey::OnlinePlaylists,
            BackupItemKey::NeteaseCookie,
            BackupItemKey::LxSources,
        ]
    );
}

#[test]
fn partial_selection_keeps_missing_fields_at_the_requested_default() {
    let patch = BackupSelectionPatch {
        online_favorites: Some(false),
        online_playlists: None,
        netease_cookie: Some(true),
        lx_sources: None,
    };

    let selection = normalize_selection(Some(&patch), false);

    assert_eq!(selection.selected_items(), [BackupItemKey::NeteaseCookie]);
}

#[test]
fn absent_included_items_means_all_but_an_empty_list_means_none() {
    assert_eq!(
        resolve_included_items(None),
        [
            BackupItemKey::OnlineFavorites,
            BackupItemKey::OnlinePlaylists,
            BackupItemKey::NeteaseCookie,
            BackupItemKey::LxSources,
        ]
    );
    assert!(resolve_included_items(Some(&[])).is_empty());
}

#[test]
fn included_items_drop_unknowns_and_duplicates_while_preserving_input_order() {
    let raw = [
        "lxSources",
        "futureItem",
        "onlinePlaylists",
        "lxSources",
        "onlineFavorites",
    ];

    assert_eq!(
        resolve_included_items(Some(&raw)),
        [
            BackupItemKey::LxSources,
            BackupItemKey::OnlinePlaylists,
            BackupItemKey::OnlineFavorites,
        ]
    );
}

#[test]
fn backup_item_key_json_values_keep_existing_camel_case_literals() {
    assert_eq!(
        serde_json::to_value(BackupItemKey::NeteaseCookie).unwrap(),
        "neteaseCookie"
    );
    assert_eq!(
        serde_json::from_value::<BackupItemKey>(serde_json::json!("onlinePlaylists")).unwrap(),
        BackupItemKey::OnlinePlaylists
    );
}
