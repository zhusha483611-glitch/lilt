#[allow(dead_code)]
#[path = "../src/local_storage.rs"]
mod local_storage;

use local_storage::{JsonDocumentStore, StoreError, sollin_home};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_TEMP_ROOT: AtomicU64 = AtomicU64::new(0);

struct TempRoot(PathBuf);

impl TempRoot {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "sollin-document-store-{}-{}",
            std::process::id(),
            NEXT_TEMP_ROOT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).unwrap();
        Self(root)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn writes_and_reads_documents_at_the_existing_store_path() {
    let root = TempRoot::new();
    let store = JsonDocumentStore::new(root.path());
    let webdav_config = json!({
        "serverUrl": "https://dav.example.test/remote.php/dav/files/user",
        "username": "user",
        "password": "secret",
        "remoteDirectory": "sollin_music_backups"
    });

    store.write("webdav-config", webdav_config.clone()).unwrap();
    store.flush().unwrap();

    assert_eq!(store.read("webdav-config").unwrap(), Some(webdav_config));
    let path = root.path().join("store/webdav-config.json");
    let content = fs::read_to_string(path).unwrap();
    assert!(content.ends_with('\n'));
    assert!(content.contains("\n  \"data\":"));
}

#[test]
fn application_data_root_keeps_the_existing_home_directory_name() {
    assert_eq!(
        sollin_home(Path::new("/home/sollin-user")),
        Path::new("/home/sollin-user").join(".sollin")
    );
}

#[test]
fn read_returns_pending_document_before_flush() {
    let root = TempRoot::new();
    let store = JsonDocumentStore::new(root.path());
    let value = json!({"state": {"theme": "dark"}, "version": 1});

    store.write("ui", value.clone()).unwrap();

    assert_eq!(store.read("ui").unwrap(), Some(value));
    assert!(!root.path().join("store/ui.json").exists());
}

#[test]
fn immediate_write_flushes_pending_value_and_replaces_it() {
    let root = TempRoot::new();
    let store = JsonDocumentStore::new(root.path());
    store.write("ui", json!({"data": "old"})).unwrap();
    let value = json!({"data": "new"});

    store.write_immediate("ui", value.clone()).unwrap();

    assert_eq!(store.read("ui").unwrap(), Some(value));
    assert!(root.path().join("store/ui.json").exists());
}

#[test]
fn immediate_write_replaces_an_existing_document() {
    let root = TempRoot::new();
    let store = JsonDocumentStore::new(root.path());
    store.write_immediate("ui", json!({"version": 1})).unwrap();
    store.write_immediate("ui", json!({"version": 2})).unwrap();

    assert_eq!(store.read("ui").unwrap(), Some(json!({"version": 2})));
}

#[test]
fn reads_legacy_zustand_envelope_and_rewrites_canonical_document() {
    let root = TempRoot::new();
    let store = JsonDocumentStore::new(root.path());
    let path = root.path().join("store/ui.json");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
        &path,
        serde_json::to_vec(&json!({"state": {"theme": "dark"}, "version": 7})).unwrap(),
    )
    .unwrap();

    let value = store.read("ui").unwrap().unwrap();

    assert_eq!(value, json!({"state": {"theme": "dark"}, "version": 7}));
    let canonical: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(canonical["data"], value);
    assert_eq!(canonical["state"], json!({"theme": "dark"}));
    assert_eq!(canonical["version"], 7);
}

#[test]
fn merges_legacy_envelope_fields_without_losing_ordered_favorites() {
    let root = TempRoot::new();
    let store = JsonDocumentStore::new(root.path());
    let path = root.path().join("store/user.json");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
        &path,
        serde_json::to_vec(&json!({
            "data": {"state": {"favorites": [{"id": "new", "platform": "qq"}]}, "version": 3},
            "state": {"favorites": [{"id": "old", "platform": "netease"}], "theme": "dark"},
            "version": 2
        }))
        .unwrap(),
    )
    .unwrap();

    let value = store.read("user").unwrap().unwrap();

    assert_eq!(
        value["state"]["favorites"],
        json!([
            {"id": "new", "platform": "qq"},
            {"id": "old", "platform": "netease"}
        ])
    );
    assert_eq!(value["version"], 3);
}

