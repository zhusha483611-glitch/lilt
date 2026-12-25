#![cfg(not(target_arch = "wasm32"))]

use lilt::local_storage::JsonDocumentStore;
use lilt::ui::persist_app_state;
use lilt::ui::state::AppState;
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_ROOT: AtomicU64 = AtomicU64::new(0);

struct TempRoot(PathBuf);

impl TempRoot {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "sollin-ui-app-lifecycle-{}-{}",
            std::process::id(),
            NEXT_ROOT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).expect("create lifecycle fixture root");
        Self(root)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn lifecycle_writeback_round_trips_hydrated_state_documents() {
    let root = TempRoot::new();
    let store = JsonDocumentStore::new(root.path());
    let mut state = AppState::default();
    state.ui.theme = "dark".to_owned();
    state.feature.search_history = vec!["夜曲".to_owned()];
    state.download.download_directory = "/music".to_owned();
    state.library.play_history.push(
        serde_json::from_value(json!({
            "id": "played",
            "name": "Played",
            "artist": "A",
            "album": "B",
            "duration": 12.0,
            "platform": "qq"
        }))
        .expect("parse playback history song"),
    );
    state
        .persisted_documents
        .insert("toggle-source".to_owned(), json!({"enabled": true}));
    state
        .persisted_documents
        .insert("sollin-analytics".to_owned(), json!({"totalLaunches": 4}));

    persist_app_state(&store, &state).expect("write all app documents");

    assert_eq!(
        store.read("ui").expect("read ui").unwrap()["state"]["theme"],
        "dark"
    );
    assert_eq!(
        store.read("feature").expect("read feature").unwrap()["state"]["searchHistory"],
        json!(["夜曲"])
    );
    assert_eq!(
        store.read("download").expect("read download").unwrap()["state"]["downloadDirectory"],
        "/music"
    );
    // Raw settings domains survive one app writeback cycle instead of being
    // dropped merely because AppState does not yet expose typed fields.
    assert_eq!(
        store
            .read("toggle-source")
            .expect("read toggle source")
            .unwrap()["enabled"],
        true
    );
    assert_eq!(
        store.read("user").expect("read user library").unwrap()["state"]["playHistory"][0]["id"],
        "played"
    );
    assert_eq!(
        store
            .read("sollin-analytics")
            .expect("read analytics service document")
            .unwrap()["totalLaunches"],
        4
    );
}

#[test]
fn failed_lifecycle_commit_keeps_previous_documents_and_queues_retry() {
    let root = TempRoot::new();
    let store = JsonDocumentStore::new(root.path());
    store
        .write_immediate("ui", json!({"state": {"theme": "light"}, "version": 0}))
        .expect("seed durable ui document");

    // A directory at the target document path makes the atomic replacement
    // fail without changing the prior durable file.
    fs::create_dir_all(root.path().join("store/feature.json"))
        .expect("create blocking feature path");
    let mut state = AppState::default();
    state.ui.theme = "dark".to_owned();
    state.feature.search_history = vec!["blocked".to_owned()];

    assert!(persist_app_state(&store, &state).is_err());
    assert_eq!(
        store
            .read_successful("ui")
            .expect("read previous ui")
            .unwrap()["state"]["theme"],
        "light"
    );
    assert_eq!(
        store.pending("feature").expect("feature retry payload")["state"]["searchHistory"],
        json!(["blocked"])
    );
}
