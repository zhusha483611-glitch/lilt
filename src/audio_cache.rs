//! Runtime cache for playable audio bytes.
//!
//! The cache deliberately owns only cache policy and bytes.  A caller decides
//! where the bytes came from (HTTP, a local file, or a WebView bridge) and can
//! use [`AudioCacheKey`] to keep resources from different playback targets
//! isolated. The legacy TypeScript audio cache did not impose a TTL, so this
//! runtime expires entries only when a caller explicitly configures one.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fmt::{Display, Formatter};
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};

/// Default upper bound carried over from the Web audio cache settings.
pub const DEFAULT_MAX_SIZE_MB: usize = 512;
/// Zero means no expiry, matching the legacy TypeScript audio cache.
pub const DEFAULT_TTL_MS: u64 = 0;

/// Cache settings exposed to the runtime and settings UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioCacheConfig {
    pub enabled: bool,
    pub max_size_bytes: usize,
    /// Optional lifetime in milliseconds. Zero disables expiry.
    pub ttl_ms: u64,
}

impl AudioCacheConfig {
    pub const fn new(max_size_bytes: usize, ttl_ms: u64) -> Self {
        Self {
            enabled: true,
            max_size_bytes,
            ttl_ms,
        }
    }

    pub const fn from_megabytes(max_size_mb: usize, ttl_ms: u64) -> Self {
        Self::new(max_size_mb.saturating_mul(1024 * 1024), ttl_ms)
    }
}

impl Default for AudioCacheConfig {
    fn default() -> Self {
        Self::from_megabytes(DEFAULT_MAX_SIZE_MB, DEFAULT_TTL_MS)
    }
}

/// The target is part of the identity.  For example, a desktop and a WebView
/// may resolve the same song to different resources and must not share bytes.
#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub struct AudioCacheKey {
    pub target: String,
    pub platform: String,
    pub song_id: String,
}

impl AudioCacheKey {
    pub fn new(
        target: impl Into<String>,
        platform: impl Into<String>,
        song_id: impl Into<String>,
    ) -> Self {
        Self {
            target: target.into(),
            platform: platform.into(),
            song_id: song_id.into(),
        }
    }

    /// A stable, unambiguous key suitable for a storage backend.
    ///
    /// Escaping avoids collisions that a plain `target-platform-id`
    /// concatenation would allow when an id itself contains a separator.
    pub fn as_storage_key(&self) -> String {
        encode_component(&self.target)
            + ":"
            + &encode_component(&self.platform)
            + ":"
            + &encode_component(&self.song_id)
    }
}

/// Build a target-aware storage key for a playback target.
pub fn audio_cache_key(target: &str, platform: &str, song_id: &str) -> String {
    AudioCacheKey::new(target, platform, song_id).as_storage_key()
}

/// Short alias for callers that already refer to a cache key in their API.
pub fn cache_key(target: &str, platform: &str, song_id: &str) -> String {
    audio_cache_key(target, platform, song_id)
}

/// Complete record passed between the runtime and its storage adapter.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct AudioCacheRecord {
    pub key: AudioCacheKey,
    pub bytes: Vec<u8>,
    pub cached_at_ms: u64,
    /// Absolute expiry; [`u64::MAX`] is the no-expiry sentinel.
    pub expires_at_ms: u64,
    pub song_name: Option<String>,
    pub artist: Option<String>,
}

/// Synchronous storage contract for the runtime cache. A platform adapter can
/// back this with a persistent WebView store; a failed `write` must not expose
/// the attempted record as a readable cache entry.
pub trait AudioCacheStorage {
    fn read(&mut self, key: &AudioCacheKey) -> Result<Option<AudioCacheRecord>, String>;
    fn read_all(&mut self) -> Result<Vec<AudioCacheRecord>, String>;
    fn write(&mut self, record: AudioCacheRecord) -> Result<(), String>;
    fn remove(&mut self, key: &AudioCacheKey) -> Result<bool, String>;
    fn clear(&mut self) -> Result<(), String>;
}

/// In-memory storage used when a host does not supply persistent storage.
#[derive(Debug, Default)]
pub struct MemoryAudioCacheStorage {
    records: HashMap<String, AudioCacheRecord>,
}

impl AudioCacheStorage for MemoryAudioCacheStorage {
    fn read(&mut self, key: &AudioCacheKey) -> Result<Option<AudioCacheRecord>, String> {
        Ok(self.records.get(&key.as_storage_key()).cloned())
    }

    fn read_all(&mut self) -> Result<Vec<AudioCacheRecord>, String> {
        Ok(self.records.values().cloned().collect())
    }

    fn write(&mut self, record: AudioCacheRecord) -> Result<(), String> {
        self.records.insert(record.key.as_storage_key(), record);
        Ok(())
    }

    fn remove(&mut self, key: &AudioCacheKey) -> Result<bool, String> {
        Ok(self.records.remove(&key.as_storage_key()).is_some())
    }

