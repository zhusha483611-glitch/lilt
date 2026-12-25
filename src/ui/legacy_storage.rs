//! Extraction contract for storage left by the Electron WebView.
//!
//! The Rust startup path cannot assume that the old WebView's localStorage or
//! IndexedDB is already available as a native document. A host-side bridge
//! reads the old origin and hands this module either a [`LegacyStorageReader`]
//! or a deterministic [`LegacyStorageExport`]. The extractor only reads and
//! normalizes the selected records; it never removes or rewrites the source.
//! A caller may therefore retry the exact same input after a failed store
//! import. Completion is intentionally not represented here: the caller may
//! mark migration complete only after its document store has durably committed
//! every returned document.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt::{Display, Formatter};

/// Legacy localStorage keys and their current persisted document names.
///
/// Keep this order stable. It is the same order used by the old migration
/// table and makes extracted payloads deterministic for callers and fixtures.
pub const LEGACY_DOCUMENT_KEYS: [(&str, &str); 11] = [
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

/// The localforage instance used by the old local-music store.
pub const LEGACY_LOCALFORAGE_DATABASE: &str = "Sollin";
pub const LEGACY_LOCALFORAGE_OBJECT_STORE: &str = "Sollin_local_music_store";
pub const LEGACY_LOCALFORAGE_KEY: &str = "local-music-storage";

/// Where a returned document came from. The source is diagnostic information;
/// it does not change the document name or persisted JSON shape.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub enum LegacyDocumentSource {
    LocalStorage {
        key: String,
    },
    IndexedDb {
        database: String,
        object_store: String,
        key: String,
    },
    Export,
}

/// A successfully decoded legacy document ready for the native store import.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LegacyDocumentPayload {
    pub doc_name: String,
    pub value: Value,
    pub source: LegacyDocumentSource,
}

/// The result of one extraction attempt.
///
/// `retry_marker.retry_required` only describes extraction errors. `false`
/// means every requested read and decode succeeded; it does **not** mean that
/// the native store has committed the documents. The caller must set its
/// completion marker only after that separate durable import succeeds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LegacyStorageExtraction {
    pub documents: Vec<LegacyDocumentPayload>,
    pub errors: Vec<LegacyStorageError>,
    pub retry_marker: LegacyRetryMarker,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct LegacyRetryMarker {
    pub retry_required: bool,
}

/// A read/decode error that remains visible to the startup caller.
///
/// `raw_payload` is retained for malformed JSON. For a backend read failure it
/// is `None`, because the backend did not return bytes to preserve.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegacyStorageError {
    pub source: LegacyDocumentSource,
    pub message: String,
    raw_payload: Option<String>,
}

impl LegacyStorageError {
    pub fn raw_payload(&self) -> Option<&str> {
        self.raw_payload.as_deref()
    }

    fn parse(source: LegacyDocumentSource, raw_payload: String, error: impl Display) -> Self {
        Self {
            source,
            message: format!("failed to decode legacy payload: {error}"),
            raw_payload: Some(raw_payload),
        }
    }

    fn read(source: LegacyDocumentSource, error: &LegacyStorageReadError) -> Self {
        Self {
            source,
            message: error.to_string(),
            raw_payload: None,
        }
    }

    fn export(raw_payload: String, error: impl Display) -> Self {
        Self {
            source: LegacyDocumentSource::Export,
            message: format!("failed to decode legacy export: {error}"),
            raw_payload: Some(raw_payload),
        }
    }
}

/// A backend failure while reading the old WebView profile.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegacyStorageReadError {
    message: String,
}

impl LegacyStorageReadError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    pub fn unavailable(message: impl Into<String>) -> Self {
        Self::new(message)
    }
}

impl Display for LegacyStorageReadError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for LegacyStorageReadError {}

/// Read-only bridge supplied by the native WebView/profile host.
///
/// Implementations must not remove records. Returning an error leaves the old
/// profile untouched and lets the caller retry on a later startup.
pub trait LegacyStorageReader {
    fn read_local_storage(&mut self, key: &str) -> Result<Option<String>, LegacyStorageReadError>;

    fn read_indexed_db(
        &mut self,
        database: &str,
        object_store: &str,
        key: &str,
    ) -> Result<Option<Value>, LegacyStorageReadError>;
}

/// Deterministic export shape used by fixtures and by a profile bridge that
/// serializes the old origin before handing it to Rust.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct LegacyStorageExport {
    #[serde(default)]
    pub origin: Option<String>,
    #[serde(default, rename = "localStorage")]
    pub local_storage: BTreeMap<String, String>,
    #[serde(default, rename = "indexedDb")]
    pub indexed_db: Vec<LegacyIndexedDbRecord>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct LegacyIndexedDbRecord {
    pub database: String,
    #[serde(rename = "objectStore")]
    pub object_store: String,
    pub key: String,
    pub value: Value,
}