#[test]
fn invalid_document_names_match_existing_validation() {
    let root = TempRoot::new();
    let store = JsonDocumentStore::new(root.path());

    for name in [
        "",
        "_hidden",
        "../user",
        "space name",
        "a".repeat(65).as_str(),
    ] {
        assert_eq!(store.read(name).unwrap(), None);
        assert_eq!(
            store.write(name, json!(null)).unwrap_err().to_string(),
            "invalid name"
        );
    }

    assert!(store.write("source-switch.v2_1-test", json!(true)).is_ok());
}

#[test]
fn remove_cancels_pending_writes_and_deletes_existing_document() {
    let root = TempRoot::new();
    let store = JsonDocumentStore::new(root.path());
    store
        .write_immediate("ui", json!({"data": {"state": {"theme": "dark"}}}))
        .unwrap();
    store
        .write("ui", json!({"state": {"theme": "light"}, "version": 1}))
        .unwrap();

    store.remove("ui").unwrap();
    store.flush().unwrap();

    assert_eq!(store.read("ui").unwrap(), None);
    assert!(!root.path().join("store/ui.json").exists());
}

#[test]
fn read_many_returns_null_for_missing_and_invalid_names() {
    let root = TempRoot::new();
    let store = JsonDocumentStore::new(root.path());
    store
        .write_immediate("ui", json!({"theme": "dark"}))
        .unwrap();

    let docs = store.read_many(["ui", "missing", "../outside"]).unwrap();

    assert_eq!(docs["ui"], Some(json!({"theme": "dark"})));
    assert_eq!(docs["missing"], None);
    assert_eq!(docs["../outside"], None);
}

#[test]
fn read_surfaces_corrupt_documents_instead_of_treating_them_as_missing() {
    let root = TempRoot::new();
    let store = JsonDocumentStore::new(root.path());
    let path = root.path().join("store/ui.json");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, b"{broken").unwrap();

    assert!(matches!(store.read("ui"), Err(StoreError::Json(_))));
}

#[test]
fn flush_attempts_each_document_and_returns_a_write_error() {
    let root = TempRoot::new();
    let store = JsonDocumentStore::new(root.path());
    store.write("blocked", json!({"value": 1})).unwrap();
    store.write("other", json!({"value": 2})).unwrap();
    fs::create_dir_all(root.path().join("store/blocked.json")).unwrap();

    assert!(store.flush().is_err());
    assert!(root.path().join("store/other.json").is_file());
}

#[test]
fn imports_legacy_documents_before_marking_migration_complete() {
    let root = TempRoot::new();
    let store = JsonDocumentStore::new(root.path());
    let documents = [
        (
            "user".to_owned(),
            json!({"state": {"favorites": ["a"]}, "version": 1}),
        ),
        (
            "local-music".to_owned(),
            json!({"state": {"songs": ["song"]}, "version": 2}),
        ),
    ];

    assert_eq!(store.import_legacy_documents(&documents).unwrap(), 2);
    assert_eq!(store.read("user").unwrap(), Some(documents[0].1.clone()));
    assert_eq!(
        store.read("local-music").unwrap(),
        Some(documents[1].1.clone())
    );
    assert_eq!(store.legacy_migration_completed(), Some(true));
}

#[test]
fn legacy_import_is_idempotent_and_rejects_invalid_names_without_marking_complete() {
    let root = TempRoot::new();
    let store = JsonDocumentStore::new(root.path());
    let documents = [("../outside".to_owned(), json!({"state": {}}))];

    assert!(store.import_legacy_documents(&documents).is_err());
    assert_eq!(store.legacy_migration_completed(), None);
    assert_eq!(store.read("user").unwrap(), None);

    let valid = [("user".to_owned(), json!({"state": {"name": "first"}}))];
    assert_eq!(store.import_legacy_documents(&valid).unwrap(), 1);
    let changed = [("user".to_owned(), json!({"state": {"name": "second"}}))];
    assert_eq!(store.import_legacy_documents(&changed).unwrap(), 0);
    assert_eq!(store.read("user").unwrap(), Some(valid[0].1.clone()));
}