    fn clear(&mut self) -> Result<(), String> {
        self.records.clear();
        Ok(())
    }
}

/// Prefix used by the browser adapter.  Audio records are ordinary JSON
/// values in localStorage; keeping a dedicated namespace prevents settings
/// documents and cache entries from colliding.
pub const WEB_AUDIO_CACHE_KEY_PREFIX: &str = "sollin-audio-cache-entry:";

/// Browser/WebView storage adapter backed by [`crate::local_storage_web`].
///
/// `WebStorage` supplies the platform boundary (browser `localStorage` or a
/// deterministic host backend).  The adapter stores one record per key so a
/// restart can reconstruct the cache without loading unrelated documents.
/// The current adapter is intentionally localStorage-based. The legacy Web
/// service stores audio blobs in IndexedDB; a real IndexedDB implementation
/// needs an asynchronous storage contract and WebView bridge, so this
/// adapter does not pretend to provide that capability.
pub struct WebAudioCacheStorage {
    storage: crate::local_storage_web::WebStorage,
}

impl WebAudioCacheStorage {
    pub fn new(storage: crate::local_storage_web::WebStorage) -> Self {
        Self { storage }
    }

    pub fn from_storage(storage: crate::local_storage_web::WebStorage) -> Self {
        Self::new(storage)
    }

    /// Construct an adapter for the browser's `localStorage`, when available.
    pub fn browser() -> Option<Self> {
        crate::local_storage_web::WebStorage::browser().map(Self::new)
    }

    pub fn storage_key(key: &AudioCacheKey) -> String {
        format!("{WEB_AUDIO_CACHE_KEY_PREFIX}{}", key.as_storage_key())
    }
}

impl AudioCacheStorage for WebAudioCacheStorage {
    fn read(&mut self, key: &AudioCacheKey) -> Result<Option<AudioCacheRecord>, String> {
        let storage_key = Self::storage_key(key);
        let Some(value) = self
            .storage
            .get_document(&storage_key)
            .map_err(|error| error.to_string())?
        else {
            return Ok(None);
        };
        serde_json::from_value(value)
            .map(Some)
            .map_err(|error| format!("invalid audio cache record: {error}"))
    }

    fn read_all(&mut self) -> Result<Vec<AudioCacheRecord>, String> {
        self.storage
            .keys()
            .into_iter()
            .filter(|key| key.starts_with(WEB_AUDIO_CACHE_KEY_PREFIX))
            .map(|key| {
                let value = self
                    .storage
                    .get_document(&key)
                    .map_err(|error| error.to_string())?
                    .ok_or_else(|| format!("audio cache record disappeared: {key}"))?;
                serde_json::from_value(value)
                    .map_err(|error| format!("invalid audio cache record {key}: {error}"))
            })
            .collect()
    }

    fn write(&mut self, record: AudioCacheRecord) -> Result<(), String> {
        let key = Self::storage_key(&record.key);
        let value = serde_json::to_value(record)
            .map_err(|error| format!("failed to serialize audio cache record: {error}"))?;
        self.storage
            .write_document(&key, &value)
            .map_err(|error| error.to_string())
    }

    fn remove(&mut self, key: &AudioCacheKey) -> Result<bool, String> {
        let storage_key = Self::storage_key(key);
        let existed = self.storage.keys().iter().any(|item| item == &storage_key);
        if !existed {
            return Ok(false);
        }
        self.storage
            .remove_item(&storage_key)
            .map_err(|error| error.to_string())?;
        Ok(true)
    }

    fn clear(&mut self) -> Result<(), String> {
        let keys = self
            .storage
            .keys()
            .into_iter()
            .filter(|key| key.starts_with(WEB_AUDIO_CACHE_KEY_PREFIX))
            .collect::<Vec<_>>();
        for key in keys {
            self.storage
                .remove_item(&key)
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    }
}

/// Persistent desktop adapter.  Each record is written atomically to a JSON
/// file below the supplied directory, so a newly constructed cache sees the
/// same records after a process restart.  The adapter intentionally owns only
/// the cache directory and does not change the application's document store.
#[cfg(not(target_arch = "wasm32"))]
pub struct NativeAudioCacheStorage {
    root: PathBuf,
}

#[cfg(not(target_arch = "wasm32"))]
impl NativeAudioCacheStorage {
    pub fn new(root: impl AsRef<Path>) -> Self {
        Self {
            root: root.as_ref().to_path_buf(),
        }
    }

