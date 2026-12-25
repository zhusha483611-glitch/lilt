use lilt::sync::merge::{
    FavoriteSyncChange, merge_online_favorites, prune_acknowledged_favorite_changes,
};
use serde_json::json;
use std::collections::BTreeMap;

fn song(id: serde_json::Value, platform: serde_json::Value, name: &str) -> serde_json::Value {
    json!({"id": id, "platform": platform, "name": name})
}

#[test]
fn merge_keeps_local_order_then_adds_remote_only_songs_by_platform_identity() {
    let local = vec![
        song(json!("1"), json!("netease"), "local one"),
        song(json!("2"), json!("qq"), "local two"),
    ];
    let remote = vec![
        song(json!("2"), json!("qq"), "stale two"),
        song(json!("1"), json!("kugou"), "different platform"),
        song(json!("3"), json!("migu"), "remote only"),
    ];

    let merged = merge_online_favorites(&local, &remote, &[]);

    assert_eq!(
        merged,
        vec![
            local[0].clone(),
            local[1].clone(),
            remote[1].clone(),
            remote[2].clone()
        ]
    );
}

#[test]
fn add_change_prefers_local_song_then_remote_or_change_song_as_appropriate() {
    let local = vec![song(json!("1"), json!("wy"), "local")];
    let remote = vec![song(json!("1"), json!("wy"), "remote")];
    let changes = vec![
        (
            "wy:1".to_owned(),
            FavoriteSyncChange::Add(song(json!("1"), json!("wy"), "change")),
        ),
        (
            "qq:2".to_owned(),
            FavoriteSyncChange::Add(song(json!("2"), json!("qq"), "added")),
        ),
    ];

    let merged = merge_online_favorites(&local, &remote, &changes);

    assert_eq!(merged[0], song(json!("2"), json!("qq"), "added"));
    assert_eq!(merged[1], local[0]);
}

#[test]
fn remove_changes_delete_matching_keys_and_unknown_actions_only_retain_local_values() {
    let local = vec![
        song(json!("1"), json!("wy"), "one"),
        song(json!("2"), json!("wy"), "two"),
    ];
    let remote = vec![song(json!("3"), json!("wy"), "three")];
    let changes = vec![
        ("wy:1".to_owned(), FavoriteSyncChange::Remove),
        (
            "wy:2".to_owned(),
            FavoriteSyncChange::Other {
                action: "future".to_owned(),
            },
        ),
        (
            "wy:3".to_owned(),
            FavoriteSyncChange::Other {
                action: "future".to_owned(),
            },
        ),
    ];

    let merged = merge_online_favorites(&local, &remote, &changes);

    assert_eq!(merged, vec![local[1].clone(), remote[0].clone()]);
}

#[test]
fn songs_without_identity_are_kept_unmerged_and_empty_key_removal_matches_legacy() {
    let missing = json!({"name":"no identity"});
    let local = vec![missing.clone(), missing.clone()];
    assert_eq!(merge_online_favorites(&local, &[], &[]), local);
    assert!(
        merge_online_favorites(&local, &[], &[(String::new(), FavoriteSyncChange::Remove)])
            .is_empty()
    );
}

#[test]
fn identity_coercion_matches_javascript_for_numbers_and_array_values() {
    let first = song(json!(1), json!("wy"), "first number");
    let duplicate = song(json!("1"), json!("wy"), "numeric string");
    let array = song(json!(["a", "b"]), json!("wy"), "array id");

    let merged = merge_online_favorites(
        std::slice::from_ref(&first),
        &[duplicate, array.clone()],
        &[],
    );

    assert_eq!(merged, vec![first, array]);
}

#[test]
fn prune_keeps_add_until_remote_has_it_and_remove_until_remote_omits_it() {
    let changes = BTreeMap::from([
        (
            "wy:1".to_owned(),
            FavoriteSyncChange::Add(song(json!("1"), json!("wy"), "one")),
        ),
        (
            "wy:2".to_owned(),
            FavoriteSyncChange::Add(song(json!("2"), json!("wy"), "two")),
        ),
        ("wy:3".to_owned(), FavoriteSyncChange::Remove),
        ("wy:4".to_owned(), FavoriteSyncChange::Remove),
    ]);
    let remote = vec![
        song(json!("1"), json!("wy"), "ack add"),
        song(json!("3"), json!("wy"), "still removed"),
    ];

    let remaining = prune_acknowledged_favorite_changes(&changes, &remote);

    assert_eq!(
        remaining.keys().cloned().collect::<Vec<_>>(),
        vec!["wy:2", "wy:3"]
    );
}