#[test]
fn typed_document_facade_round_trips_every_persisted_document_name() {
    let root = TempRoot::new();
    let store = JsonDocumentStore::new(root.path());
    let documents = [
        "ui",
        "feature",
        "source-switch",
        "download",
        "auth",
        "player",
        "user",
        "local-music",
        "lx-source-config",
        "window-state",
        "global-shortcuts",
        "toggle-source",
        "webdav",
        "cache-settings",
        "audio-cache-settings",
        "misc",
        "analytics",
    ];

    for (index, name) in documents.iter().enumerate() {
        store
            .write_typed(name, &json!({"index": index, "name": name}))
            .unwrap();
    }
    store.flush().unwrap();

    for (index, name) in documents.iter().enumerate() {
        let value: Value = store.read_typed(name).unwrap().unwrap();
        assert_eq!(value, json!({"index": index, "name": name}));
    }
}

#[test]
fn storage_runtime_fixture_covers_all_document_contracts() {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/storage_runtime/documents.json")).unwrap();
    for name in local_storage::PERSISTED_DOCUMENT_NAMES {
        assert!(
            fixture.get(name).is_some(),
            "missing fixture document: {name}"
        );
    }
    for name in local_storage::SERVICE_DOCUMENT_NAMES {
        assert!(
            fixture.get(name).is_some(),
            "missing fixture service document: {name}"
        );
    }
}

#[test]
fn failed_flush_keeps_the_last_successful_value_and_pending_retry() {
    let root = TempRoot::new();
    let store = JsonDocumentStore::new(root.path());
    store.write_immediate("ui", json!({"version": 1})).unwrap();

    let path = root.path().join("store/ui.json");
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    store.write("ui", json!({"version": 2})).unwrap();

    assert!(store.flush().is_err());
    assert_eq!(
        store.read_successful("ui").unwrap(),
        Some(json!({"version": 1}))
    );
    assert_eq!(store.pending("ui"), Some(json!({"version": 2})));

    fs::remove_dir(&path).unwrap();
    store.flush().unwrap();
    assert_eq!(store.read("ui").unwrap(), Some(json!({"version": 2})));
    assert_eq!(store.pending("ui"), None);
}

#[test]
fn failed_delete_keeps_the_value_and_retries_on_flush() {
    let root = TempRoot::new();
    let store = JsonDocumentStore::new(root.path());
    store
        .write_immediate("ui", json!({"theme": "dark"}))
        .unwrap();
    let path = root.path().join("store/ui.json");
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();

    assert!(store.remove("ui").is_err());
    assert_eq!(
        store.read_successful("ui").unwrap(),
        Some(json!({"theme": "dark"}))
    );
    assert!(store.pending_delete("ui"));

    fs::remove_dir(path).unwrap();
    store.flush().unwrap();
    assert_eq!(store.read("ui").unwrap(), None);
    assert!(!store.pending_delete("ui"));
}

#[test]
fn staged_transaction_commits_all_documents_or_leaves_existing_files_untouched() {
    let root = TempRoot::new();
    let store = JsonDocumentStore::new(root.path());
    store
        .write_immediate("first", json!({"version": 1}))
        .unwrap();
    store
        .write_immediate("third", json!({"version": 1}))
        .unwrap();

    let blocked = root.path().join("store/zz-blocked.json");
    fs::create_dir_all(&blocked).unwrap();
    let mut transaction = store.begin_transaction();
    transaction
        .stage_write("first", json!({"version": 2}))
        .unwrap();
    transaction
        .stage_write("zz-blocked", json!({"version": 2}))
        .unwrap();
    transaction
        .stage_write("third", json!({"version": 2}))
        .unwrap();

    assert!(transaction.commit().is_err());
    assert_eq!(
        store.read_successful("first").unwrap(),
        Some(json!({"version": 1}))
    );
    assert_eq!(
        store.read_successful("third").unwrap(),
        Some(json!({"version": 1}))
    );
    assert!(transaction.is_pending());

    fs::remove_dir(blocked).unwrap();
    transaction.commit().unwrap();
    assert_eq!(store.read("first").unwrap(), Some(json!({"version": 2})));
    assert_eq!(
        store.read("zz-blocked").unwrap(),
        Some(json!({"version": 2}))
    );
    assert_eq!(store.read("third").unwrap(), Some(json!({"version": 2})));
    assert!(!transaction.is_pending());
}

