use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::{Display, Formatter};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_TEMP_FILE: AtomicU64 = AtomicU64::new(0);
const DOC_NAME_MAX_LENGTH: usize = 64;
pub const LEGACY_MIGRATION_MARKER: &str = "legacy-storage-migration-v1";

/// Persisted application documents owned by the native storage facade.
///
/// The names intentionally match the Rust hydration and TypeScript persist
/// contracts.  Documents which are only used by a service (for example
/// `sollin-analytics`) remain valid through the same generic API, even when
/// they are not part of this startup set.
pub const PERSISTED_DOCUMENT_NAMES: [&str; 17] = [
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

pub const SERVICE_DOCUMENT_NAMES: [&str; 2] = ["webdav-config", "sollin-analytics"];

pub const WEBDAV_DOCUMENT_NAME: &str = "webdav-config";
pub const ANALYTICS_DOCUMENT_NAME: &str = "sollin-analytics";

pub fn is_persisted_document_name(name: &str) -> bool {
    PERSISTED_DOCUMENT_NAMES.contains(&name) || SERVICE_DOCUMENT_NAMES.contains(&name)
}

#[derive(Debug)]
pub enum StoreError {
    InvalidName,
    Io(std::io::Error),
    Json(serde_json::Error),
}

impl Display for StoreError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidName => formatter.write_str("invalid name"),
            Self::Io(error) => Display::fmt(error, formatter),
            Self::Json(error) => Display::fmt(error, formatter),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<std::io::Error> for StoreError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for StoreError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

pub struct JsonDocumentStore {
    root: PathBuf,
    memory_cache: std::cell::RefCell<HashMap<String, Value>>,
    pending_writes: std::cell::RefCell<HashMap<String, Value>>,
    pending_deletes: std::cell::RefCell<HashSet<String>>,
    failed_writes: std::cell::RefCell<HashSet<String>>,
}

pub fn sollin_home(home_directory: impl AsRef<Path>) -> PathBuf {
    home_directory.as_ref().join(".sollin")
}

impl JsonDocumentStore {
    pub fn new(root: impl AsRef<Path>) -> Self {
        Self {
            root: root.as_ref().to_path_buf(),
            memory_cache: std::cell::RefCell::new(HashMap::new()),
            pending_writes: std::cell::RefCell::new(HashMap::new()),
            pending_deletes: std::cell::RefCell::new(HashSet::new()),
            failed_writes: std::cell::RefCell::new(HashSet::new()),
        }
    }

    pub fn read(&self, name: &str) -> Result<Option<Value>, StoreError> {
        if !is_valid_doc_name(name) {
            return Ok(None);
        }

        // A pending write is visible to the running app before its debounced
        // flush.  Once a disk attempt fails, however, keep exposing the last
        // successful value while retaining the attempted value for retry.
        if self.failed_writes.borrow().contains(name) {
            return self.read_successful(name);
        }
        if let Some(value) = self.pending_writes.borrow().get(name) {
            return Ok(Some(value.clone()));
        }
        if let Some(value) = self.memory_cache.borrow().get(name) {
            return Ok(Some(value.clone()));
        }

        self.read_committed(name)
    }

    /// Read only the last successfully persisted value, ignoring a pending
    /// write.  This is useful to callers which need to report that a write has
    /// not yet been durable without losing the new value from the retry queue.
    pub fn read_successful(&self, name: &str) -> Result<Option<Value>, StoreError> {
        if !is_valid_doc_name(name) {
            return Ok(None);
        }
        if let Some(value) = self.memory_cache.borrow().get(name) {
            return Ok(Some(value.clone()));
        }
        self.read_committed(name)
    }

    /// Return the most recent value waiting for a flush, if any.
    pub fn pending(&self, name: &str) -> Option<Value> {
        self.pending_writes.borrow().get(name).cloned()
    }

    /// Return whether a failed delete is waiting for a retry.
    pub fn pending_delete(&self, name: &str) -> bool {
        self.pending_deletes.borrow().contains(name)
    }

    fn read_committed(&self, name: &str) -> Result<Option<Value>, StoreError> {
        let file_path = self.doc_path(name);
        let raw = match fs::read(&file_path) {
            Ok(bytes) => serde_json::from_slice::<Value>(&bytes)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(StoreError::Io(error)),
        };
        let normalized = normalize_stored_document(raw);
        if normalized.needs_rewrite {
            self.write_json_file(name, &normalized.canonical)?;
            self.memory_cache
                .borrow_mut()
                .insert(name.to_owned(), normalized.value.clone());
        } else {
            self.memory_cache
                .borrow_mut()
                .insert(name.to_owned(), normalized.value.clone());
        }
        Ok(Some(normalized.value))
    }

    pub fn write(&self, name: &str, value: Value) -> Result<(), StoreError> {
        if !is_valid_doc_name(name) {
            return Err(StoreError::InvalidName);
        }

        if !self.memory_cache.borrow().contains_key(name)
            && !self.pending_writes.borrow().contains_key(name)
        {
            let _ = self.read_committed(name);
        }
        self.pending_deletes.borrow_mut().remove(name);
        self.failed_writes.borrow_mut().remove(name);
        self.pending_writes
            .borrow_mut()
            .insert(name.to_owned(), value);
        Ok(())
    }

    /// Serialize and queue a typed document for the next flush.
    pub fn write_typed<T: Serialize>(&self, name: &str, value: &T) -> Result<(), StoreError> {
        self.write(name, serde_json::to_value(value)?)
    }

    /// Alias used by application services that call persisted values
    /// “documents” rather than “typed documents”.
    pub fn write_document<T: Serialize>(&self, name: &str, value: &T) -> Result<(), StoreError> {
        self.write_typed(name, value)
    }

    /// Deserialize a persisted document.  The value is still normalized by
    /// [`read`], so both Zustand envelopes and raw legacy states are returned
    /// exactly as the storage facade exposes them.
    pub fn read_typed<T: DeserializeOwned>(&self, name: &str) -> Result<Option<T>, StoreError> {
        self.read(name)?
            .map(serde_json::from_value)
            .transpose()
            .map_err(StoreError::Json)
    }

    pub fn read_document<T: DeserializeOwned>(&self, name: &str) -> Result<Option<T>, StoreError> {
        self.read_typed(name)
    }

    pub fn write_immediate(&self, name: &str, value: Value) -> Result<(), StoreError> {
        if !is_valid_doc_name(name) {
            return Err(StoreError::InvalidName);
        }

        if !self.memory_cache.borrow().contains_key(name)
            && !self.pending_writes.borrow().contains_key(name)
        {
            let _ = self.read_committed(name);
        }
        self.pending_deletes.borrow_mut().remove(name);
        if let Err(error) = self.write_canonical(name, &value) {
            // Keep the attempted value available for the next flush.  The
            // memory cache is deliberately not changed until the write has
            // succeeded, so callers can still inspect the durable value.
            self.pending_writes
                .borrow_mut()
                .insert(name.to_owned(), value);
            self.failed_writes.borrow_mut().insert(name.to_owned());
            return Err(error);
        }
        self.pending_writes.borrow_mut().remove(name);
        self.failed_writes.borrow_mut().remove(name);
        self.memory_cache
            .borrow_mut()
            .insert(name.to_owned(), value);
        Ok(())
    }

    pub fn write_typed_immediate<T: Serialize>(
        &self,
        name: &str,
        value: &T,
    ) -> Result<(), StoreError> {
        self.write_immediate(name, serde_json::to_value(value)?)
    }

    pub fn remove(&self, name: &str) -> Result<(), StoreError> {
        if !is_valid_doc_name(name) {
            return Ok(());
        }

        if !self.memory_cache.borrow().contains_key(name)
            && !self.pending_writes.borrow().contains_key(name)
        {
            let _ = self.read_committed(name);
        }
        self.pending_writes.borrow_mut().remove(name);
        self.failed_writes.borrow_mut().remove(name);
        match fs::remove_file(self.doc_path(name)) {
            Ok(()) => {
                self.memory_cache.borrow_mut().remove(name);
                self.pending_deletes.borrow_mut().remove(name);
                Ok(())
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                self.memory_cache.borrow_mut().remove(name);
                self.pending_deletes.borrow_mut().remove(name);
                Ok(())
            }
            Err(error) => {
                self.pending_deletes.borrow_mut().insert(name.to_owned());
                Err(StoreError::Io(error))
            }
        }
    }

    pub fn remove_document(&self, name: &str) -> Result<(), StoreError> {
        self.remove(name)
    }

    pub fn delete_document(&self, name: &str) -> Result<(), StoreError> {
        self.remove(name)
    }

    pub fn read_many<I, S>(&self, names: I) -> Result<HashMap<String, Option<Value>>, StoreError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut documents = HashMap::new();
        for name in names {
            let name = name.as_ref();
            if !is_valid_doc_name(name) {
                documents.insert(name.to_owned(), None);
                continue;
            }
            documents.insert(name.to_owned(), self.read(name)?);
        }
        Ok(documents)
    }

    pub fn flush(&self) -> Result<(), StoreError> {
        let mut first_error = None;

        let pending_writes = self
            .pending_writes
            .borrow()
            .iter()
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect::<Vec<_>>();
        for (name, value) in pending_writes {
            match self.write_canonical(&name, &value) {
                Ok(()) => {
                    self.pending_writes.borrow_mut().remove(&name);
                    self.failed_writes.borrow_mut().remove(&name);
                    self.memory_cache.borrow_mut().insert(name, value);
                }
                Err(error) => {
                    self.failed_writes.borrow_mut().insert(name);
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                }
            }
        }

        let pending_deletes = self
            .pending_deletes
            .borrow()
            .iter()
            .cloned()
            .collect::<Vec<_>>();
        for name in pending_deletes {
            match fs::remove_file(self.doc_path(&name)) {
                Ok(()) => {
                    self.pending_deletes.borrow_mut().remove(&name);
                    self.memory_cache.borrow_mut().remove(&name);
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    self.pending_deletes.borrow_mut().remove(&name);
                    self.memory_cache.borrow_mut().remove(&name);
                }
                Err(error) => {
                    if first_error.is_none() {
                        first_error = Some(StoreError::Io(error));
                    }
                }
            }
        }

        first_error.map_or(Ok(()), Err)
    }

    pub fn flush_all(&self) -> Result<(), StoreError> {
        self.flush()
    }

    /// Flush a single queued document and retain it in the retry queue when
    /// the write fails.
    pub fn flush_document(&self, name: &str) -> Result<(), StoreError> {
        if !is_valid_doc_name(name) {
            return Err(StoreError::InvalidName);
        }
        if let Some(value) = self.pending_writes.borrow().get(name).cloned() {
            if let Err(error) = self.write_canonical(name, &value) {
                self.failed_writes.borrow_mut().insert(name.to_owned());
                return Err(error);
            }
            self.pending_writes.borrow_mut().remove(name);
            self.failed_writes.borrow_mut().remove(name);
            self.memory_cache
                .borrow_mut()
                .insert(name.to_owned(), value);
        }
        if self.pending_deletes.borrow().contains(name) {
            match fs::remove_file(self.doc_path(name)) {
                Ok(()) => {
                    self.pending_deletes.borrow_mut().remove(name);
                    self.memory_cache.borrow_mut().remove(name);
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    self.pending_deletes.borrow_mut().remove(name);
                    self.memory_cache.borrow_mut().remove(name);
                }
                Err(error) => return Err(StoreError::Io(error)),
            }
        }
        Ok(())
    }

    pub fn flush_typed(&self, name: &str) -> Result<(), StoreError> {
        self.flush_document(name)
    }

    /// Imports documents extracted from the pre-Rust WebView storage.
    ///
    /// The source storage is owned by the caller and is deliberately left
    /// untouched. The completion marker is written only after every document
    /// has been persisted successfully, so a failed import can be retried on
    /// the next startup.
    pub fn import_legacy_documents(
        &self,
        documents: &[(String, Value)],
    ) -> Result<usize, StoreError> {
        if self.legacy_migration_completed() == Some(true) {
            return Ok(0);
        }

        for (name, _) in documents {
            if !is_valid_doc_name(name) {
                return Err(StoreError::InvalidName);
            }
        }

        let mut transaction = self.begin_transaction();
        for (name, value) in documents {
            transaction.stage_write(name, value.clone())?;
        }
        transaction.stage_write(LEGACY_MIGRATION_MARKER, Value::Bool(true))?;
        transaction.commit()?;
        Ok(documents.len())
    }

    pub fn legacy_migration_completed(&self) -> Option<bool> {
        self.read_successful(LEGACY_MIGRATION_MARKER)
            .ok()
            .flatten()
            .and_then(|value| value.as_bool())
    }

    /// Start an in-memory transaction over one or more documents.  Nothing is
    /// visible on disk until [`DocumentTransaction::commit`] succeeds.
    pub fn begin_transaction(&self) -> DocumentTransaction<'_> {
        DocumentTransaction {
            store: self,
            writes: BTreeMap::new(),
            deletes: BTreeSet::new(),
            closed: false,
        }
    }

    /// Readable alias for callers that prefer the shorter transaction name.
    pub fn transaction(&self) -> DocumentTransaction<'_> {
        self.begin_transaction()
    }

    fn doc_path(&self, name: &str) -> PathBuf {
        self.root.join("store").join(format!("{name}.json"))
    }

    fn write_canonical(&self, name: &str, value: &Value) -> Result<(), StoreError> {
        let normalized = normalize_written_document(value.clone());
        self.write_json_file(name, &normalized)
    }

    fn write_json_file(&self, name: &str, value: &Value) -> Result<(), StoreError> {
        let temporary_path = self.prepare_json_file(name, value)?;
        let path = self.doc_path(name);
        if let Err(error) = replace_file(&temporary_path, &path) {
            let _ = fs::remove_file(&temporary_path);
            return Err(StoreError::Io(error));
        }
        Ok(())
    }

    fn prepare_json_file(&self, name: &str, value: &Value) -> Result<PathBuf, StoreError> {
        let path = self.doc_path(name);
        let parent = path.parent().expect("document path always has a parent");
        fs::create_dir_all(parent)?;

        let content = format!("{}\n", serde_json::to_string_pretty(value)?);
        let temporary_path = parent.join(format!(
            ".{name}.{}.{}.tmp",
            std::process::id(),
            NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
        ));
        if let Err(error) = fs::write(&temporary_path, content) {
            let _ = fs::remove_file(&temporary_path);
            return Err(StoreError::Io(error));
        }
        Ok(temporary_path)
    }
}