    pub fn at_root(root: impl AsRef<Path>) -> Self {
        Self::new(root)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn path_for(key: &AudioCacheKey, root: &Path) -> PathBuf {
        root.join(format!(
            "audio-cache-{}.json",
            encode_component(&key.as_storage_key())
        ))
    }

    fn is_record_file(path: &Path) -> bool {
        path.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("audio-cache-") && name.ends_with(".json"))
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl AudioCacheStorage for NativeAudioCacheStorage {
    fn read(&mut self, key: &AudioCacheKey) -> Result<Option<AudioCacheRecord>, String> {
        let path = Self::path_for(key, &self.root);
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.to_string()),
        };
        serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|error| format!("invalid audio cache record: {error}"))
    }

    fn read_all(&mut self) -> Result<Vec<AudioCacheRecord>, String> {
        let entries = match std::fs::read_dir(&self.root) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error.to_string()),
        };
        entries
            .filter_map(|entry| match entry {
                Ok(entry) if Self::is_record_file(&entry.path()) => Some(Ok(entry.path())),
                Ok(_) => None,
                Err(error) => Some(Err(error.to_string())),
            })
            .map(|path| {
                let path = path?;
                let bytes = std::fs::read(&path).map_err(|error| error.to_string())?;
                serde_json::from_slice(&bytes).map_err(|error| {
                    format!("invalid audio cache record {}: {error}", path.display())
                })
            })
            .collect()
    }

    fn write(&mut self, record: AudioCacheRecord) -> Result<(), String> {
        std::fs::create_dir_all(&self.root).map_err(|error| error.to_string())?;
        let path = Self::path_for(&record.key, &self.root);
        let temporary = path.with_extension(format!("json.tmp.{}", std::process::id()));
        let bytes = serde_json::to_vec(&record)
            .map_err(|error| format!("failed to serialize audio cache record: {error}"))?;
        if let Err(error) = std::fs::write(&temporary, bytes) {
            let _ = std::fs::remove_file(&temporary);
            return Err(error.to_string());
        }
        if let Err(error) = std::fs::rename(&temporary, &path) {
            let _ = std::fs::remove_file(&temporary);
            return Err(error.to_string());
        }
        Ok(())
    }

    fn remove(&mut self, key: &AudioCacheKey) -> Result<bool, String> {
        match std::fs::remove_file(Self::path_for(key, &self.root)) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error.to_string()),
        }
    }

    fn clear(&mut self) -> Result<(), String> {
        let entries = match std::fs::read_dir(&self.root) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error.to_string()),
        };
        for entry in entries {
            let entry = entry.map_err(|error| error.to_string())?;
            if Self::is_record_file(&entry.path()) {
                std::fs::remove_file(entry.path()).map_err(|error| error.to_string())?;
            }
        }
        Ok(())
    }
}

/// Metadata returned by [`AudioCache::stats`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AudioCacheItem {
    pub key: AudioCacheKey,
    pub size: usize,
    pub cached_at_ms: u64,
    pub expires_at_ms: u64,
    pub song_name: Option<String>,
    pub artist: Option<String>,
}

/// Aggregate cache usage and the metadata needed for a settings view.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AudioCacheStats {
    pub count: usize,
    pub total_size: usize,
    pub items: Vec<AudioCacheItem>,
}

/// Errors are returned instead of turning a failed write into a cache hit.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AudioCacheError {
    Disabled,
    InvalidKey,
    CapacityExceeded { size: usize, capacity: usize },
    Read(String),
    Write(String),
}

impl Display for AudioCacheError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Disabled => formatter.write_str("audio cache is disabled"),
            Self::InvalidKey => formatter.write_str("audio cache key is empty"),
            Self::CapacityExceeded { size, capacity } => write!(
                formatter,
                "audio entry ({size} bytes) exceeds cache capacity ({capacity} bytes)"
            ),
            Self::Read(message) => write!(formatter, "audio cache read failed: {message}"),
            Self::Write(message) => write!(formatter, "audio cache write failed: {message}"),
        }
    }
}

impl std::error::Error for AudioCacheError {}

/// Runtime cache policy over a host-provided storage adapter.
pub struct AudioCache {
    config: AudioCacheConfig,
    storage: Box<dyn AudioCacheStorage>,
}

impl AudioCache {
    pub fn new(config: AudioCacheConfig) -> Self {
        Self {
            config: normalize_config(config),
            storage: Box::<MemoryAudioCacheStorage>::default(),
        }
    }

    pub fn with_storage(
        config: AudioCacheConfig,
        storage: impl AudioCacheStorage + 'static,
    ) -> Self {
        Self {
            config: normalize_config(config),
            storage: Box::new(storage),
        }
    }

