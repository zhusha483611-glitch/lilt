//! Startup hydration for the persisted application documents.
//!
//! The legacy app hydrated each Zustand store from `~/.sollin/store/<name>.json`
//! (Electron) or `localStorage` (Web) and ran one-time legacy-key migration.
//! This module reads every persisted document through a target-appropriate
//! backend, migrates legacy keys on Web and returns one typed
//! [`HydratedAppState`] for the Dioxus shell.

use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt::{Display, Formatter};

use crate::desktop::{GlobalShortcutConfig, PersistedWindowState};
use crate::download::state::DownloadState;
use crate::library::UserLibraryState;
use crate::local_music::state::LocalMusicState;
use crate::lx_source::library::LxSourceLibrary;
use crate::model::netease_auth::NeteaseAuthDocumentState;
use crate::model::player::PersistedPlayerState;
use crate::settings::feature_store::{FeatureState, UiSettingsState};
use crate::settings::source_switch::SourceSwitchSettings;

/// Every document that can be restored during startup.
///
/// The first eleven entries are represented by typed fields on
/// [`HydratedAppState`].  The remaining documents are retained in
/// [`HydratedAppState::documents`] so a service can consume its persisted
/// settings without making hydration silently skip a store.
pub const HYDRATED_DOCUMENTS: [&str; 17] = crate::local_storage::PERSISTED_DOCUMENT_NAMES;

const TYPED_DOCUMENT_COUNT: usize = 11;

/// A document source failed to read or decode a document.
///
/// Missing documents are represented by `Ok(None)` and are not errors.  A
/// source must return one of these errors for malformed JSON or storage I/O so
/// hydration can report the affected document while continuing with defaults
/// for the other stores.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DocumentSourceError {
    Io(String),
    Json(String),
    Storage(String),
}

impl Display for DocumentSourceError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(message) => write!(formatter, "I/O error: {message}"),
            Self::Json(message) => write!(formatter, "JSON error: {message}"),
            Self::Storage(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for DocumentSourceError {}

impl From<std::io::Error> for DocumentSourceError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

impl From<serde_json::Error> for DocumentSourceError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error.to_string())
    }
}

impl From<crate::local_storage::StoreError> for DocumentSourceError {
    fn from(error: crate::local_storage::StoreError) -> Self {
        match error {
            crate::local_storage::StoreError::Io(error) => Self::Io(error.to_string()),
            crate::local_storage::StoreError::Json(error) => Self::Json(error.to_string()),
            crate::local_storage::StoreError::InvalidName => {
                Self::Storage("invalid document name".to_owned())
            }
        }
    }
}

/// Errors returned while importing a legacy WebView extraction.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
pub enum LegacyImportError {
    Extraction(Vec<String>),
    Store(crate::local_storage::StoreError),
}

#[cfg(not(target_arch = "wasm32"))]
impl Display for LegacyImportError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Extraction(errors) => {
                write!(
                    formatter,
                    "legacy storage extraction failed: {}",
                    errors.join("; ")
                )
            }
            Self::Store(error) => write!(formatter, "legacy document import failed: {error}"),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl std::error::Error for LegacyImportError {}

#[cfg(target_arch = "wasm32")]
impl From<crate::local_storage_web::WebStorageError> for DocumentSourceError {
    fn from(error: crate::local_storage_web::WebStorageError) -> Self {
        match error {
            crate::local_storage_web::WebStorageError::Unavailable => {
                Self::Storage("browser localStorage is unavailable".to_owned())
            }
            crate::local_storage_web::WebStorageError::Serialize(message) => Self::Json(message),
            crate::local_storage_web::WebStorageError::WriteFailed(message) => {
                Self::Storage(message)
            }
        }
    }
}