/// A staged set of document writes/deletes.  The transaction keeps its
/// entries after a failed commit so the caller can repair the underlying I/O
/// problem and retry without rebuilding the restore payload.
pub struct DocumentTransaction<'a> {
    store: &'a JsonDocumentStore,
    writes: BTreeMap<String, Value>,
    deletes: BTreeSet<String>,
    closed: bool,
}

/// Backwards-compatible name for the storage transaction facade.
pub type StorageTransaction<'a> = DocumentTransaction<'a>;

impl DocumentTransaction<'_> {
    pub fn stage_write(&mut self, name: &str, value: Value) -> Result<(), StoreError> {
        if !is_valid_doc_name(name) {
            return Err(StoreError::InvalidName);
        }
        if self.closed {
            return Ok(());
        }
        self.deletes.remove(name);
        self.writes.insert(name.to_owned(), value);
        Ok(())
    }

    pub fn stage_write_typed<T: Serialize>(
        &mut self,
        name: &str,
        value: &T,
    ) -> Result<(), StoreError> {
        self.stage_write(name, serde_json::to_value(value)?)
    }

    pub fn write(&mut self, name: &str, value: Value) -> Result<(), StoreError> {
        self.stage_write(name, value)
    }

    pub fn stage_document<T: Serialize>(
        &mut self,
        name: &str,
        value: &T,
    ) -> Result<(), StoreError> {
        self.stage_write_typed(name, value)
    }

    pub fn stage_delete(&mut self, name: &str) -> Result<(), StoreError> {
        if !is_valid_doc_name(name) {
            return Err(StoreError::InvalidName);
        }
        if self.closed {
            return Ok(());
        }
        self.writes.remove(name);
        self.deletes.insert(name.to_owned());
        Ok(())
    }

    pub fn remove(&mut self, name: &str) -> Result<(), StoreError> {
        self.stage_delete(name)
    }

    pub fn delete(&mut self, name: &str) -> Result<(), StoreError> {
        self.stage_delete(name)
    }

    pub fn is_pending(&self) -> bool {
        !self.closed && (!self.writes.is_empty() || !self.deletes.is_empty())
    }

    /// Persist every staged operation.  A failed operation restores all files
    /// changed earlier in this commit and leaves this transaction pending.
    pub fn commit(&mut self) -> Result<(), StoreError> {
        if self.closed {
            return Ok(());
        }
        if self.writes.is_empty() && self.deletes.is_empty() {
            self.closed = true;
            return Ok(());
        }

        let names = self
            .writes
            .keys()
            .chain(self.deletes.iter())
            .cloned()
            .collect::<BTreeSet<_>>();
        let mut snapshots = BTreeMap::new();
        for name in &names {
            snapshots.insert(name.clone(), snapshot_path(&self.store.doc_path(name))?);
        }

        let mut temporary_files = Vec::new();
        for (name, value) in &self.writes {
            match self
                .store
                .prepare_json_file(name, &normalize_written_document(value.clone()))
            {
                Ok(path) => temporary_files.push((name.clone(), path)),
                Err(error) => {
                    for (_, path) in temporary_files {
                        let _ = fs::remove_file(path);
                    }
                    return Err(error);
                }
            }
        }

        let mut changed = Vec::new();
        let commit_result = (|| {
            for (name, temporary_path) in &temporary_files {
                if let Err(error) = replace_file(temporary_path, &self.store.doc_path(name)) {
                    return Err(StoreError::Io(error));
                }
                changed.push(name.clone());
            }
            for name in &self.deletes {
                match fs::remove_file(self.store.doc_path(name)) {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(StoreError::Io(error)),
                }
                changed.push(name.clone());
            }
            Ok(())
        })();

        if let Err(error) = commit_result {
            for (_, path) in temporary_files {
                let _ = fs::remove_file(path);
            }
            // A failed rename may have consumed the temporary file and may
            // have changed the destination before returning an error. Restore
            // every staged name, including entries whose rename was attempted
            // but not recorded in `changed`.
            for name in &names {
                if let Some(snapshot) = snapshots.get(name) {
                    let _ = restore_snapshot(&self.store.doc_path(name), snapshot);
                }
            }
            for name in changed.into_iter().rev() {
                if let Some(snapshot) = snapshots.get(&name) {
                    let _ = restore_snapshot(&self.store.doc_path(&name), snapshot);
                }
            }
            return Err(error);
        }

        for name in self.writes.keys() {
            if let Some(value) = self.writes.get(name) {
                self.store
                    .memory_cache
                    .borrow_mut()
                    .insert(name.clone(), value.clone());
            }
            self.store.pending_writes.borrow_mut().remove(name);
            self.store.failed_writes.borrow_mut().remove(name);
            self.store.pending_deletes.borrow_mut().remove(name);
        }
        for name in &self.deletes {
            self.store.memory_cache.borrow_mut().remove(name);
            self.store.pending_writes.borrow_mut().remove(name);
            self.store.failed_writes.borrow_mut().remove(name);
            self.store.pending_deletes.borrow_mut().remove(name);
        }
        self.writes.clear();
        self.deletes.clear();
        self.closed = true;
        Ok(())
    }

    /// Drop all staged operations.  Since staging is memory-only this never
    /// touches an existing document or the store's pending retry queue.
    pub fn rollback(&mut self) {
        self.writes.clear();
        self.deletes.clear();
        self.closed = true;
    }
}