    /// Construct a cache using the persistent desktop adapter.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn native(config: AudioCacheConfig, root: impl AsRef<Path>) -> Self {
        Self::with_storage(config, NativeAudioCacheStorage::new(root))
    }

    /// Construct a cache using a browser/WebView storage adapter.
    pub fn web(config: AudioCacheConfig, storage: crate::local_storage_web::WebStorage) -> Self {
        Self::with_storage(config, WebAudioCacheStorage::new(storage))
    }

    /// Load settings from the persisted `audio-cache-settings` document
    /// (`{ enabled, maxSizeMB }`), matching `src/services/audioCache.ts`.
    /// Hydration may provide the Zustand envelope
    /// (`{ state: { enabled, maxSizeMB }, version }`), which is unwrapped here
    /// at the persistence boundary.
    pub fn from_document(value: Option<&Value>) -> Self {
        let object = value.and_then(|document| {
            let object = document.as_object()?;
            if object.contains_key("enabled") || object.contains_key("maxSizeMB") {
                return Some(object);
            }
            object.get("state").and_then(Value::as_object)
        });
        let (enabled, max_size_mb) = match object {
            Some(object) => (
                object
                    .get("enabled")
                    .and_then(Value::as_bool)
                    .unwrap_or(true),
                object.get("maxSizeMB").and_then(Value::as_f64),
            ),
            None => (true, None),
        };
        let max_size_mb = max_size_mb
            .filter(|value| value.is_finite() && *value > 0.0)
            .unwrap_or(DEFAULT_MAX_SIZE_MB as f64);
        let max_size_bytes = (max_size_mb * 1024.0 * 1024.0).round().max(1.0) as usize;
        let mut config = AudioCacheConfig::new(max_size_bytes, DEFAULT_TTL_MS);
        config.enabled = enabled;
        Self::new(config)
    }

    /// Serialize settings in the `audio-cache-settings` document shape.
    pub fn to_document(&self) -> Value {
        serde_json::json!({
            "enabled": self.config.enabled,
            "maxSizeMB": (self.config.max_size_bytes as f64) / (1024.0 * 1024.0),
        })
    }

    /// Formatted total size for the settings page.
    pub fn formatted_size(&mut self) -> Result<String, AudioCacheError> {
        let stats = self.stats()?;
        Ok(format_cache_size(stats.total_size))
    }

    pub fn config(&self) -> AudioCacheConfig {
        self.config
    }

    pub fn is_enabled(&self) -> bool {
        self.config.enabled
    }

    /// Disabling the cache immediately removes bytes, matching the old service.
    pub fn set_enabled(&mut self, enabled: bool) -> Result<(), AudioCacheError> {
        self.config.enabled = enabled;
        if !enabled {
            self.storage.clear().map_err(AudioCacheError::Write)?;
        }
        Ok(())
    }

    pub fn set_config(&mut self, config: AudioCacheConfig) -> Result<(), AudioCacheError> {
        self.config = normalize_config(config);
        if !self.config.enabled {
            self.storage.clear().map_err(AudioCacheError::Write)?;
            return Ok(());
        }
        for mut record in self.storage.read_all().map_err(AudioCacheError::Read)? {
            record.expires_at_ms = expiry_at(record.cached_at_ms, self.config.ttl_ms);
            self.storage.write(record).map_err(AudioCacheError::Write)?;
        }
        self.cleanup_at(now_ms())
    }

    /// Read bytes for a key.  A metadata-only entry can never be a hit.
    pub fn get(&mut self, key: &AudioCacheKey) -> Result<Option<Vec<u8>>, AudioCacheError> {
        self.get_at(key, now_ms())
    }

    pub fn get_at(
        &mut self,
        key: &AudioCacheKey,
        now_ms: u64,
    ) -> Result<Option<Vec<u8>>, AudioCacheError> {
        validate_key(key)?;
        if !self.config.enabled {
            return Ok(None);
        }
        let Some(record) = self.storage.read(key).map_err(AudioCacheError::Read)? else {
            return Ok(None);
        };
        if record.key != *key {
            return Err(AudioCacheError::Read(
                "storage returned a record for a different key".to_owned(),
            ));
        }
        if is_expired(record.expires_at_ms, now_ms) {
            self.storage.remove(key).map_err(AudioCacheError::Write)?;
            return Ok(None);
        }
        Ok(Some(record.bytes))
    }

    pub fn get_for(
        &mut self,
        target: &str,
        platform: &str,
        song_id: &str,
    ) -> Result<Option<Vec<u8>>, AudioCacheError> {
        self.get(&AudioCacheKey::new(target, platform, song_id))
    }

    pub fn has(&mut self, key: &AudioCacheKey) -> Result<bool, AudioCacheError> {
        Ok(self.get(key)?.is_some())
    }

    /// Store bytes with no optional display metadata.
    pub fn put(&mut self, key: AudioCacheKey, bytes: Vec<u8>) -> Result<(), AudioCacheError> {
        self.put_at(key, bytes, now_ms(), None, None)
    }

    pub fn put_at(
        &mut self,
        key: AudioCacheKey,
        bytes: Vec<u8>,
        cached_at_ms: u64,
        song_name: Option<String>,
        artist: Option<String>,
    ) -> Result<(), AudioCacheError> {
        validate_key(&key)?;
        if !self.config.enabled {
            return Err(AudioCacheError::Disabled);
        }
        if bytes.len() > self.config.max_size_bytes {
            return Err(AudioCacheError::CapacityExceeded {
                size: bytes.len(),
                capacity: self.config.max_size_bytes,
            });
        }

        self.cleanup_at(cached_at_ms)?;
        let current = self.storage.read(&key).map_err(AudioCacheError::Read)?;
        let stats = self.stats_at(cached_at_ms)?;
        let mut total_size = stats
            .total_size
            .saturating_sub(current.as_ref().map_or(0, |record| record.bytes.len()));
        let mut oldest = stats
            .items
            .iter()
            .filter(|item| item.key != key)
            .map(|item| (item.key.clone(), item.cached_at_ms, item.size))
            .collect::<Vec<_>>();
        oldest.sort_by_key(|left| left.1);
        for (old_key, _, old_size) in oldest {
            if total_size.saturating_add(bytes.len()) <= self.config.max_size_bytes {
                break;
            }
            self.storage
                .remove(&old_key)
                .map_err(AudioCacheError::Write)?;
            total_size = total_size.saturating_sub(old_size);
        }
        let expires_at_ms = expiry_at(cached_at_ms, self.config.ttl_ms);
        self.storage
            .write(AudioCacheRecord {
                key,
                bytes,
                cached_at_ms,
                expires_at_ms,
                song_name,
                artist,
            })
            .map_err(AudioCacheError::Write)
    }

    pub fn put_for(
        &mut self,
        target: &str,
        platform: &str,
        song_id: &str,
        bytes: Vec<u8>,
    ) -> Result<(), AudioCacheError> {
        self.put(AudioCacheKey::new(target, platform, song_id), bytes)
    }

    pub fn remove(&mut self, key: &AudioCacheKey) -> Result<bool, AudioCacheError> {
        validate_key(key)?;
        self.storage.remove(key).map_err(AudioCacheError::Write)
    }

    pub fn remove_for(
        &mut self,
        target: &str,
        platform: &str,
        song_id: &str,
    ) -> Result<bool, AudioCacheError> {
        self.remove(&AudioCacheKey::new(target, platform, song_id))
    }

    pub fn clear(&mut self) -> Result<(), AudioCacheError> {
        self.storage.clear().map_err(AudioCacheError::Write)
    }

    pub fn stats(&mut self) -> Result<AudioCacheStats, AudioCacheError> {
        self.stats_at(now_ms())
    }

    pub fn stats_at(&mut self, now_ms: u64) -> Result<AudioCacheStats, AudioCacheError> {
        if !self.config.enabled {
            return Ok(AudioCacheStats::default());
        }
        self.cleanup_at(now_ms)?;
        let mut items = self
            .storage
            .read_all()
            .map_err(AudioCacheError::Read)?
            .into_iter()
            .map(|record| AudioCacheItem {
                key: record.key,
                size: record.bytes.len(),
                cached_at_ms: record.cached_at_ms,
                expires_at_ms: record.expires_at_ms,
                song_name: record.song_name,
                artist: record.artist,
            })
            .collect::<Vec<_>>();
        items.sort_by_key(|item| std::cmp::Reverse(item.cached_at_ms));
        Ok(AudioCacheStats {
            count: items.len(),
            total_size: items.iter().map(|item| item.size).sum(),
            items,
        })
    }

    fn cleanup_at(&mut self, now_ms: u64) -> Result<(), AudioCacheError> {
        let entries = self.storage.read_all().map_err(AudioCacheError::Read)?;
        let mut live = Vec::new();
        for entry in entries {
            if is_expired(entry.expires_at_ms, now_ms) {
                self.storage
                    .remove(&entry.key)
                    .map_err(AudioCacheError::Write)?;
                continue;
            }
            live.push(entry);
        }
        let mut total_size = live.iter().map(|entry| entry.bytes.len()).sum::<usize>();
        if total_size <= self.config.max_size_bytes {
            return Ok(());
        }
        live.sort_by_key(|left| left.cached_at_ms);
        for entry in live {
            if total_size <= self.config.max_size_bytes {
                break;
            }
            self.storage
                .remove(&entry.key)
                .map_err(AudioCacheError::Write)?;
            total_size = total_size.saturating_sub(entry.bytes.len());
        }
        Ok(())
    }
}