impl LegacyStorageExport {
    pub fn from_json(raw: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(raw)
    }
}

/// Extract the known legacy documents from a bridge reader.
pub struct LegacyStorageExtractor;

impl LegacyStorageExtractor {
    pub fn extract(reader: &mut dyn LegacyStorageReader) -> LegacyStorageExtraction {
        let mut extraction = LegacyStorageExtraction::default();
        let mut local_music_loaded = false;

        for (doc_name, legacy_key) in LEGACY_DOCUMENT_KEYS {
            let source = LegacyDocumentSource::LocalStorage {
                key: legacy_key.to_owned(),
            };
            let raw = match reader.read_local_storage(legacy_key) {
                Ok(raw) => raw,
                Err(error) => {
                    extraction
                        .errors
                        .push(LegacyStorageError::read(source, &error));
                    continue;
                }
            };
            let Some(raw) = raw else {
                continue;
            };
            match decode_string_payload(doc_name, source, raw) {
                Ok(document) => {
                    local_music_loaded |= doc_name == "local-music";
                    extraction.documents.push(document);
                }
                Err(error) => extraction.errors.push(error),
            }
        }

        // The old TypeScript migration preferred localStorage and only opened
        // localforage when that record was absent or could not be decoded.
        if !local_music_loaded {
            let source = LegacyDocumentSource::IndexedDb {
                database: LEGACY_LOCALFORAGE_DATABASE.to_owned(),
                object_store: LEGACY_LOCALFORAGE_OBJECT_STORE.to_owned(),
                key: LEGACY_LOCALFORAGE_KEY.to_owned(),
            };
            match reader.read_indexed_db(
                LEGACY_LOCALFORAGE_DATABASE,
                LEGACY_LOCALFORAGE_OBJECT_STORE,
                LEGACY_LOCALFORAGE_KEY,
            ) {
                Ok(Some(value)) => match decode_value_payload("local-music", source, value) {
                    Ok(document) => extraction.documents.push(document),
                    Err(error) => extraction.errors.push(error),
                },
                Ok(None) => {}
                Err(error) => extraction
                    .errors
                    .push(LegacyStorageError::read(source, &error)),
            }
        }

        extraction.retry_marker.retry_required = !extraction.errors.is_empty();
        extraction
    }

    /// Extract directly from a deterministic profile/export artifact.
    pub fn extract_export(export: &LegacyStorageExport) -> LegacyStorageExtraction {
        Self::extract(&mut ExportReader { export })
    }

    /// Decode an export artifact while retaining the original bytes if parsing
    /// fails. This is the entry point for a file/IPC bridge that returns JSON.
    pub fn extract_json(raw: &str) -> LegacyStorageExtraction {
        match LegacyStorageExport::from_json(raw) {
            Ok(export) => Self::extract_export(&export),
            Err(error) => LegacyStorageExtraction {
                documents: Vec::new(),
                errors: vec![LegacyStorageError::export(raw.to_owned(), error)],
                retry_marker: LegacyRetryMarker {
                    retry_required: true,
                },
            },
        }
    }
}

fn decode_string_payload(
    doc_name: &str,
    source: LegacyDocumentSource,
    raw: String,
) -> Result<LegacyDocumentPayload, LegacyStorageError> {
    let value = serde_json::from_str::<Value>(&raw)
        .map_err(|error| LegacyStorageError::parse(source.clone(), raw.clone(), error))?;
    Ok(LegacyDocumentPayload {
        doc_name: doc_name.to_owned(),
        value: normalize_storage_value(value),
        source,
    })
}

fn decode_value_payload(
    doc_name: &str,
    source: LegacyDocumentSource,
    value: Value,
) -> Result<LegacyDocumentPayload, LegacyStorageError> {
    if let Value::String(raw) = value {
        return decode_string_payload(doc_name, source, raw);
    }
    Ok(LegacyDocumentPayload {
        doc_name: doc_name.to_owned(),
        value: normalize_storage_value(value),
        source,
    })
}

/// Match `persistentStorage.ts`'s parse/normalize behavior: preserve an
/// existing Zustand envelope and wrap raw values as `{state, version: 0}`.
fn normalize_storage_value(value: Value) -> Value {
    if value
        .as_object()
        .is_some_and(|object| object.contains_key("state"))
    {
        return value;
    }
    serde_json::json!({"state": value, "version": 0})
}

struct ExportReader<'a> {
    export: &'a LegacyStorageExport,
}

