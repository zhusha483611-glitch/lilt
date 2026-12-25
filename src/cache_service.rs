//! In-memory runtime cache for API responses.
//!
//! [`crate::cache`] owns the shared key, TTL, size and expiry rules.  This
//! service applies those rules to JSON responses while keeping the result of a
//! lookup explicit: a missing entry, an expired entry, and a failed operation
//! are not collapsed into a successful hit.

use crate::audio_cache::AudioCache;
use crate::cache::{
    CacheKeyPart, CacheSettings, DEFAULT_CACHE_SETTINGS, cache_key, effective_expiry_ms,
    eviction_keys, is_expired, normalize_settings, serialized_size,
};
use serde_json::Value;
use std::collections::HashMap;
use std::fmt::{Display, Formatter};
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;

/// A lookup result deliberately distinguishes an absent response from a
/// response which was present but had expired.
#[derive(Clone, Debug, PartialEq)]
pub enum CacheGetResult {
    Hit(Value),
    Miss,
    Expired,
    Error(CacheError),
}

/// Errors which can be observed by callers of the runtime service.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CacheError {
    InvalidClock,
}

impl Display for CacheError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidClock => formatter.write_str("cache clock must be finite"),
        }
    }
}

impl std::error::Error for CacheError {}

/// Result of a write.  A disabled cache is a successful no-op, preserving the
/// old service's behaviour while making that state observable to new callers.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CacheWriteResult {
    pub key: String,
    pub stored: bool,
    pub size_bytes: usize,
    pub evicted: usize,
}

/// Aggregate cache usage and lookup outcomes for settings and diagnostics.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CacheStats {
    pub entries: usize,
    pub size_bytes: usize,
    /// Aliases matching the terminology used by the settings view.
    pub count: usize,
    pub total_size: usize,
    pub hits: u64,
    pub misses: u64,
    pub expired: u64,
    pub errors: u64,
    pub evictions: u64,
}

#[derive(Clone, Debug)]
struct CacheEntry {
    value: Value,
    timestamp_ms: f64,
    expiry_ms: f64,
    size_bytes: usize,
}

/// Runtime API cache.  Values are kept in process memory; settings persistence
/// belongs to the host/store layer, so a service can be used on desktop and Web
/// without introducing a second storage contract.
#[derive(Debug)]
pub struct CacheService {
    settings: CacheSettings,
    entries: HashMap<String, CacheEntry>,
    hits: u64,
    misses: u64,
    expired: u64,
    errors: u64,
    evictions: u64,
}

impl Default for CacheService {
    fn default() -> Self {
        Self::new()
    }
}

impl CacheService {
    pub fn new() -> Self {
        Self::with_settings(DEFAULT_CACHE_SETTINGS)
    }

    pub fn with_settings(settings: CacheSettings) -> Self {
        Self {
            settings: normalize_settings(Some(settings.enabled), Some(settings.max_size_mb)),
            entries: HashMap::new(),
            hits: 0,
            misses: 0,
            expired: 0,
            errors: 0,
            evictions: 0,
        }
    }