/// Replace a document with a prepared temporary file.  Unix `rename` already
/// atomically replaces an existing file.  Windows refuses that operation when
/// the destination exists, so the Windows path moves the old file to a unique
/// sibling first, installs the temporary file, and restores the old file if
/// installation fails.  A directory destination is never moved or removed.
#[cfg(not(windows))]
fn replace_file(temporary_path: &Path, destination: &Path) -> Result<(), std::io::Error> {
    fs::rename(temporary_path, destination)
}

#[cfg(windows)]
fn replace_file(temporary_path: &Path, destination: &Path) -> Result<(), std::io::Error> {
    match fs::rename(temporary_path, destination) {
        Ok(()) => return Ok(()),
        Err(first_error) => {
            if !temporary_path.is_file() || !destination.is_file() {
                return Err(first_error);
            }
        }
    }

    let parent = destination.parent().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "document path has no parent",
        )
    })?;
    let file_name = destination
        .file_name()
        .map(|name| name.to_string_lossy())
        .unwrap_or_else(|| std::borrow::Cow::Borrowed("document"));
    let backup_path = parent.join(format!(
        ".{file_name}.{}.{}.bak",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));

    // Keep the destination untouched if moving it aside is denied.  The
    // temporary file remains available for a caller retry.
    fs::rename(destination, &backup_path)?;
    match fs::rename(temporary_path, destination) {
        Ok(()) => {
            let _ = fs::remove_file(backup_path);
            Ok(())
        }
        Err(error) => {
            // The destination should be absent after a failed rename, but
            // remove only a regular file if a platform leaves a partial one.
            if destination.is_file() {
                let _ = fs::remove_file(destination);
            }
            match fs::rename(&backup_path, destination) {
                Ok(()) => Err(error),
                Err(restore_error) => Err(std::io::Error::new(
                    restore_error.kind(),
                    format!(
                        "document replacement failed ({error}); restoring previous value failed: {restore_error}"
                    ),
                )),
            }
        }
    }
}

