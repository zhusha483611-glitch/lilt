//! Browser `localStorage` adapter for the Web build.
//!
//! Mirrors the web fallback of `src/services/persistentStorage.ts`:
//! - the Zustand envelope is `{ "state": ..., "version": ... }`;
//! - legacy keys are renamed to the current document name once and the legacy
//!   key is removed only after the rewrite succeeds;
//! - migration is idempotent and preserves the legacy payload on failure.
//!
//! The Electron native store (`~/.sollin/store`) and the one-time localforage
//! import belong to `local_storage.rs`; this module only owns the browser path.

use serde_json::Value;

/// Legacy localStorage keys → current document names, copied from
/// `LEGACY_LOCAL_STORAGE_KEYS`.
pub const LEGACY_LOCAL_STORAGE_KEYS: [(&str, &str); 11] = [
    ("ui", "ui-storage"),
    ("feature", "Sollin-feature-settings"),
    ("source-switch", "sollin.sourceSwitchSettings"),
    ("download", "download-storage"),
    ("auth", "sollin-auth"),
    ("player", "player-storage"),
    ("user", "Sollin-user-data"),
    ("local-music", "local-music-storage"),
    ("toggle-source", "sollin.toggleSource.v1"),
    ("cache-settings", "sollin-cache-settings-v1"),
    ("audio-cache-settings", "sollin-audio-cache-settings-v1"),
];

pub fn legacy_key_for(doc_name: &str) -> Option<&'static str> {
    LEGACY_LOCAL_STORAGE_KEYS
        .iter()
        .find_map(|(doc, legacy)| (*doc == doc_name).then_some(*legacy))
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WebStorageError {
    Unavailable,
    Serialize(String),
    WriteFailed(String),
}

impl std::fmt::Display for WebStorageError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable => formatter.write_str("browser localStorage is unavailable"),
            Self::Serialize(message) => {
                write!(formatter, "failed to serialize storage value: {message}")
            }
            Self::WriteFailed(message) => {
                write!(formatter, "failed to write storage value: {message}")
            }
        }
    }
}

impl std::error::Error for WebStorageError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MigrationOperation {
    WriteCurrentKey,
    RemoveLegacyKey,
}

impl std::fmt::Display for MigrationOperation {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::WriteCurrentKey => formatter.write_str("write current key"),
            Self::RemoveLegacyKey => formatter.write_str("remove legacy key"),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WebStorageMigrationDiagnostic {
    pub legacy_key: String,
    pub operation: MigrationOperation,
    pub error: WebStorageError,
}

impl std::fmt::Display for WebStorageMigrationDiagnostic {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "legacy key migration could not {} for {:?}: {}",
            self.operation, self.legacy_key, self.error
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WebStorageRead {
    pub value: Option<Value>,
    pub migration_diagnostic: Option<WebStorageMigrationDiagnostic>,
}

/// Minimal storage backend so tests and non-browser hosts can supply a map.
pub trait KeyValueStorage {
    fn get_item(&self, key: &str) -> Option<String>;
    fn set_item(&mut self, key: &str, value: String) -> Result<(), String>;
    fn remove_item(&mut self, key: &str) -> Result<(), String>;

    /// Return the keys currently visible to this backend.
    ///
    /// Browser `localStorage` exposes enumeration while small test/host
    /// adapters do not always need it.  The default keeps the read/write
    /// contract source-compatible for those adapters; persistent caches use
    /// an adapter that implements enumeration.
    fn keys(&self) -> Vec<String> {
        Vec::new()
    }
}

/// In-memory backend used by tests and as the fallback when no browser storage
/// is available.
#[derive(Clone, Debug, Default)]
pub struct MemoryKeyValueStorage {
    values: std::collections::BTreeMap<String, String>,
}

impl MemoryKeyValueStorage {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, key: impl Into<String>, value: impl Into<String>) {
        self.values.insert(key.into(), value.into());
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(String::as_str)
    }

    pub fn keys(&self) -> Vec<&str> {
        self.values.keys().map(String::as_str).collect()
    }
}

impl KeyValueStorage for MemoryKeyValueStorage {
    fn get_item(&self, key: &str) -> Option<String> {
        self.values.get(key).cloned()
    }

    fn set_item(&mut self, key: &str, value: String) -> Result<(), String> {
        self.values.insert(key.to_owned(), value);
        Ok(())
    }

    fn remove_item(&mut self, key: &str) -> Result<(), String> {
        self.values.remove(key);
        Ok(())
    }