/// Everything the shell needs after reading the persisted documents.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HydratedAppState {
    pub feature: FeatureState,
    pub ui: UiSettingsState,
    pub source_switch: SourceSwitchSettings,
    pub download: DownloadState,
    pub auth: NeteaseAuthDocumentState,
    pub player: PersistedPlayerState,
    pub library: UserLibraryState,
    pub local_music: LocalMusicState,
    pub lx_library: LxSourceLibrary,
    pub window: PersistedWindowState,
    pub global_shortcuts: GlobalShortcutConfig,
    /// Raw values for every successfully read document, including settings
    /// domains that do not yet have a typed field on this state.
    pub documents: BTreeMap<String, Value>,
    /// Read/decode errors and non-fatal source diagnostics, prefixed with the
    /// document name. Migration warnings can accompany successfully loaded
    /// values, so the shell can surface them without blocking startup.
    pub document_errors: Vec<String>,
}

/// Document reader abstraction: native reads `~/.sollin/store/*.json`, Web
/// reads `localStorage` with legacy-key migration.
pub trait DocumentSource {
    fn read_document(&mut self, name: &str) -> Result<Option<Value>, DocumentSourceError>;

    /// Return and clear diagnostics from the most recent document read.
    /// Existing sources remain compatible and report none by default.
    fn take_diagnostics(&mut self) -> Vec<String> {
        Vec::new()
    }
}

impl HydratedAppState {
    pub fn document(&self, name: &str) -> Option<&Value> {
        self.documents.get(name)
    }

    pub fn from_source(source: &mut dyn DocumentSource) -> Self {
        let mut state = Self::default();
        let read = |source: &mut dyn DocumentSource,
                    name: &str,
                    documents: &mut BTreeMap<String, Value>,
                    errors: &mut Vec<String>| {
            let result = source.read_document(name);
            let diagnostics = source.take_diagnostics();
            let value = match result {
                Ok(value) => {
                    if let Some(value) = value.as_ref() {
                        documents.insert(name.to_owned(), value.clone());
                    }
                    value
                }
                Err(error) => {
                    errors.push(format!("{name}: {error}"));
                    None
                }
            };
            for diagnostic in diagnostics {
                errors.push(format!("{name}: {diagnostic}"));
            }
            value
        };
        let parse_or_record =
            |name: &str, errors: &mut Vec<String>, value: Option<Value>| -> Option<Value> {
                let value = value?;
                if !value.is_object() {
                    errors.push(name.to_owned());
                    return None;
                }
                Some(value)
            };

        let ui_raw = read(
            source,
            "ui",
            &mut state.documents,
            &mut state.document_errors,
        );
        let ui = parse_or_record("ui", &mut state.document_errors, ui_raw);
        state.ui = match ui.as_ref() {
            Some(value) => UiSettingsState::from_persisted(value),
            None => UiSettingsState::default(),
        };
        let feature_raw = read(
            source,
            "feature",
            &mut state.documents,
            &mut state.document_errors,
        );
        let feature = parse_or_record("feature", &mut state.document_errors, feature_raw);
        state.feature = match feature.as_ref() {
            Some(value) => FeatureState::from_persisted(value),
            None => FeatureState::default(),
        };
        let source_switch_raw = read(
            source,
            "source-switch",
            &mut state.documents,
            &mut state.document_errors,
        );
        let source_switch = parse_or_record(
            "source-switch",
            &mut state.document_errors,
            source_switch_raw,
        );
        state.source_switch = match source_switch.as_ref() {
            Some(value) => SourceSwitchSettings::from_persisted(value),
            None => SourceSwitchSettings::default(),
        };
        let download_raw = read(
            source,
            "download",
            &mut state.documents,
            &mut state.document_errors,
        );
        let download = parse_or_record("download", &mut state.document_errors, download_raw);
        state.download = DownloadState::from_document(download.as_ref());
        let auth_raw = read(
            source,
            "auth",
            &mut state.documents,
            &mut state.document_errors,
        );
        let auth = parse_or_record("auth", &mut state.document_errors, auth_raw);
        state.auth = NeteaseAuthDocumentState::from_document(auth.as_ref());
        let player_raw = read(
            source,
            "player",
            &mut state.documents,
            &mut state.document_errors,
        );
        let player = parse_or_record("player", &mut state.document_errors, player_raw);
        state.player = PersistedPlayerState::from_document(player.as_ref());
        let user_raw = read(
            source,
            "user",
            &mut state.documents,
            &mut state.document_errors,
        );
        let user = parse_or_record("user", &mut state.document_errors, user_raw);
        state.library = UserLibraryState::from_document(user.as_ref());
        let local_music_raw = read(
            source,
            "local-music",
            &mut state.documents,
            &mut state.document_errors,
        );
        let local_music =
            parse_or_record("local-music", &mut state.document_errors, local_music_raw);
        state.local_music = LocalMusicState::from_document(local_music.as_ref());
        let lx_raw = read(
            source,
            "lx-source-config",
            &mut state.documents,
            &mut state.document_errors,
        );
        let lx = parse_or_record("lx-source-config", &mut state.document_errors, lx_raw);
        state.lx_library = match lx.as_ref() {
            Some(value) => LxSourceLibrary::from_persisted(value),
            None => LxSourceLibrary::new(),
        };
        let window_raw = read(
            source,
            "window-state",
            &mut state.documents,
            &mut state.document_errors,
        );
        let window = parse_or_record("window-state", &mut state.document_errors, window_raw);
        state.window = PersistedWindowState::from_document(window.as_ref());
        let shortcuts_raw = read(
            source,
            "global-shortcuts",
            &mut state.documents,
            &mut state.document_errors,
        );
        let shortcuts = parse_or_record(
            "global-shortcuts",
            &mut state.document_errors,
            shortcuts_raw,
        );
        state.global_shortcuts = GlobalShortcutConfig::from_document(shortcuts.as_ref());

        for name in HYDRATED_DOCUMENTS.iter().skip(TYPED_DOCUMENT_COUNT) {
            let raw = read(
                source,
                name,
                &mut state.documents,
                &mut state.document_errors,
            );
            let _ = parse_or_record(name, &mut state.document_errors, raw);
        }
        state
    }
}