    /// Load settings from the persisted `cache-settings` document
    /// (`{ enabled, maxSizeMB }`), matching `normalizeSettings` in the old
    /// `cache.ts` service. Hydration may provide a Zustand envelope
    /// (`{ state: { enabled, maxSizeMB }, version }`), so both forms are
    /// accepted at this persistence boundary.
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
        Self::new().tap_settings(enabled, max_size_mb)
    }

    fn tap_settings(mut self, enabled: bool, max_size_mb: Option<f64>) -> Self {
        self.settings = normalize_settings(Some(enabled), max_size_mb);
        self
    }

    /// Serialize settings in the `cache-settings` document shape.
    pub fn to_document(&self) -> Value {
        serde_json::json!({
            "enabled": self.settings.enabled,
            "maxSizeMB": self.settings.max_size_mb,
        })
    }

    /// Human-readable size of all cached entries for the settings page.
    pub fn cache_size_display(&mut self) -> String {
        let bytes = self.get_cache_size_bytes();
        Self::format_size(bytes)
    }

    pub fn get_settings(&self) -> CacheSettings {
        self.settings
    }

    pub fn settings(&self) -> CacheSettings {
        self.get_settings()
    }

    pub fn is_enabled(&self) -> bool {
        self.settings.enabled
    }

    /// Apply partial settings, then immediately apply the old service's
    /// disable/size rules to the current in-memory entries.
    pub fn update_settings(
        &mut self,
        enabled: Option<bool>,
        max_size_mb: Option<f64>,
    ) -> CacheSettings {
        self.settings = normalize_settings(
            enabled.or(Some(self.settings.enabled)),
            max_size_mb.or(Some(self.settings.max_size_mb)),
        );
        if !self.settings.enabled {
            self.clear();
            return self.settings;
        }
        self.enforce_limits_at(now_ms());
        self.settings
    }

    pub fn set_settings(&mut self, settings: CacheSettings) -> CacheSettings {
        self.update_settings(Some(settings.enabled), Some(settings.max_size_mb))
    }

    /// Look up a response using the same `type-arg-arg` key as the old API
    /// cache.  The borrowed key parts keep this call allocation-light while
    /// preserving JavaScript's key conversion rules in [`cache_key`].
    pub fn get(&mut self, cache_type: &str, args: &[CacheKeyPart<'_>]) -> CacheGetResult {
        self.get_at(cache_type, args, now_ms())
    }

    pub fn get_at(
        &mut self,
        cache_type: &str,
        args: &[CacheKeyPart<'_>],
        now_ms: f64,
    ) -> CacheGetResult {
        self.get_key_at(&cache_key(cache_type, args), now_ms)
    }

    pub fn get_key(&mut self, key: &str) -> CacheGetResult {
        self.get_key_at(key, now_ms())
    }

    pub fn get_key_at(&mut self, key: &str, now_ms: f64) -> CacheGetResult {
        if !now_ms.is_finite() {
            self.errors = self.errors.saturating_add(1);
            return CacheGetResult::Error(CacheError::InvalidClock);
        }
        if !self.settings.enabled {
            self.misses = self.misses.saturating_add(1);
            return CacheGetResult::Miss;
        }

        let Some(entry) = self.entries.get(key) else {
            self.misses = self.misses.saturating_add(1);
            return CacheGetResult::Miss;
        };
        if is_expired(entry.timestamp_ms, entry.expiry_ms, now_ms) {
            self.entries.remove(key);
            self.expired = self.expired.saturating_add(1);
            return CacheGetResult::Expired;
        }

        self.hits = self.hits.saturating_add(1);
        CacheGetResult::Hit(entry.value.clone())
    }

    /// Store a JSON response under the old API cache key.
    pub fn set(
        &mut self,
        cache_type: &str,
        value: Value,
        requested_expiry_ms: Option<f64>,
        args: &[CacheKeyPart<'_>],
    ) -> Result<CacheWriteResult, CacheError> {
        self.set_at(cache_type, value, requested_expiry_ms, args, now_ms())
    }

    pub fn set_at(
        &mut self,
        cache_type: &str,
        value: Value,
        requested_expiry_ms: Option<f64>,
        args: &[CacheKeyPart<'_>],
        timestamp_ms: f64,
    ) -> Result<CacheWriteResult, CacheError> {
        self.set_key_with_type_at(
            cache_key(cache_type, args),
            cache_type,
            value,
            requested_expiry_ms,
            timestamp_ms,
        )
    }

    /// Store a value under an already-built key.  A direct key has no cache
    /// category, so it uses the shared fallback TTL when none is supplied.
    pub fn set_key(
        &mut self,
        key: impl Into<String>,
        value: Value,
        requested_expiry_ms: Option<f64>,
    ) -> Result<CacheWriteResult, CacheError> {
        self.set_key_at(key, value, requested_expiry_ms, now_ms())
    }

    pub fn set_key_at(
        &mut self,
        key: impl Into<String>,
        value: Value,
        requested_expiry_ms: Option<f64>,
        timestamp_ms: f64,
    ) -> Result<CacheWriteResult, CacheError> {
        self.set_key_with_type_at(key.into(), "", value, requested_expiry_ms, timestamp_ms)
    }

    fn set_key_with_type_at(
        &mut self,
        key: String,
        cache_type: &str,
        value: Value,
        requested_expiry_ms: Option<f64>,
        timestamp_ms: f64,
    ) -> Result<CacheWriteResult, CacheError> {
        if !timestamp_ms.is_finite() {
            self.errors = self.errors.saturating_add(1);
            return Err(CacheError::InvalidClock);
        }
        let size_bytes = serialized_size(&value);
        if !self.settings.enabled {
            return Ok(CacheWriteResult {
                key,
                stored: false,
                size_bytes,
                evicted: 0,
            });
        }

        let expiry_ms = effective_expiry_ms(cache_type, requested_expiry_ms);
        self.entries.insert(
            key.clone(),
            CacheEntry {
                value,
                timestamp_ms,
                expiry_ms,
                size_bytes,
            },
        );
        let evicted = self.enforce_limits_at(timestamp_ms);
        let stored = self.entries.contains_key(&key);
        Ok(CacheWriteResult {
            key,
            stored,
            size_bytes,
            evicted,
        })
    }

    pub fn remove(&mut self, cache_type: &str, args: &[CacheKeyPart<'_>]) -> bool {
        self.remove_key(&cache_key(cache_type, args))
    }

    pub fn remove_key(&mut self, key: &str) -> bool {
        self.entries.remove(key).is_some()
    }

    /// Remove entries whose TTL has elapsed and report how many were removed.
    pub fn cleanup(&mut self) -> usize {
        self.cleanup_at(now_ms())
    }

    pub fn cleanup_at(&mut self, now_ms: f64) -> usize {
        if !now_ms.is_finite() {
            self.errors = self.errors.saturating_add(1);
            return 0;
        }
        let expired_keys = self
            .entries
            .iter()
            .filter(|(_, entry)| is_expired(entry.timestamp_ms, entry.expiry_ms, now_ms))
            .map(|(key, _)| key.clone())
            .collect::<Vec<_>>();
        let removed = expired_keys.len();
        for key in expired_keys {
            self.entries.remove(&key);
        }
        removed
    }

    pub fn clear(&mut self) -> usize {
        let removed = self.entries.len();
        self.entries.clear();
        removed
    }

    pub fn clear_all(&mut self) -> usize {
        self.clear()
    }

    pub fn enforce_limits(&mut self) -> usize {
        self.enforce_limits_at(now_ms())
    }

    fn enforce_limits_at(&mut self, now_ms: f64) -> usize {
        self.cleanup_at(now_ms);
        let entries = self
            .entries
            .iter()
            .map(|(key, entry)| (key.clone(), entry.timestamp_ms, entry.size_bytes))
            .collect::<Vec<_>>();
        let keys = eviction_keys(&entries, max_size_bytes(self.settings.max_size_mb));
        let removed = keys.len();
        for key in keys {
            self.entries.remove(&key);
        }
        self.evictions = self.evictions.saturating_add(removed as u64);
        removed
    }

    pub fn stats(&mut self) -> CacheStats {
        self.stats_at(now_ms())
    }

    pub fn stats_at(&mut self, now_ms: f64) -> CacheStats {
        self.cleanup_at(now_ms);
        CacheStats {
            entries: self.entries.len(),
            size_bytes: self.entries.values().map(|entry| entry.size_bytes).sum(),
            count: self.entries.len(),
            total_size: self.entries.values().map(|entry| entry.size_bytes).sum(),
            hits: self.hits,
            misses: self.misses,
            expired: self.expired,
            errors: self.errors,
            evictions: self.evictions,
        }
    }

    pub fn get_cache_size_bytes(&mut self) -> usize {
        self.stats().size_bytes
    }

    pub fn get_cache_size(&mut self) -> String {
        format_size(self.get_cache_size_bytes())
    }

    pub fn format_size(size_bytes: usize) -> String {
        format_size(size_bytes)
    }
}

/// Shared cache handles injected into the UI shell.  API responses retain the
/// legacy process-memory semantics, while audio bytes use the target storage
/// selected by the host (`native` on Desktop, `web` for browser/WebView).
/// Keeping both handles in one value gives `UiServices` a stable constructor
/// contract without coupling it to a particular Dioxus lifecycle.
pub struct CacheRuntime {
    pub api: CacheService,
    pub audio: AudioCache,
}

impl CacheRuntime {
    pub fn from_documents(api_settings: Option<&Value>, audio_settings: Option<&Value>) -> Self {
        Self {
            api: CacheService::from_document(api_settings),
            audio: AudioCache::from_document(audio_settings),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn native(
        api_settings: Option<&Value>,
        audio_settings: Option<&Value>,
        audio_root: impl AsRef<Path>,
    ) -> Self {
        let config = AudioCache::from_document(audio_settings).config();
        Self {
            api: CacheService::from_document(api_settings),
            audio: AudioCache::native(config, audio_root),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn with_native_storage(
        api_settings: Option<&Value>,
        audio_settings: Option<&Value>,
        audio_root: impl AsRef<Path>,
    ) -> Self {
        Self::native(api_settings, audio_settings, audio_root)
    }

    pub fn web(
        api_settings: Option<&Value>,
        audio_settings: Option<&Value>,
        storage: crate::local_storage_web::WebStorage,
    ) -> Self {
        let config = AudioCache::from_document(audio_settings).config();
        Self {
            api: CacheService::from_document(api_settings),
            audio: AudioCache::web(config, storage),
        }
    }

    pub fn with_web_storage(
        api_settings: Option<&Value>,
        audio_settings: Option<&Value>,
        storage: crate::local_storage_web::WebStorage,
    ) -> Self {
        Self::web(api_settings, audio_settings, storage)
    }

    pub fn clear_all(&mut self) -> Result<(), crate::audio_cache::AudioCacheError> {
        self.api.clear_all();
        self.audio.clear()?;
        Ok(())
    }
}

fn max_size_bytes(max_size_mb: f64) -> usize {
    let max_bytes = max_size_mb * 1024.0 * 1024.0;
    if !max_bytes.is_finite() || max_bytes >= usize::MAX as f64 {
        return usize::MAX;
    }
    max_bytes as usize
}

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |duration| duration.as_secs_f64() * 1_000.0)
}

fn format_size(size_bytes: usize) -> String {
    if size_bytes < 1024 {
        return format!("{size_bytes} B");
    }
    if size_bytes < 1024 * 1024 {
        return format!("{:.1} KB", size_bytes as f64 / 1024.0);
    }
    format!("{:.2} MB", size_bytes as f64 / (1024.0 * 1024.0))
}

/// Adapter implementing the search service's [`crate::music_api::search::SearchCache`]
/// contract on top of the runtime cache service.  Keys are the exact legacy
/// cache keys produced by `search_cache_key` etc.; the cache type is recovered
/// from the key prefix so TTL-specific expiry rules still apply.
impl crate::music_api::search::SearchCache for CacheService {
    fn lookup(&self, key: &str) -> Option<Value> {
        // Lookups through this path are immutable; read raw entries without
        // touching hit/miss counters used by the settings page.
        let entry = self.entries.get(key)?;
        let now = now_ms();
        if crate::cache::is_expired(entry.timestamp_ms, entry.expiry_ms, now) {
            return None;
        }
        Some(entry.value.clone())
    }

    fn store(&mut self, key: &str, value: Value) {
        let cache_type = key.split('-').next().unwrap_or_default();
        let _ = self.set_key_with_type_at(key.to_owned(), cache_type, value, None, now_ms());
    }

    fn remove(&mut self, key: &str) {
        self.remove_key(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::catalog::SearchResult;
    use crate::model::song::{Platform, Song};
    use crate::music_api::search::{
        OnlineSearchService, ProviderFuture, ProviderPage, SearchProvider, SearchRequest,
        search_cache_key,
    };

    struct FixtureProvider {
        calls: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    }

    impl SearchProvider for FixtureProvider {
        fn search_songs<'a>(
            &'a self,
            _request: &'a SearchRequest,
        ) -> ProviderFuture<'a, ProviderPage<Song>> {
            self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Box::pin(async { Ok(ProviderPage::new(Vec::new(), 0, 1, 20)) })
        }
    }

    #[test]
    fn cache_service_implements_the_search_cache_contract_and_honours_disabled() {
        let mut service = CacheService::new();
        crate::music_api::search::SearchCache::store(
            &mut service,
            "search-qq-key-20-1",
            serde_json::json!({"songs": [], "hasMore": false, "total": 0}),
        );
        let value = crate::music_api::search::SearchCache::lookup(&service, "search-qq-key-20-1");
        assert!(value.is_some());
        crate::music_api::search::SearchCache::remove(&mut service, "search-qq-key-20-1");
        assert!(
            crate::music_api::search::SearchCache::lookup(&service, "search-qq-key-20-1").is_none()
        );

        service.update_settings(Some(false), None);
        crate::music_api::search::SearchCache::store(
            &mut service,
            "search-qq-key-20-1",
            serde_json::json!({}),
        );
        assert!(
            crate::music_api::search::SearchCache::lookup(&service, "search-qq-key-20-1").is_none()
        );
    }

    #[tokio::test]
    async fn search_service_uses_cache_service_for_hits() {
        let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let provider = FixtureProvider {
            calls: calls.clone(),
        };
        let mut cache = CacheService::new();
        let service = OnlineSearchService;
        let _ = service
            .search_songs(&provider, &mut cache, Platform::Qq, "key", 20, 1)
            .await;
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
        let key = search_cache_key(
            crate::music_api::search::SearchKind::Songs,
            Some(&Platform::Qq),
            "key",
            1,
            20,
        );
        assert!(matches!(cache.get_key(&key), CacheGetResult::Hit(_)));
        let _ = service
            .search_songs(&provider, &mut cache, Platform::Qq, " key ", 20, 1)
            .await;
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    fn _assert_result(_: SearchResult) {}

    #[test]
    fn cache_runtime_seeds_api_and_audio_settings() {
        let runtime = CacheRuntime::from_documents(
            Some(&serde_json::json!({"enabled": false, "maxSizeMB": 4})),
            Some(&serde_json::json!({"enabled": false, "maxSizeMB": 2})),
        );
        assert!(!runtime.api.is_enabled());
        assert!(!runtime.audio.is_enabled());
        assert_eq!(runtime.api.get_settings().max_size_mb, 4.0);
        assert_eq!(runtime.audio.config().max_size_bytes, 2 * 1024 * 1024);
    }

    #[test]
    fn cache_service_reads_settings_from_zustand_envelope() {
        let envelope = serde_json::json!({
            "state": {"enabled": false, "maxSizeMB": 7},
            "version": 0,
        });
        let service = CacheService::from_document(Some(&envelope));
        assert!(!service.is_enabled());
        assert_eq!(service.get_settings().max_size_mb, 7.0);
    }
}
