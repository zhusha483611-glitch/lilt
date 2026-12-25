use std::collections::BTreeMap;

use lilt::model::data_sync::{DataSyncConfig, DataSyncSnapshot};
use lilt::model::song::Platform;
use lilt::settings::source_switch::SourceSwitchSettings;
use lilt::sync::merge::FavoriteSyncChange;
use lilt::sync::service::{
    DataSyncService, SnapshotOutcome, SyncLocalState, SyncTransport, apply_source_switch_snapshot,
    default_desktop_config,
};
use lilt::sync::snapshot::default_snapshot;
use serde_json::json;

#[derive(Default)]
struct RecordingTransport;

impl SyncTransport for RecordingTransport {
    fn send_snapshot(&mut self, _snapshot: DataSyncSnapshot) -> Result<(), String> {
        Ok(())
    }
}

fn service(local: SyncLocalState) -> DataSyncService<RecordingTransport> {
    DataSyncService::new(
        DataSyncConfig {
            enabled: true,
            ..default_desktop_config()
        },
        local,
        "device-a",
        "Device A",
    )
}

fn snapshot(source: &str, revision: f64, dislike_rules: &str) -> DataSyncSnapshot {
    let mut data = default_snapshot();
    data.feature.dislike_rules = dislike_rules.to_owned();
    DataSyncSnapshot {
        revision,
        source_id: source.to_owned(),
        source_name: source.to_owned(),
        updated_at: revision,
        data,
    }
}

#[test]
fn stale_revision_is_scoped_to_its_source() {
    let mut service = service(SyncLocalState::default());

    assert_eq!(
        service.receive_snapshot(snapshot("device-b", 2.0, "from b")),
        SnapshotOutcome::Applied
    );
    assert_eq!(
        service.receive_snapshot(snapshot("device-b", 1.0, "stale b")),
        SnapshotOutcome::IgnoredStale
    );
    assert_eq!(
        service.receive_snapshot(snapshot("device-c", 1.0, "from c")),
        SnapshotOutcome::Applied
    );
    assert_eq!(
        service.receive_snapshot(snapshot("device-b", 1.0, "stale b after c")),
        SnapshotOutcome::IgnoredStale
    );
    assert_eq!(service.local().dislike_rules, "from c");
    assert_eq!(service.status().revision, 1.0);
}

#[test]
fn acknowledged_favorite_journal_changes_apply_once_without_reapplying_snapshot_data() {
    let favorite = json!({"id": "added", "platform": "qq"});
    let local = SyncLocalState {
        favorites: vec![favorite.clone()],
        favorite_sync_changes: BTreeMap::from([
            (
                "qq:added".to_owned(),
                FavoriteSyncChange::Add(favorite.clone()),
            ),
            ("qq:removed".to_owned(), FavoriteSyncChange::Remove),
        ]),
        ..SyncLocalState::default()
    };
    let mut data = default_snapshot();
    data.user.favorites = vec![favorite.clone()];
    let remote = DataSyncSnapshot {
        revision: 1.0,
        source_id: "device-b".to_owned(),
        source_name: "Device B".to_owned(),
        updated_at: 1.0,
        data,
    };
    let mut service = service(local);

    assert_eq!(
        service.receive_snapshot(remote.clone()),
        SnapshotOutcome::Applied
    );
    assert!(service.local().favorite_sync_changes.is_empty());
    assert_eq!(service.local().favorites, vec![favorite]);

    let mut newer_replay = remote;
    newer_replay.revision = 2.0;
    assert_eq!(
        service.receive_snapshot(newer_replay),
        SnapshotOutcome::IgnoredUnchanged
    );
    assert_eq!(service.status().revision, 2.0);
}

#[test]
fn repeated_remote_snapshot_is_unchanged_after_pending_favorite_merge() {
    let favorite = json!({"id": "local", "platform": "qq"});
    let local = SyncLocalState {
        favorites: vec![favorite.clone()],
        favorite_sync_changes: BTreeMap::from([(
            "qq:local".to_owned(),
            FavoriteSyncChange::Add(favorite.clone()),
        )]),
        ..SyncLocalState::default()
    };
    let mut service = service(local);
    let remote = snapshot("device-b", 1.0, "");

    assert_eq!(
        service.receive_snapshot(remote.clone()),
        SnapshotOutcome::IgnoredUnchanged
    );
    assert_eq!(service.local().favorites, vec![favorite]);
    assert!(
        service
            .local()
            .favorite_sync_changes
            .contains_key("qq:local")
    );

    let mut newer_remote = remote;
    newer_remote.revision = 2.0;
    assert_eq!(
        service.receive_snapshot(newer_remote),
        SnapshotOutcome::IgnoredUnchanged
    );
}

#[test]
fn applying_source_switch_snapshot_restores_platform_order() {
    let mut settings = SourceSwitchSettings::default();
    let mut snapshot = default_snapshot().source_switch;
    snapshot.platform_order = vec![
        "qq".to_owned(),
        "netease".to_owned(),
        "kuwo".to_owned(),
        "kugou".to_owned(),
        "migu".to_owned(),
    ];

    apply_source_switch_snapshot(&mut settings, &snapshot);

    assert_eq!(
        settings.platform_order,
        vec![
            Platform::Qq,
            Platform::Netease,
            Platform::Kuwo,
            Platform::Kugou,
            Platform::Migu,
        ]
    );
}