/// Native document source backed by the JSON document store.  Legacy WebView
/// documents can be imported once before hydration when provided.
#[cfg(not(target_arch = "wasm32"))]
pub struct NativeDocumentSource {
    store: crate::local_storage::JsonDocumentStore,
}

#[cfg(not(target_arch = "wasm32"))]
impl NativeDocumentSource {
    pub fn at_root(root: std::path::PathBuf) -> Self {
        Self {
            store: crate::local_storage::JsonDocumentStore::new(root),
        }
    }

    pub fn store(&self) -> &crate::local_storage::JsonDocumentStore {
        &self.store
    }

    pub fn import_legacy(
        &self,
        documents: &[(String, Value)],
    ) -> Result<usize, crate::local_storage::StoreError> {
        self.store.import_legacy_documents(documents)
    }

    /// Import a completed extraction without marking migration complete when
    /// any legacy source failed to read or decode.  The caller may retry the
    /// same extraction after fixing the source; this method never removes the
    /// old WebView data.
    pub fn import_legacy_extraction(
        &self,
        extraction: &crate::ui::legacy_storage::LegacyStorageExtraction,
    ) -> Result<usize, LegacyImportError> {
        let documents = extraction
            .documents
            .iter()
            .map(|document| (document.doc_name.clone(), document.value.clone()))
            .collect::<Vec<_>>();

        if extraction.retry_marker.retry_required {
            // Keep usable records available to the rest of the app, but do
            // not write the completion marker while any source failed. The
            // unchanged legacy profile can be retried on the next startup.
            for (name, value) in &documents {
                self.store
                    .write_immediate(name, value.clone())
                    .map_err(LegacyImportError::Store)?;
            }
            return Err(LegacyImportError::Extraction(
                extraction
                    .errors
                    .iter()
                    .map(|error| error.message.clone())
                    .collect(),
            ));
        }

        self.import_legacy(&documents)
            .map_err(LegacyImportError::Store)
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl DocumentSource for NativeDocumentSource {
    fn read_document(&mut self, name: &str) -> Result<Option<Value>, DocumentSourceError> {
        self.store.read(name).map_err(DocumentSourceError::from)
    }
}

/// In-memory source used by tests and as the Web fallback when localStorage
/// is unavailable.
#[derive(Clone, Debug, Default)]
pub struct MemoryDocumentSource {
    documents: BTreeMap<String, Value>,
    errors: BTreeMap<String, DocumentSourceError>,
}

impl MemoryDocumentSource {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, name: impl Into<String>, value: Value) {
        self.documents.insert(name.into(), value);
    }

    pub fn fail(&mut self, name: impl Into<String>, error: DocumentSourceError) {
        self.errors.insert(name.into(), error);
    }
}

impl DocumentSource for MemoryDocumentSource {
    fn read_document(&mut self, name: &str) -> Result<Option<Value>, DocumentSourceError> {
        if let Some(error) = self.errors.get(name) {
            return Err(error.clone());
        }
        Ok(self.documents.get(name).cloned())
    }
}

/// Web document source backed by `localStorage`, including legacy-key
/// migration for the Zustand stores.
#[cfg(target_arch = "wasm32")]
pub struct WebDocumentSource {
    storage: crate::local_storage_web::WebStorage,
    diagnostics: Vec<String>,
}

#[cfg(target_arch = "wasm32")]
impl WebDocumentSource {
    pub fn browser() -> Option<Self> {
        crate::local_storage_web::WebStorage::browser().map(|storage| Self {
            storage,
            diagnostics: Vec::new(),
        })
    }
}

#[cfg(target_arch = "wasm32")]
impl DocumentSource for WebDocumentSource {
    fn read_document(&mut self, name: &str) -> Result<Option<Value>, DocumentSourceError> {
        let read = self
            .storage
            .get_item_with_diagnostic(name)
            .map_err(DocumentSourceError::from)?;
        if let Some(diagnostic) = read.migration_diagnostic {
            self.diagnostics.push(diagnostic.to_string());
        }
        Ok(read.value)
    }