    fn keys(&self) -> Vec<String> {
        self.values.keys().cloned().collect()
    }
}

/// Browser `localStorage` bridge.  It is only constructed on `wasm32`; on
/// native targets [`WebStorage::from_storage`] accepts any [`KeyValueStorage`].
pub struct WebStorage {
    backend: Box<dyn KeyValueStorage>,
}

impl WebStorage {
    pub fn from_storage(backend: impl KeyValueStorage + 'static) -> Self {
        Self {
            backend: Box::new(backend),
        }
    }

    /// The browser implementation.  Returns `None` when no `window` exists or
    /// the storage API throws (for example private-mode quota errors), which
    /// callers surface as [`WebStorageError::Unavailable`].
    #[cfg(target_arch = "wasm32")]
    pub fn browser() -> Option<Self> {
        let window = web_sys::window()?;
        let storage = window.local_storage().ok().flatten()?;
        Some(Self {
            backend: Box::new(BrowserLocalStorage { storage }),
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn browser() -> Option<Self> {
        None
    }

    fn get_raw(&self, key: &str) -> Option<String> {
        self.backend.get_item(key)
    }

    fn set_raw(&mut self, key: &str, value: String) -> Result<(), WebStorageError> {
        self.backend
            .set_item(key, value)
            .map_err(WebStorageError::WriteFailed)
    }

    fn remove_raw(&mut self, key: &str) -> Result<(), WebStorageError> {
        self.backend
            .remove_item(key)
            .map_err(WebStorageError::WriteFailed)
    }

    /// Enumerate keys for a storage-backed runtime adapter.
    pub fn keys(&self) -> Vec<String> {
        self.backend.keys()
    }

    /// Read a persisted Zustand envelope, preferring the current document name
    /// and migrating a legacy key when the new key is absent.
    ///
    /// The legacy key is removed only when the rewrite succeeds; a failed
    /// rewrite still returns the legacy payload so the app can keep running.
    /// This compatibility method leaves migration diagnostics to
    /// [`WebStorage::get_item_with_diagnostic`].
    pub fn get_item(&mut self, doc_name: &str) -> Result<Option<Value>, WebStorageError> {
        Ok(self.get_item_with_diagnostic(doc_name)?.value)
    }

    /// Read a Zustand envelope and report a failed legacy-key migration
    /// without discarding the valid legacy payload.
    pub fn get_item_with_diagnostic(
        &mut self,
        doc_name: &str,
    ) -> Result<WebStorageRead, WebStorageError> {
        if let Some(raw) = self.get_raw(doc_name) {
            return Ok(WebStorageRead {
                value: parse_storage_value(&raw)?,
                migration_diagnostic: None,
            });
        }
        let Some(legacy_key) = legacy_key_for(doc_name) else {
            return Ok(WebStorageRead {
                value: None,
                migration_diagnostic: None,
            });
        };
        let Some(raw) = self.get_raw(legacy_key) else {
            return Ok(WebStorageRead {
                value: None,
                migration_diagnostic: None,
            });
        };
        let parsed = parse_storage_value(&raw)?;
        let mut migration_diagnostic = None;
        if parsed.is_some() {
            if let Err(error) = self.set_raw(doc_name, raw) {
                migration_diagnostic = Some(WebStorageMigrationDiagnostic {
                    legacy_key: legacy_key.to_owned(),
                    operation: MigrationOperation::WriteCurrentKey,
                    error,
                });
            } else if let Err(error) = self.remove_raw(legacy_key) {
                migration_diagnostic = Some(WebStorageMigrationDiagnostic {
                    legacy_key: legacy_key.to_owned(),
                    operation: MigrationOperation::RemoveLegacyKey,
                    error,
                });
            }
        }
        Ok(WebStorageRead {
            value: parsed,
            migration_diagnostic,
        })
    }

    /// Write a value in the Zustand envelope shape `{ state, version }`.
    pub fn set_item(
        &mut self,
        doc_name: &str,
        state: &Value,
        version: u64,
    ) -> Result<(), WebStorageError> {
        let envelope = serde_json::json!({
            "state": state,
            "version": version,
        });
        let serialized = serde_json::to_string(&envelope)
            .map_err(|error| WebStorageError::Serialize(error.to_string()))?;
        self.set_raw(doc_name, serialized)
    }

    pub fn remove_item(&mut self, doc_name: &str) -> Result<(), WebStorageError> {
        self.remove_raw(doc_name)
    }

    /// Read a non-Zustand document (for example `sollin-analytics`), unwrapping
    /// an envelope when present.
    pub fn get_document(&mut self, doc_name: &str) -> Result<Option<Value>, WebStorageError> {
        let legacy_key = legacy_key_for(doc_name).unwrap_or(doc_name);
        let raw = self.get_raw(doc_name).or_else(|| self.get_raw(legacy_key));
        let Some(raw) = raw else {
            return Ok(None);
        };
        let parsed: Value = serde_json::from_str(&raw)
            .map_err(|error| WebStorageError::Serialize(error.to_string()))?;
        Ok(Some(unwrap_state(parsed)))
    }

    /// Write a non-Zustand document under the legacy/current key used by the
    /// old `writeAppDoc` fallback.
    pub fn write_document(&mut self, doc_name: &str, value: &Value) -> Result<(), WebStorageError> {
        let legacy_key = legacy_key_for(doc_name).unwrap_or(doc_name);
        let serialized = serde_json::to_string(value)
            .map_err(|error| WebStorageError::Serialize(error.to_string()))?;
        self.set_raw(legacy_key, serialized)
    }
}

fn parse_storage_value(raw: &str) -> Result<Option<Value>, WebStorageError> {
    let parsed: Value =
        serde_json::from_str(raw).map_err(|error| WebStorageError::Serialize(error.to_string()))?;
    if parsed.is_object() && parsed.get("state").is_some() {
        return Ok(Some(parsed));
    }
    Ok(Some(serde_json::json!({
        "state": parsed,
        "version": 0,
    })))
}

fn unwrap_state(value: Value) -> Value {
    if value.is_object() && value.get("state").is_some() {
        value.get("state").cloned().unwrap_or(Value::Null)
    } else {
        value
    }
}

#[cfg(target_arch = "wasm32")]
struct BrowserLocalStorage {
    storage: web_sys::Storage,
}

#[cfg(target_arch = "wasm32")]
impl KeyValueStorage for BrowserLocalStorage {
    fn get_item(&self, key: &str) -> Option<String> {
        self.storage.get_item(key).ok().flatten()
    }

    fn set_item(&mut self, key: &str, value: String) -> Result<(), String> {
        self.storage
            .set_item(key, &value)
            .map_err(|error| format!("{error:?}"))
    }

    fn remove_item(&mut self, key: &str) -> Result<(), String> {
        self.storage
            .remove_item(key)
            .map_err(|error| format!("{error:?}"))
    }

    fn keys(&self) -> Vec<String> {
        let length = self.storage.length().unwrap_or(0);
        (0..length)
            .filter_map(|index| self.storage.key(index).ok().flatten())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn storage_with(entries: &[(&str, &str)]) -> WebStorage {
        let mut memory = MemoryKeyValueStorage::new();
        for (key, value) in entries {
            memory.insert(*key, *value);
        }
        WebStorage::from_storage(memory)
    }

    #[test]
    fn legacy_key_table_matches_the_legacy_service() {
        assert_eq!(legacy_key_for("ui"), Some("ui-storage"));
        assert_eq!(legacy_key_for("feature"), Some("Sollin-feature-settings"));
        assert_eq!(
            legacy_key_for("source-switch"),
            Some("sollin.sourceSwitchSettings")
        );
        assert_eq!(legacy_key_for("user"), Some("Sollin-user-data"));
        assert_eq!(legacy_key_for("unknown"), None);
    }

    #[test]
    fn get_item_migrates_legacy_key_once_and_removes_it() {
        let payload = r#"{"state":{"theme":"dark"},"version":2}"#;
        let mut storage = storage_with(&[("ui-storage", payload)]);
        let read = storage.get_item_with_diagnostic("ui").unwrap();
        assert!(read.migration_diagnostic.is_none());
        let value = read.value.unwrap();
        assert_eq!(value["state"]["theme"], "dark");
        assert_eq!(value["version"], 2);

        let memory_stored = storage.get_raw("ui").unwrap();
        assert!(memory_stored.contains("dark"));
        assert!(storage.get_raw("ui-storage").is_none());

        // Idempotent: a second read reads the current key directly.
        let again = storage.get_item("ui").unwrap().unwrap();
        assert_eq!(again, value);
    }

    #[test]
    fn get_item_prefers_current_key_over_legacy() {
        let mut storage = storage_with(&[
            ("ui", r#"{"state":{"theme":"light"},"version":1}"#),
            ("ui-storage", r#"{"state":{"theme":"dark"},"version":1}"#),
        ]);
        let value = storage.get_item("ui").unwrap().unwrap();
        assert_eq!(value["state"]["theme"], "light");
        assert!(storage.get_raw("ui-storage").is_some());
    }

    #[test]
    fn raw_non_envelope_payload_is_wrapped_as_version_zero_state() {
        let mut storage = storage_with(&[("download-storage", r#"{"directory":"/tmp"}"#)]);
        let value = storage.get_item("download").unwrap().unwrap();
        assert_eq!(value["state"]["directory"], "/tmp");
        assert_eq!(value["version"], 0);
    }

    #[test]
    fn corrupt_legacy_payload_fails_without_removing_the_legacy_key() {
        let mut storage = storage_with(&[("Sollin-user-data", "not json")]);
        let error = storage.get_item("user").unwrap_err();
        assert!(matches!(error, WebStorageError::Serialize(_)));
        assert!(storage.get_raw("Sollin-user-data").is_some());
        assert!(storage.get_raw("user").is_none());
    }

    #[test]
    fn failed_rewrite_keeps_legacy_key_returns_value_and_reports_diagnostic() {
        struct RejectingWrites(MemoryKeyValueStorage);
        impl KeyValueStorage for RejectingWrites {
            fn get_item(&self, key: &str) -> Option<String> {
                self.0.get_item(key)
            }
            fn set_item(&mut self, _key: &str, _value: String) -> Result<(), String> {
                Err("quota exceeded".to_owned())
            }
            fn remove_item(&mut self, key: &str) -> Result<(), String> {
                self.0.remove_item(key)
            }
        }
        let mut memory = MemoryKeyValueStorage::new();
        memory.insert("player-storage", r#"{"state":{"volume":0.5},"version":1}"#);
        let mut storage = WebStorage::from_storage(RejectingWrites(memory));
        let read = storage.get_item_with_diagnostic("player").unwrap();
        let value = read.value.unwrap();
        assert_eq!(value["state"]["volume"], 0.5);
        assert!(storage.backend.get_item("player-storage").is_some());
        let diagnostic = read.migration_diagnostic.unwrap();
        assert_eq!(diagnostic.legacy_key, "player-storage");
        assert_eq!(diagnostic.operation, MigrationOperation::WriteCurrentKey);
        assert!(diagnostic.error.to_string().contains("quota exceeded"));
    }

    #[test]
    fn failed_legacy_removal_returns_value_and_reports_diagnostic() {
        struct RejectingRemoves(MemoryKeyValueStorage);
        impl KeyValueStorage for RejectingRemoves {
            fn get_item(&self, key: &str) -> Option<String> {
                self.0.get_item(key)
            }
            fn set_item(&mut self, key: &str, value: String) -> Result<(), String> {
                self.0.set_item(key, value)
            }
            fn remove_item(&mut self, _key: &str) -> Result<(), String> {
                Err("removal denied".to_owned())
            }
        }
        let mut memory = MemoryKeyValueStorage::new();
        memory.insert("player-storage", r#"{"state":{"volume":0.5},"version":1}"#);
        let mut storage = WebStorage::from_storage(RejectingRemoves(memory));

        let read = storage.get_item_with_diagnostic("player").unwrap();
        assert_eq!(read.value.unwrap()["state"]["volume"], 0.5);
        assert!(storage.get_raw("player").unwrap().contains("0.5"));
        assert!(storage.backend.get_item("player-storage").is_some());
        let diagnostic = read.migration_diagnostic.unwrap();
        assert_eq!(diagnostic.operation, MigrationOperation::RemoveLegacyKey);
        assert!(diagnostic.error.to_string().contains("removal denied"));
    }

    #[test]
    fn set_item_writes_zustand_envelope_and_remove_clears_it() {
        let mut storage = storage_with(&[]);
        storage
            .set_item("feature", &serde_json::json!({"dislikeRules": "a"}), 1)
            .unwrap();
        let raw: Value = serde_json::from_str(&storage.get_raw("feature").unwrap()).unwrap();
        assert_eq!(raw["state"]["dislikeRules"], "a");
        assert_eq!(raw["version"], 1);
        storage.remove_item("feature").unwrap();
        assert!(storage.get_item("feature").unwrap().is_none());
    }

    #[test]
    fn document_helpers_unwrap_state_and_write_under_legacy_key() {
        let mut storage = storage_with(&[(
            "sollin-analytics",
            r#"{"state":{"totalLaunches":3},"version":1}"#,
        )]);
        assert_eq!(
            storage.get_document("sollin-analytics").unwrap().unwrap()["totalLaunches"],
            3
        );
        storage
            .write_document("sollin-device-id", &Value::String("device_1".into()))
            .unwrap();
        assert!(storage.get_raw("sollin-device-id").is_some());
        assert_eq!(
            storage.get_document("sollin-device-id").unwrap().unwrap(),
            Value::String("device_1".into())
        );
    }
}