enum PathSnapshot {
    Missing,
    File(Vec<u8>),
    Other,
}

fn snapshot_path(path: &Path) -> Result<PathSnapshot, StoreError> {
    match fs::read(path) {
        Ok(bytes) => Ok(PathSnapshot::File(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(PathSnapshot::Missing),
        Err(_)
            if fs::metadata(path)
                .map(|metadata| metadata.is_dir())
                .unwrap_or(false) =>
        {
            Ok(PathSnapshot::Other)
        }
        Err(error) => Err(StoreError::Io(error)),
    }
}

fn restore_snapshot(path: &Path, snapshot: &PathSnapshot) -> Result<(), StoreError> {
    match snapshot {
        PathSnapshot::Missing => match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(StoreError::Io(error)),
        },
        PathSnapshot::File(bytes) => {
            let parent = path.parent().ok_or_else(|| {
                StoreError::Io(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "document path has no parent",
                ))
            })?;
            fs::create_dir_all(parent)?;
            let temporary_path = parent.join(format!(
                ".restore.{}.{}.tmp",
                std::process::id(),
                NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
            ));
            fs::write(&temporary_path, bytes)?;
            replace_file(&temporary_path, path).map_err(StoreError::Io)?;
            Ok(())
        }
        PathSnapshot::Other => Ok(()),
    }
}