    fn take_diagnostics(&mut self) -> Vec<String> {
        std::mem::take(&mut self.diagnostics)
    }
}

/// Read every persisted document from a source and return the typed state.
pub fn hydrate_from(source: &mut dyn DocumentSource) -> HydratedAppState {
    HydratedAppState::from_source(source)
}

/// Build the typed state from already-loaded document values.
pub fn hydrate_from_documents(
    documents: &std::collections::BTreeMap<String, Value>,
) -> HydratedAppState {
    let mut source = MemoryDocumentSource::default();
    for (name, value) in documents {
        source.insert(name.clone(), value.clone());
    }
    HydratedAppState::from_source(&mut source)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn hydration_loads_every_document_and_falls_back_to_defaults() {
        let mut source = MemoryDocumentSource::new();
        source.insert(
            "ui",
            json!({"state": {"theme": "dark", "globalFontSize": 20}, "version": 9}),
        );
        source.insert(
            "feature",
            json!({"state": {"dislikeRules": "x@y", "searchHistory": ["q"]}, "version": 1}),
        );
        source.insert(
            "player",
            json!({"state": {"volume": 0.5, "playMode": "single", "quality": "flac"}, "version": 0}),
        );
        source.insert("user", json!({"state": {"favorites": []}, "version": 0}));
        let state = hydrate_from(&mut source);
        assert_eq!(state.ui.theme, "dark");
        assert_eq!(state.ui.global_font_size, 20.0);
        assert_eq!(state.feature.dislike_rules, "x@y");
        assert_eq!(
            state.player.play_mode,
            crate::model::player::PlayMode::Single
        );
        assert_eq!(state.player.quality, "flac");
        assert!(!state.player.volume.is_nan());
        assert_eq!(state.download, DownloadState::default());
        assert_eq!(state.auth, NeteaseAuthDocumentState::default());
        assert_eq!(state.local_music, LocalMusicState::default());
        assert!(state.lx_library.sources().is_empty());
        assert_eq!(state.source_switch, SourceSwitchSettings::default());
        assert!(state.document_errors.is_empty());
    }

    #[test]
    fn non_object_documents_are_reported_and_defaults_used() {
        let mut source = MemoryDocumentSource::new();
        source.insert("ui", json!("broken"));
        source.insert("player", json!([1, 2, 3]));
        let state = hydrate_from(&mut source);
        assert_eq!(state.ui, UiSettingsState::default());
        assert_eq!(state.player, PersistedPlayerState::default());
        assert_eq!(state.document_errors, vec!["ui", "player"]);
    }

    #[test]
    fn complete_document_set_is_read_and_untyped_documents_are_retained() {
        assert_eq!(
            HYDRATED_DOCUMENTS,
            crate::local_storage::PERSISTED_DOCUMENT_NAMES
        );
        let mut source = MemoryDocumentSource::new();
        source.insert("ui", json!({"state": {"theme": "dark"}}));
        source.insert("toggle-source", json!({"enabled": true}));
        source.insert("webdav", json!({"serverUrl": "https://backup.test"}));
        source.insert("cache-settings", json!({"maxSize": 10}));
        source.insert("audio-cache-settings", json!({"maxSize": 20}));
        source.insert("misc", json!({"firstRun": false}));
        source.insert("analytics", json!({"totalLaunches": 3}));

        let state = hydrate_from(&mut source);
        assert_eq!(state.document("toggle-source").unwrap()["enabled"], true);
        assert_eq!(
            state.document("webdav").unwrap()["serverUrl"],
            "https://backup.test"
        );
        assert!(state.document("webdav-config").is_none());
        assert_eq!(state.document("analytics").unwrap()["totalLaunches"], 3);
        assert!(state.document_errors.is_empty());
    }

    #[test]
    fn source_errors_are_reported_without_blocking_other_documents() {
        let mut source = MemoryDocumentSource::new();
        source.fail("ui", DocumentSourceError::Json("malformed".to_owned()));
        source.fail(
            "player",
            DocumentSourceError::Io("permission denied".to_owned()),
        );
        source.insert(
            "feature",
            json!({"state": {"dislikeRules": "artist@example"}, "version": 1}),
        );

        let state = hydrate_from(&mut source);
        assert_eq!(state.ui, UiSettingsState::default());
        assert_eq!(state.feature.dislike_rules, "artist@example");
        assert_eq!(state.document_errors.len(), 2);
        assert!(state.document_errors[0].starts_with("ui: JSON error: malformed"));
        assert!(state.document_errors[1].starts_with("player: I/O error: permission denied"));
    }

    #[test]
    fn legacy_migration_failure_is_reported_while_hydrating_valid_data() {
        struct RejectingWrites(crate::local_storage_web::MemoryKeyValueStorage);
        impl crate::local_storage_web::KeyValueStorage for RejectingWrites {
            fn get_item(&self, key: &str) -> Option<String> {
                self.0.get_item(key)
            }

            fn set_item(&mut self, _key: &str, _value: String) -> Result<(), String> {
                Err("quota exceeded".to_owned())
            }

            fn remove_item(&mut self, key: &str) -> Result<(), String> {
                self.0.remove_item(key)
            }

            fn keys(&self) -> Vec<String> {
                self.0.keys().into_iter().map(str::to_owned).collect()
            }
        }

        struct WebStorageSource {
            storage: crate::local_storage_web::WebStorage,
            diagnostics: Vec<String>,
        }

        impl DocumentSource for WebStorageSource {
            fn read_document(&mut self, name: &str) -> Result<Option<Value>, DocumentSourceError> {
                let read = self
                    .storage
                    .get_item_with_diagnostic(name)
                    .map_err(|error| DocumentSourceError::Storage(error.to_string()))?;
                if let Some(diagnostic) = read.migration_diagnostic {
                    self.diagnostics.push(diagnostic.to_string());
                }
                Ok(read.value)
            }

            fn take_diagnostics(&mut self) -> Vec<String> {
                std::mem::take(&mut self.diagnostics)
            }
        }

        let mut memory = crate::local_storage_web::MemoryKeyValueStorage::new();
        memory.insert("ui-storage", r#"{"state":{"theme":"dark"},"version":0}"#);
        let mut source = WebStorageSource {
            storage: crate::local_storage_web::WebStorage::from_storage(RejectingWrites(memory)),
            diagnostics: Vec::new(),
        };

        let state = hydrate_from(&mut source);
        assert_eq!(state.ui.theme, "dark");
        assert_eq!(state.document("ui").unwrap()["state"]["theme"], "dark");
        assert_eq!(source.storage.keys(), vec!["ui-storage".to_owned()]);
        assert_eq!(state.document_errors.len(), 1);
        assert!(state.document_errors[0].starts_with("ui: "));
        assert!(state.document_errors[0].contains("write current key"));
        assert!(state.document_errors[0].contains("quota exceeded"));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn successful_legacy_extraction_is_imported_and_marked_after_commit() {
        let root = std::env::temp_dir().join(format!(
            "sollin-hydrate-legacy-success-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let source = NativeDocumentSource::at_root(root.clone());
        let extraction = crate::ui::legacy_storage::LegacyStorageExtractor::extract_json(
            r#"{"localStorage":{"ui-storage":"{\"state\":{\"theme\":\"dark\"},\"version\":0}"}}"#,
        );
        assert!(!extraction.retry_marker.retry_required);
        assert_eq!(source.import_legacy_extraction(&extraction).unwrap(), 1);
        assert_eq!(source.store().legacy_migration_completed(), Some(true));
        assert_eq!(
            source.store().read("ui").unwrap().unwrap()["state"]["theme"],
            "dark"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn failed_legacy_extraction_is_not_marked_as_imported() {
        let root = std::env::temp_dir().join(format!(
            "sollin-hydrate-legacy-error-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let source = NativeDocumentSource::at_root(root.clone());
        let extraction = crate::ui::legacy_storage::LegacyStorageExtractor::extract_json("{bad");
        let result = source.import_legacy_extraction(&extraction);
        assert!(matches!(result, Err(LegacyImportError::Extraction(_))));
        assert_eq!(source.store().legacy_migration_completed(), None);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn hydrated_state_contains_all_store_domains() {
        let state = hydrate_from_documents(&std::collections::BTreeMap::new());
        assert_eq!(state.global_shortcuts, GlobalShortcutConfig::default());
        assert_eq!(state.window, PersistedWindowState::default());
        assert!(state.library.playlists.is_empty());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn native_source_reads_and_hydrates_from_disk() {
        let root = std::env::temp_dir().join(format!(
            "sollin-hydrate-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let source = NativeDocumentSource::at_root(root.clone());
        source
            .store()
            .write_immediate("ui", json!({"state": {"theme": "light"}, "version": 0}))
            .unwrap();
        let mut source = source;
        let state = hydrate_from(&mut source);
        assert_eq!(state.ui.theme, "light");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn native_source_reports_corrupt_json_instead_of_treating_it_as_missing() {
        let root = std::env::temp_dir().join(format!(
            "sollin-hydrate-corrupt-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(root.join("store")).unwrap();
        std::fs::write(root.join("store/ui.json"), b"{broken").unwrap();

        let mut source = NativeDocumentSource::at_root(root.clone());
        let state = hydrate_from(&mut source);
        assert_eq!(state.ui, UiSettingsState::default());
        assert_eq!(state.document_errors.len(), 1);
        assert!(state.document_errors[0].starts_with("ui: JSON error:"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
