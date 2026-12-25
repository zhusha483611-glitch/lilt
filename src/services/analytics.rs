//! Local-only usage analytics, ported from `src/services/analytics.ts`.
//!
//! Nothing is uploaded: `send_event` / `sync_to_server` are intentionally
//! empty in the open-source build.  The data document is stored under
//! `sollin-analytics` and the generated device id under `sollin-device-id`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::services::APP_VERSION;

pub const ANALYTICS_STORAGE_KEY: &str = "sollin-analytics";
pub const DEVICE_ID_STORAGE_KEY: &str = "sollin-device-id";

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FeaturesUsed {
    pub lyrics: u64,
    pub favorites: u64,
    pub playlists: u64,
    pub download: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Feature {
    Lyrics,
    Favorites,
    Playlists,
    Download,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalyticsData {
    pub device_id: String,
    pub platform: String,
    pub version: String,
    pub total_launches: u64,
    pub total_play_time: f64,
    pub total_usage_time: f64,
    pub songs_played: u64,
    pub search_count: u64,
    pub session_start: f64,
    pub last_active: f64,
    pub features_used: FeaturesUsed,
}

impl AnalyticsData {
    fn new(device_id: String, platform: String, now_ms: f64) -> Self {
        Self {
            device_id,
            platform,
            version: APP_VERSION.to_owned(),
            total_launches: 0,
            total_play_time: 0.0,
            total_usage_time: 0.0,
            songs_played: 0,
            search_count: 0,
            session_start: now_ms,
            last_active: now_ms,
            features_used: FeaturesUsed::default(),
        }
    }
}

/// Format a duration in seconds like the legacy `getStats` helper.
pub fn format_duration(seconds: f64) -> String {
    let seconds = seconds.max(0.0);
    let hours = (seconds / 3600.0).floor();
    let minutes = ((seconds % 3600.0) / 60.0).floor();
    if hours > 0.0 {
        format!("{}小时{}分钟", hours as u64, minutes as u64)
    } else {
        format!("{}分钟", minutes as u64)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AnalyticsStats {
    pub total_launches: u64,
    pub total_usage_time: String,
    pub total_play_time: String,
    pub songs_played: u64,
    pub search_count: u64,
}

/// Persistence hook; the host supplies native docs or web storage.
pub trait AnalyticsStorage {
    fn read(&mut self, key: &str) -> Option<Value>;
    fn write(&mut self, key: &str, value: &Value) -> bool;
}

#[derive(Clone, Debug, Default)]
pub struct MemoryAnalyticsStorage {
    values: std::collections::BTreeMap<String, Value>,
}

impl AnalyticsStorage for MemoryAnalyticsStorage {
    fn read(&mut self, key: &str) -> Option<Value> {
        self.values.get(key).cloned()
    }

    fn write(&mut self, key: &str, value: &Value) -> bool {
        self.values.insert(key.to_owned(), value.clone());
        true
    }
}

/// Generate a device id.  Uses OS randomness so ids are not predictable; the
/// old random base36 suffix is represented as hex digits.
#[cfg(not(target_arch = "wasm32"))]
fn fill_random_bytes(bytes: &mut [u8]) {
    let _ = getrandom::fill(bytes);
}

#[cfg(target_arch = "wasm32")]
fn fill_random_bytes(bytes: &mut [u8]) {
    for byte in bytes.iter_mut() {
        *byte = (js_sys::Math::random() * 256.0) as u8;
    }
}

pub fn generate_device_id() -> String {
    let mut bytes = [0u8; 12];
    fill_random_bytes(&mut bytes);
    let suffix: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("device_{suffix}")
}

fn unwrap_state(value: Value) -> Value {
    if value.is_object() && value.get("state").is_some() {
        value.get("state").cloned().unwrap_or(Value::Null)
    } else {
        value
    }
}

pub struct AnalyticsService<S: AnalyticsStorage> {
    storage: S,
    data: AnalyticsData,
    platform: String,
}

impl<S: AnalyticsStorage> AnalyticsService<S> {
    /// Load persisted analytics (or create defaults).  Updates `version` to the
    /// current app version like the old `loadData`.
    pub fn new(mut storage: S, platform: impl Into<String>, now_ms: f64) -> Self {
        let platform = platform.into();
        let loaded = storage
            .read(ANALYTICS_STORAGE_KEY)
            .map(unwrap_state)
            .and_then(|value| serde_json::from_value::<AnalyticsData>(value).ok());
        let mut data = match loaded {
            Some(mut data) => {
                data.version = APP_VERSION.to_owned();
                data
            }
            None => {
                let device_id = storage
                    .read(DEVICE_ID_STORAGE_KEY)
                    .map(unwrap_state)
                    .and_then(|value| value.as_str().map(str::to_owned))
                    .filter(|value| !value.is_empty())
                    .unwrap_or_else(|| {
                        let id = generate_device_id();
                        let _ = storage.write(DEVICE_ID_STORAGE_KEY, &Value::String(id.clone()));
                        id
                    });
                AnalyticsData::new(device_id, platform.clone(), now_ms)
            }
        };
        if data.platform.is_empty() {
            data.platform = platform.clone();
        }
        Self {
            storage,
            data,
            platform,
        }
    }

    pub fn data(&self) -> &AnalyticsData {
        &self.data
    }

    pub fn storage(&self) -> &S {
        &self.storage
    }

    fn save(&mut self) {
        let value = serde_json::to_value(&self.data).unwrap_or(Value::Null);
        let _ = self.storage.write(ANALYTICS_STORAGE_KEY, &value);
    }

    /// Record an application launch.  Usage time is accrued explicitly through
    /// [`Self::tick_usage`] or [`Self::stop`] by the host timer.
    pub fn start(&mut self, now_ms: f64) {
        self.data.total_launches = self.data.total_launches.saturating_add(1);
        self.data.session_start = now_ms;
        self.data.last_active = now_ms;
        self.save();
    }

    pub fn tick_usage(&mut self, seconds: f64, now_ms: f64) {
        if seconds.is_finite() && seconds > 0.0 {
            self.data.total_usage_time += seconds;
        }
        self.data.last_active = now_ms;
        self.save();
    }

    /// Stop the session: add the remaining seconds (modulo one minute) like the
    /// legacy stop path and persist.
    pub fn stop(&mut self, now_ms: f64) {
        let elapsed = ((now_ms - self.data.session_start) / 1000.0)
            .floor()
            .max(0.0);
        self.data.total_usage_time += elapsed % 60.0;
        self.save();
    }

    pub fn track_song_play(&mut self, now_ms: f64) {
        self.data.songs_played = self.data.songs_played.saturating_add(1);
        self.data.last_active = now_ms;
        self.save();
    }

    pub fn track_play_time(&mut self, seconds: f64) {
        if seconds.is_finite() && seconds > 0.0 {
            self.data.total_play_time += seconds;
        }
        self.save();
    }

    pub fn track_search(&mut self, _keyword: &str, now_ms: f64) {
        self.data.search_count = self.data.search_count.saturating_add(1);
        self.data.last_active = now_ms;
        self.save();
    }

    pub fn track_feature(&mut self, feature: Feature, now_ms: f64) {
        match feature {
            Feature::Lyrics => self.data.features_used.lyrics += 1,
            Feature::Favorites => self.data.features_used.favorites += 1,
            Feature::Playlists => self.data.features_used.playlists += 1,
            Feature::Download => self.data.features_used.download += 1,
        }
        self.data.last_active = now_ms;
        self.save();
    }

    pub fn stats(&self) -> AnalyticsStats {
        AnalyticsStats {
            total_launches: self.data.total_launches,
            total_usage_time: format_duration(self.data.total_usage_time),
            total_play_time: format_duration(self.data.total_play_time),
            songs_played: self.data.songs_played,
            search_count: self.data.search_count,
        }
    }

    pub fn platform(&self) -> &str {
        &self.platform
    }
}

/// Detect the analytics platform label from a user agent, matching the legacy
/// `getPlatform`.
pub fn platform_from_user_agent(user_agent: &str) -> &'static str {
    let ua = user_agent.to_ascii_lowercase();
    if ua.contains("electron") {
        if ua.contains("win") {
            return "windows";
        }
        if ua.contains("mac") {
            return "macos";
        }
        if ua.contains("linux") {
            return "linux";
        }
        return "electron";
    }
    "web"
}

/// Native document-store backed analytics storage adapter.
#[cfg(not(target_arch = "wasm32"))]
pub struct DocumentAnalyticsStorage<'a> {
    pub store: &'a crate::local_storage::JsonDocumentStore,
}

#[cfg(not(target_arch = "wasm32"))]
impl AnalyticsStorage for DocumentAnalyticsStorage<'_> {
    fn read(&mut self, key: &str) -> Option<Value> {
        self.store.read(key).ok().flatten()
    }

    fn write(&mut self, key: &str, value: &Value) -> bool {
        self.store.write_immediate(key, value.clone()).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct SharedStorage(std::rc::Rc<std::cell::RefCell<MemoryAnalyticsStorage>>);

    impl AnalyticsStorage for SharedStorage {
        fn read(&mut self, key: &str) -> Option<Value> {
            self.0.borrow_mut().read(key)
        }
        fn write(&mut self, key: &str, value: &Value) -> bool {
            self.0.borrow_mut().write(key, value)
        }
    }

    #[test]
    fn launch_play_search_and_feature_counters_persist() {
        let shared = SharedStorage::default();
        let device_id = {
            let mut service =
                AnalyticsService::new(SharedStorage(shared.0.clone()), "linux", 1_000.0);
            assert!(service.data().device_id.starts_with("device_"));
            service.start(5_000.0);
            service.track_song_play(6_000.0);
            service.track_play_time(120.0);
            service.track_search("hello", 7_000.0);
            service.track_feature(Feature::Lyrics, 8_000.0);
            service.tick_usage(60.0, 68_000.0);
            service.stop(68_000.0);
            service.data().device_id.clone()
        };
        let service = AnalyticsService::new(SharedStorage(shared.0.clone()), "linux", 100_000.0);
        assert_eq!(service.data().device_id, device_id);
        assert_eq!(service.data().total_launches, 1);
        assert_eq!(service.data().songs_played, 1);
        assert_eq!(service.data().search_count, 1);
        assert_eq!(service.data().features_used.lyrics, 1);
        assert_eq!(service.data().total_play_time, 120.0);
        assert_eq!(service.stats().total_play_time, "2分钟");
        assert_eq!(service.stats().total_usage_time, "1分钟");
        assert_eq!(service.data().version, APP_VERSION);
    }

    #[test]
    fn duration_formatting_matches_legacy_stats() {
        assert_eq!(format_duration(0.0), "0分钟");
        assert_eq!(format_duration(59.0), "0分钟");
        assert_eq!(format_duration(3_600.0 + 120.0), "1小时2分钟");
        assert_eq!(format_duration(-5.0), "0分钟");
    }

    #[test]
    fn platform_detection_matches_legacy_user_agent_rules() {
        assert_eq!(
            platform_from_user_agent("Mozilla/5.0 (Windows NT) Electron/30"),
            "windows"
        );
        assert_eq!(
            platform_from_user_agent("Mozilla/5.0 (Macintosh) Electron/30"),
            "macos"
        );
        assert_eq!(
            platform_from_user_agent("Mozilla/5.0 (X11; Linux) Electron/30"),
            "linux"
        );
        assert_eq!(platform_from_user_agent("Mozilla/5.0 Chrome"), "web");
    }
}