fn is_valid_doc_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= DOC_NAME_MAX_LENGTH
        && name.as_bytes()[0].is_ascii_alphanumeric()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

struct NormalizedDocument {
    value: Value,
    canonical: Value,
    needs_rewrite: bool,
}

fn normalize_stored_document(raw: Value) -> NormalizedDocument {
    let value = match raw.as_object() {
        Some(object) => {
            let nested = object.get("data");
            match nested {
                Some(nested) if is_persist_envelope(nested) => {
                    if is_persist_envelope(&raw) {
                        merge_persist_envelopes(nested, &raw)
                    } else {
                        nested.clone()
                    }
                }
                Some(nested) => nested.clone(),
                None => raw.clone(),
            }
        }
        None => raw.clone(),
    };
    let canonical = build_canonical_store(&value);
    let needs_rewrite = raw != canonical;

    NormalizedDocument {
        value,
        canonical,
        needs_rewrite,
    }
}

fn normalize_written_document(value: Value) -> Value {
    build_canonical_store(&value)
}

fn is_persist_envelope(value: &Value) -> bool {
    value
        .as_object()
        .is_some_and(|object| object.contains_key("state"))
}

fn build_canonical_store(value: &Value) -> Value {
    if is_persist_envelope(value) {
        let mut canonical = Map::new();
        canonical.insert("data".to_owned(), value.clone());
        canonical.insert("state".to_owned(), value["state"].clone());
        canonical.insert(
            "version".to_owned(),
            value.get("version").cloned().unwrap_or(Value::from(0)),
        );
        Value::Object(canonical)
    } else {
        Value::Object(Map::from_iter([("data".to_owned(), value.clone())]))
    }
}