fn normalize_config(mut config: AudioCacheConfig) -> AudioCacheConfig {
    if config.max_size_bytes == 0 {
        config.max_size_bytes = 1;
    }
    config
}

fn expiry_at(cached_at_ms: u64, ttl_ms: u64) -> u64 {
    if ttl_ms == 0 {
        return u64::MAX;
    }
    cached_at_ms.saturating_add(ttl_ms)
}

fn is_expired(expires_at_ms: u64, now_ms: u64) -> bool {
    expires_at_ms != u64::MAX && now_ms >= expires_at_ms
}

fn validate_key(key: &AudioCacheKey) -> Result<(), AudioCacheError> {
    if key.target.is_empty() || key.platform.is_empty() || key.song_id.is_empty() {
        return Err(AudioCacheError::InvalidKey);
    }
    Ok(())
}

fn encode_component(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(byte as char);
            continue;
        }
        encoded.push('%');
        encoded.push(hex_digit(byte >> 4));
        encoded.push(hex_digit(byte & 0x0f));
    }
    encoded
}

fn hex_digit(value: u8) -> char {
    match value {
        0..=9 => (b'0' + value) as char,
        _ => (b'A' + value - 10) as char,
    }
}

pub fn format_cache_size(size_bytes: usize) -> String {
    if size_bytes < 1024 {
        return format!("{size_bytes} B");
    }
    if size_bytes < 1024 * 1024 {
        return format!("{:.1} KB", size_bytes as f64 / 1024.0);
    }
    format!("{:.2} MB", size_bytes as f64 / (1024.0 * 1024.0))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| {
            duration.as_millis().min(u128::from(u64::MAX)) as u64
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Default)]
    struct SharedWebStorage(
        std::rc::Rc<std::cell::RefCell<std::collections::BTreeMap<String, String>>>,
    );

    impl crate::local_storage_web::KeyValueStorage for SharedWebStorage {
        fn get_item(&self, key: &str) -> Option<String> {
            self.0.borrow().get(key).cloned()
        }

        fn set_item(&mut self, key: &str, value: String) -> Result<(), String> {
            self.0.borrow_mut().insert(key.to_owned(), value);
            Ok(())
        }

        fn remove_item(&mut self, key: &str) -> Result<(), String> {
            self.0.borrow_mut().remove(key);
            Ok(())
        }

        fn keys(&self) -> Vec<String> {
            self.0.borrow().keys().cloned().collect()
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn temporary_cache_directory() -> std::path::PathBuf {
        static NEXT_DIRECTORY: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let suffix = NEXT_DIRECTORY.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let directory = std::env::temp_dir().join(format!(
            "sollin-audio-cache-test-{}-{suffix}",
            std::process::id()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        directory
    }

    struct FailingStorage {
        fail_read: bool,
        fail_write: bool,
    }

    impl AudioCacheStorage for FailingStorage {
        fn read(&mut self, _key: &AudioCacheKey) -> Result<Option<AudioCacheRecord>, String> {
            if self.fail_read {
                return Err("read unavailable".to_owned());
            }
            Ok(None)
        }

        fn read_all(&mut self) -> Result<Vec<AudioCacheRecord>, String> {
            if self.fail_read {
                return Err("read unavailable".to_owned());
            }
            Ok(Vec::new())
        }

        fn write(&mut self, _record: AudioCacheRecord) -> Result<(), String> {
            if self.fail_write {
                return Err("write unavailable".to_owned());
            }
            Ok(())
        }

        fn remove(&mut self, _key: &AudioCacheKey) -> Result<bool, String> {
            Ok(false)
        }

        fn clear(&mut self) -> Result<(), String> {
            Ok(())
        }
    }

    fn config(max_size_bytes: usize, ttl_ms: u64) -> AudioCacheConfig {
        AudioCacheConfig::new(max_size_bytes, ttl_ms)
    }

    fn key(target: &str, platform: &str, song_id: &str) -> AudioCacheKey {
        AudioCacheKey::new(target, platform, song_id)
    }

    #[test]
    fn key_includes_target_and_escapes_component_boundaries() {
        let desktop = audio_cache_key("desktop", "netease", "a-b");
        let web = audio_cache_key("web", "netease", "a-b");
        assert_ne!(desktop, web);
        assert_ne!(
            audio_cache_key("desktop", "a-b", "c"),
            audio_cache_key("desktop", "a", "b-c")
        );
    }

    #[test]
    fn bytes_are_a_hit_only_when_the_targeted_entry_exists() {
        let mut cache = AudioCache::new(config(32, 100));
        let first = key("desktop", "netease", "1");
        let other_target = key("web", "netease", "1");
        cache
            .put_at(first.clone(), vec![1, 2, 3], 1_000, None, None)
            .unwrap();
        assert_eq!(cache.get_at(&first, 1_099).unwrap(), Some(vec![1, 2, 3]));
        assert_eq!(cache.get_at(&other_target, 1_099).unwrap(), None);
    }

    #[test]
    fn expired_entries_are_removed_and_never_reported_as_hits() {
        let mut cache = AudioCache::new(config(32, 100));
        let key = key("desktop", "qq", "1");
        cache
            .put_at(key.clone(), vec![1], 1_000, None, None)
            .unwrap();
        assert_eq!(cache.get_at(&key, 1_100).unwrap(), None);
        assert_eq!(cache.stats_at(1_100).unwrap().count, 0);
    }

    #[test]
    fn default_audio_cache_entries_do_not_expire_like_the_legacy_service() {
        let mut cache = AudioCache::from_document(Some(&serde_json::json!({
            "enabled": true,
            "maxSizeMB": 1,
        })));
        let key = key("desktop", "qq", "no-ttl");
        cache
            .put_at(key.clone(), vec![1], 1_000, None, None)
            .unwrap();
        assert_eq!(cache.get_at(&key, u64::MAX - 1).unwrap(), Some(vec![1]));
        assert_eq!(cache.stats_at(u64::MAX - 1).unwrap().count, 1);
    }

    #[test]
    fn oldest_entries_are_evicted_to_capacity() {
        let mut cache = AudioCache::new(config(5, 1_000));
        let first = key("desktop", "qq", "1");
        let second = key("desktop", "qq", "2");
        cache
            .put_at(first.clone(), vec![1, 2, 3], 1_000, None, None)
            .unwrap();
        cache
            .put_at(second.clone(), vec![4, 5, 6], 1_001, None, None)
            .unwrap();
        assert_eq!(cache.get_at(&first, 1_002).unwrap(), None);
        assert_eq!(cache.get_at(&second, 1_002).unwrap(), Some(vec![4, 5, 6]));
    }

    #[test]
    fn oversized_writes_are_explicit_errors_and_do_not_leave_false_hits() {
        let mut cache = AudioCache::new(config(2, 1_000));
        let key = key("desktop", "qq", "1");
        assert_eq!(
            cache.put_at(key.clone(), vec![1, 2, 3], 1_000, None, None),
            Err(AudioCacheError::CapacityExceeded {
                size: 3,
                capacity: 2
            })
        );
        assert_eq!(cache.get_at(&key, 1_001).unwrap(), None);
    }

    #[test]
    fn disabling_clears_entries_and_rejects_writes() {
        let mut cache = AudioCache::new(config(32, 1_000));
        let key = key("desktop", "qq", "1");
        cache
            .put_at(key.clone(), vec![1], 1_000, None, None)
            .unwrap();
        cache.set_enabled(false).unwrap();
        assert!(!cache.is_enabled());
        assert_eq!(cache.get_at(&key, 1_001).unwrap(), None);
        assert_eq!(cache.stats_at(1_001).unwrap(), AudioCacheStats::default());
        assert_eq!(
            cache.put_at(key, vec![1], 1_001, None, None),
            Err(AudioCacheError::Disabled)
        );
    }

    #[test]
    fn stats_are_newest_first_and_include_metadata() {
        let mut cache = AudioCache::new(config(32, 1_000));
        let old = key("desktop", "qq", "old");
        let new = key("desktop", "qq", "new");
        cache
            .put_at(
                old,
                vec![1, 2],
                1_000,
                Some("Old".to_owned()),
                Some("Artist".to_owned()),
            )
            .unwrap();
        cache
            .put_at(new.clone(), vec![3], 1_100, None, None)
            .unwrap();
        let stats = cache.stats_at(1_101).unwrap();
        assert_eq!(stats.count, 2);
        assert_eq!(stats.total_size, 3);
        assert_eq!(stats.items[0].key, new);
        assert_eq!(stats.items[1].song_name.as_deref(), Some("Old"));
    }

    #[test]
    fn replacing_a_key_updates_bytes_without_duplicate_stats() {
        let mut cache = AudioCache::new(config(32, 1_000));
        let key = key("desktop", "qq", "1");
        cache
            .put_at(key.clone(), vec![1], 1_000, None, None)
            .unwrap();
        cache
            .put_at(key.clone(), vec![2, 3], 1_001, None, None)
            .unwrap();
        assert_eq!(cache.get_at(&key, 1_002).unwrap(), Some(vec![2, 3]));
        let stats = cache.stats_at(1_002).unwrap();
        assert_eq!(stats.count, 1);
        assert_eq!(stats.total_size, 2);
    }

    #[test]
    fn remove_and_clear_report_current_state() {
        let mut cache = AudioCache::new(config(32, 1_000));
        let key = key("desktop", "qq", "1");
        cache
            .put_at(key.clone(), vec![1], 1_000, None, None)
            .unwrap();
        assert!(cache.remove(&key).unwrap());
        assert!(!cache.remove(&key).unwrap());
        cache.put_at(key, vec![1], 1_001, None, None).unwrap();
        cache.clear().unwrap();
        assert_eq!(cache.stats_at(1_002).unwrap().count, 0);
    }

    #[test]
    fn storage_failures_are_explicit_and_never_report_a_false_hit() {
        let key = key("desktop", "qq", "1");
        let mut write_failed = AudioCache::with_storage(
            config(32, 1_000),
            FailingStorage {
                fail_read: false,
                fail_write: true,
            },
        );
        assert_eq!(
            write_failed.put_at(key.clone(), vec![1], 1_000, None, None),
            Err(AudioCacheError::Write("write unavailable".to_owned()))
        );
        assert_eq!(write_failed.get_at(&key, 1_001).unwrap(), None);

        let mut read_failed = AudioCache::with_storage(
            config(32, 1_000),
            FailingStorage {
                fail_read: true,
                fail_write: false,
            },
        );
        assert_eq!(
            read_failed.get_at(&key, 1_001),
            Err(AudioCacheError::Read("read unavailable".to_owned()))
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn native_storage_survives_a_cache_restart() {
        let directory = temporary_cache_directory();
        let key = key("desktop", "qq", "restart");
        {
            let mut cache = AudioCache::native(config(32, 1_000), &directory);
            cache
                .put_at(key.clone(), vec![7, 8, 9], 1_000, Some("Song".into()), None)
                .unwrap();
        }
        let mut restarted = AudioCache::native(config(32, 1_000), &directory);
        assert_eq!(restarted.get_at(&key, 1_001).unwrap(), Some(vec![7, 8, 9]));
        assert_eq!(restarted.stats_at(1_001).unwrap().count, 1);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn web_storage_survives_a_cache_restart_and_keeps_target_isolation() {
        let backend = SharedWebStorage::default();
        let first_storage = crate::local_storage_web::WebStorage::from_storage(backend.clone());
        let audio_key = key("web", "qq", "restart");
        {
            let mut cache = AudioCache::web(config(32, 1_000), first_storage);
            cache
                .put_at(
                    audio_key.clone(),
                    vec![4, 5],
                    1_000,
                    None,
                    Some("Artist".into()),
                )
                .unwrap();
        }
        let second_storage = crate::local_storage_web::WebStorage::from_storage(backend);
        let mut restarted = AudioCache::web(config(32, 1_000), second_storage);
        assert_eq!(
            restarted.get_at(&audio_key, 1_001).unwrap(),
            Some(vec![4, 5])
        );
        let desktop_key = key("desktop", "qq", "restart");
        assert_eq!(restarted.get_at(&desktop_key, 1_001).unwrap(), None);
    }

    #[test]
    fn explicit_ttl_still_expires_entries() {
        let mut cache = AudioCache::new(config(32, 100));
        let key = key("desktop", "qq", "explicit-ttl");
        cache
            .put_at(key.clone(), vec![1], 1_000, None, None)
            .unwrap();
        assert_eq!(cache.get_at(&key, 1_099).unwrap(), Some(vec![1]));
        assert_eq!(cache.get_at(&key, 1_100).unwrap(), None);
    }

    #[test]
    fn web_storage_write_failure_is_reported_without_a_false_hit() {
        struct RejectingStorage;

        impl crate::local_storage_web::KeyValueStorage for RejectingStorage {
            fn get_item(&self, _key: &str) -> Option<String> {
                None
            }

            fn set_item(&mut self, _key: &str, _value: String) -> Result<(), String> {
                Err("quota exceeded".to_owned())
            }

            fn remove_item(&mut self, _key: &str) -> Result<(), String> {
                Ok(())
            }
        }

        let key = key("web", "qq", "write-failure");
        let mut cache = AudioCache::web(
            config(32, 1_000),
            crate::local_storage_web::WebStorage::from_storage(RejectingStorage),
        );
        assert_eq!(
            cache.put_at(key.clone(), vec![1], 1_000, None, None),
            Err(AudioCacheError::Write(
                "failed to write storage value: quota exceeded".to_owned()
            ))
        );
        assert_eq!(cache.get_at(&key, 1_001).unwrap(), None);
    }

    #[test]
    fn web_storage_read_failure_is_reported_without_treating_it_as_a_miss() {
        struct BrokenStorage;

        impl crate::local_storage_web::KeyValueStorage for BrokenStorage {
            fn get_item(&self, _key: &str) -> Option<String> {
                Some("not-json".to_owned())
            }

            fn set_item(&mut self, _key: &str, _value: String) -> Result<(), String> {
                Ok(())
            }

            fn remove_item(&mut self, _key: &str) -> Result<(), String> {
                Ok(())
            }
        }

        let key = key("web", "qq", "read-failure");
        let mut cache = AudioCache::web(
            config(32, 1_000),
            crate::local_storage_web::WebStorage::from_storage(BrokenStorage),
        );
        assert!(matches!(
            cache.get_at(&key, 1_001),
            Err(AudioCacheError::Read(_))
        ));
    }

    #[test]
    fn audio_cache_reads_settings_from_zustand_envelope() {
        let envelope = serde_json::json!({
            "state": {"enabled": false, "maxSizeMB": 3},
            "version": 0,
        });
        let cache = AudioCache::from_document(Some(&envelope));
        assert!(!cache.is_enabled());
        assert_eq!(cache.config().max_size_bytes, 3 * 1024 * 1024);
    }
}