impl LegacyStorageReader for ExportReader<'_> {
    fn read_local_storage(&mut self, key: &str) -> Result<Option<String>, LegacyStorageReadError> {
        Ok(self.export.local_storage.get(key).cloned())
    }

    fn read_indexed_db(
        &mut self,
        database: &str,
        object_store: &str,
        key: &str,
    ) -> Result<Option<Value>, LegacyStorageReadError> {
        Ok(self
            .export
            .indexed_db
            .iter()
            .find(|record| {
                record.database == database
                    && record.object_store == object_store
                    && record.key == key
            })
            .map(|record| record.value.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::collections::BTreeMap;

    fn fixture(name: &str) -> String {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/legacy_storage")
            .join(format!("{name}.json"));
        std::fs::read_to_string(path).unwrap()
    }

    #[test]
    fn empty_export_is_a_successful_noop() {
        let export = LegacyStorageExport::from_json(&fixture("empty")).unwrap();
        let extracted = LegacyStorageExtractor::extract_export(&export);

        assert!(extracted.documents.is_empty());
        assert!(extracted.errors.is_empty());
        assert!(!extracted.retry_marker.retry_required);
    }

    #[test]
    fn partial_export_emits_named_zustand_documents_in_stable_order() {
        let export = LegacyStorageExport::from_json(&fixture("partial")).unwrap();
        let extracted = LegacyStorageExtractor::extract_export(&export);

        assert_eq!(
            extracted
                .documents
                .iter()
                .map(|document| document.doc_name.as_str())
                .collect::<Vec<_>>(),
            ["ui", "feature", "local-music"]
        );
        assert_eq!(
            extracted.documents[0].value,
            json!({"state": {"theme": "dark"}, "version": 2})
        );
        assert_eq!(
            extracted.documents[2].source,
            LegacyDocumentSource::IndexedDb {
                database: "Sollin".to_owned(),
                object_store: "Sollin_local_music_store".to_owned(),
                key: "local-music-storage".to_owned(),
            }
        );
        assert!(extracted.errors.is_empty());
        assert!(!extracted.retry_marker.retry_required);
    }

    #[test]
    fn malformed_records_are_reported_without_discarding_valid_documents() {
        let export = LegacyStorageExport::from_json(&fixture("corrupt")).unwrap();
        let extracted = LegacyStorageExtractor::extract_export(&export);

        assert_eq!(
            extracted
                .documents
                .iter()
                .map(|document| document.doc_name.as_str())
                .collect::<Vec<_>>(),
            ["feature"]
        );
        assert_eq!(extracted.errors.len(), 2);
        assert!(
            extracted
                .errors
                .iter()
                .all(|error| error.raw_payload().is_some())
        );
        assert_eq!(
            export.local_storage.get("ui-storage").map(String::as_str),
            Some("{not-json")
        );
        assert!(extracted.retry_marker.retry_required);
    }

    #[test]
    fn local_storage_wins_when_both_backends_have_local_music() {
        let export = LegacyStorageExport::from_json(&fixture("precedence")).unwrap();
        let extracted = LegacyStorageExtractor::extract_export(&export);

        assert_eq!(extracted.documents.len(), 1);
        assert_eq!(
            extracted.documents[0].value["state"]["folders"],
            json!(["/preferred-local-storage"])
        );
        assert_eq!(
            extracted.documents[0].source,
            LegacyDocumentSource::LocalStorage {
                key: "local-music-storage".to_owned(),
            }
        );
    }

    #[test]
    fn failed_reader_keeps_successful_documents_visible_and_sets_retry_marker() {
        #[derive(Default)]
        struct Reader {
            local: BTreeMap<String, String>,
        }

        impl LegacyStorageReader for Reader {
            fn read_local_storage(
                &mut self,
                key: &str,
            ) -> Result<Option<String>, LegacyStorageReadError> {
                if key == "ui-storage" {
                    return Err(LegacyStorageReadError::unavailable("profile is locked"));
                }
                Ok(self.local.get(key).cloned())
            }

            fn read_indexed_db(
                &mut self,
                _database: &str,
                _object_store: &str,
                _key: &str,
            ) -> Result<Option<Value>, LegacyStorageReadError> {
                Err(LegacyStorageReadError::unavailable(
                    "IndexedDB is unavailable",
                ))
            }
        }

        let mut reader = Reader {
            local: BTreeMap::from([(
                "Sollin-feature-settings".to_owned(),
                "{\"state\":{\"dislikeRules\":\"kept\"},\"version\":0}".to_owned(),
            )]),
        };
        let extracted = LegacyStorageExtractor::extract(&mut reader);

        assert_eq!(extracted.documents.len(), 1);
        assert_eq!(extracted.documents[0].doc_name, "feature");
        assert_eq!(extracted.errors.len(), 2);
        assert_eq!(
            reader
                .local
                .get("Sollin-feature-settings")
                .map(String::as_str),
            Some("{\"state\":{\"dislikeRules\":\"kept\"},\"version\":0}")
        );
        assert!(extracted.retry_marker.retry_required);
    }

    #[test]
    fn export_parse_failure_is_visible_and_retryable() {
        let extracted = LegacyStorageExtractor::extract_json("{not-json");

        assert!(extracted.documents.is_empty());
        assert_eq!(extracted.errors.len(), 1);
        assert!(extracted.errors[0].raw_payload().is_some());
        assert!(extracted.retry_marker.retry_required);
    }
}