#[test]
fn staged_transaction_rollback_discards_every_document_without_touching_disk() {
    let root = TempRoot::new();
    let store = JsonDocumentStore::new(root.path());
    store
        .write_immediate("ui", json!({"theme": "dark"}))
        .unwrap();
    let mut transaction = store.begin_transaction();
    transaction
        .stage_write("ui", json!({"theme": "light"}))
        .unwrap();
    transaction
        .stage_write("feature", json!({"enabled": false}))
        .unwrap();
    transaction.rollback();

    assert_eq!(store.read("ui").unwrap(), Some(json!({"theme": "dark"})));
    assert_eq!(store.read("feature").unwrap(), None);
    assert!(!transaction.is_pending());
}

#[test]
fn staged_transaction_can_delete_alongside_writes() {
    let root = TempRoot::new();
    let store = JsonDocumentStore::new(root.path());
    store.write_immediate("old", json!({"value": 1})).unwrap();
    let mut transaction = store.transaction();
    transaction.stage_delete("old").unwrap();
    transaction
        .stage_document("new", &json!({"value": 2}))
        .unwrap();

    transaction.commit().unwrap();
    assert_eq!(store.read("old").unwrap(), None);
    assert_eq!(store.read("new").unwrap(), Some(json!({"value": 2})));
}

#[test]
fn legacy_import_only_marks_complete_after_a_retryable_full_success() {
    let root = TempRoot::new();
    let store = JsonDocumentStore::new(root.path());
    let blocked = root.path().join("store/local-music.json");
    fs::create_dir_all(&blocked).unwrap();
    let documents = [
        ("auth".to_owned(), json!({"state": {"cookie": "old"}})),
        ("user".to_owned(), json!({"state": {"favorites": ["a"]}})),
        (
            "local-music".to_owned(),
            json!({"state": {"songs": ["song"]}}),
        ),
    ];

    assert!(store.import_legacy_documents(&documents).is_err());
    assert_eq!(store.legacy_migration_completed(), None);
    assert_eq!(store.read("auth").unwrap(), None);
    assert_eq!(store.read("user").unwrap(), None);

    fs::remove_dir(blocked).unwrap();
    assert_eq!(store.import_legacy_documents(&documents).unwrap(), 3);
    assert_eq!(store.legacy_migration_completed(), Some(true));
}

#[test]
fn failed_completion_marker_write_is_retryable_and_not_reported_as_complete() {
    let root = TempRoot::new();
    let store = JsonDocumentStore::new(root.path());
    let marker = root.path().join("store/legacy-storage-migration-v1.json");
    fs::create_dir_all(&marker).unwrap();
    let documents = [
        ("auth".to_owned(), json!({"state": {"cookie": "old"}})),
        ("user".to_owned(), json!({"state": {"name": "Ada"}})),
    ];

    assert!(store.import_legacy_documents(&documents).is_err());
    assert_eq!(store.legacy_migration_completed(), None);
    assert_eq!(store.read("auth").unwrap(), None);
    assert_eq!(store.read("user").unwrap(), None);

    fs::remove_dir(marker).unwrap();
    assert_eq!(store.import_legacy_documents(&documents).unwrap(), 2);
    assert_eq!(store.legacy_migration_completed(), Some(true));
}