fn merge_persist_envelopes(current: &Value, legacy: &Value) -> Value {
    let state = merge_state(&current["state"], &legacy["state"]);
    let version = current
        .get("version")
        .filter(|value| value.is_number())
        .or_else(|| legacy.get("version").filter(|value| value.is_number()))
        .cloned()
        .unwrap_or(Value::from(0));

    json_object([("state", state), ("version", version)])
}

fn merge_state(current: &Value, legacy: &Value) -> Value {
    let Some(current_map) = current.as_object() else {
        return if legacy.is_null() {
            current.clone()
        } else {
            legacy.clone()
        };
    };
    let Some(legacy_map) = legacy.as_object() else {
        return current.clone();
    };

    let mut merged = legacy_map.clone();
    merged.extend(current_map.clone());
    for (key, current_value) in current_map {
        let Some(legacy_value) = legacy_map.get(key) else {
            continue;
        };
        if let (Some(current_items), Some(legacy_items)) =
            (current_value.as_array(), legacy_value.as_array())
        {
            merged.insert(key.clone(), merge_arrays(current_items, legacy_items));
            continue;
        }
        if current_value.is_null() {
            merged.insert(key.clone(), legacy_value.clone());
        }
    }
    Value::Object(merged)
}

fn merge_arrays(current: &[Value], legacy: &[Value]) -> Value {
    let mut seen = std::collections::HashSet::new();
    let mut merged = Vec::new();
    for value in current.iter().chain(legacy) {
        let key = array_item_key(value);
        if seen.insert(key) {
            merged.push(value.clone());
        }
    }
    Value::Array(merged)
}

fn array_item_key(value: &Value) -> String {
    if let Some(object) = value.as_object()
        && let Some(id) = object.get("id").filter(|id| !id.is_null())
    {
        if let Some(platform) = object
            .get("platform")
            .filter(|platform| !platform.is_null())
        {
            return format!(
                "{}:{}",
                value_to_js_string(platform),
                value_to_js_string(id)
            );
        }
        return format!("id:{}", value_to_js_string(id));
    }
    format!("json:{value}")
}

fn value_to_js_string(value: &Value) -> String {
    match value {
        Value::String(string) => string.clone(),
        _ => value.to_string(),
    }
}

fn json_object<const N: usize>(fields: [(&str, Value); N]) -> Value {
    Value::Object(
        fields
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect(),
    )
}
