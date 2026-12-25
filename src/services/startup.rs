//! Startup orchestration: update check, announcement check and local analytics.
//!
//! The legacy `App.tsx` runs these in parallel after hydration; network
//! failures only log and never block startup.  This module keeps that
//! contract and exposes the results as plain data for the Dioxus shell.

use crate::error::AppResult;
use crate::services::analytics::{AnalyticsService, AnalyticsStorage};
use crate::services::announcements::{
    GithubAnnouncement, fetch_announcement_history, select_visible_announcement,
};
use crate::services::updates::{GithubUpdateInfo, check_github_update};

use serde_json::Value;
use std::future::Future;

/// Result of a startup check.  A failed check is retained for diagnostics but
/// never aborts the app.
#[derive(Clone, Debug, PartialEq)]
pub enum StartupCheck<T> {
    Loaded(T),
    Failed(String),
}

impl<T> StartupCheck<T> {
    pub fn value(&self) -> Option<&T> {
        match self {
            Self::Loaded(value) => Some(value),
            Self::Failed(_) => None,
        }
    }

    pub fn error(&self) -> Option<&str> {
        match self {
            Self::Failed(message) => Some(message),
            Self::Loaded(_) => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct StartupNetworkResults {
    pub update: StartupCheck<GithubUpdateInfo>,
    pub announcement: StartupCheck<Option<GithubAnnouncement>>,
}

impl StartupNetworkResults {
    pub fn has_failures(&self) -> bool {
        self.update.error().is_some() || self.announcement.error().is_some()
    }
}

/// Collect independently-started network checks into a startup result.
///
/// The two futures are polled together, and each error is retained as data.
/// A failed update request therefore cannot suppress a successful announcement
/// (or abort the shell's startup task).
pub async fn collect_startup_network_results<Update, Announcement>(
    update: Update,
    announcement: Announcement,
    dismissed_fingerprints: &[String],
) -> StartupNetworkResults
where
    Update: Future<Output = AppResult<GithubUpdateInfo>>,
    Announcement: Future<Output = AppResult<Vec<GithubAnnouncement>>>,
{
    let (update, announcement) = futures_util::future::join(update, announcement).await;
    let update = match update {
        Ok(info) => StartupCheck::Loaded(info),
        Err(error) => StartupCheck::Failed(error.to_string()),
    };
    let announcement = match announcement {
        Ok(history) => {
            let visible = select_visible_announcement(&history, dismissed_fingerprints).cloned();
            StartupCheck::Loaded(visible)
        }
        Err(error) => StartupCheck::Failed(error.to_string()),
    };
    StartupNetworkResults {
        update,
        announcement,
    }
}

/// Run the GitHub update and announcement checks independently, so one failure
/// does not hide the other and neither blocks startup.
pub async fn run_startup_network_checks(
    current_version: &str,
    platform: &str,
    dismissed_fingerprints: &[String],
) -> StartupNetworkResults {
    collect_startup_network_results(
        check_github_update(current_version, platform),
        fetch_announcement_history(),
        dismissed_fingerprints,
    )
    .await
}

/// Store boundary for local analytics persistence (`sollin-analytics` key).
/// The adapter reads/writes the keyed document so the same shape is used in
/// native JSON files and Web `localStorage`.
pub trait AnalyticsDocumentStore {
    fn read_document(&mut self, key: &str) -> Option<Value>;
    fn write_document(&mut self, key: &str, value: &Value) -> Result<(), String>;
}

#[derive(Clone, Debug, Default)]
pub struct MemoryAnalyticsDocumentStore {
    documents: std::collections::BTreeMap<String, Value>,
}

impl MemoryAnalyticsDocumentStore {
    pub fn with_document(key: &str, value: Value) -> Self {
        let mut store = Self::default();
        store.documents.insert(key.to_owned(), value);
        store
    }
}

impl AnalyticsDocumentStore for MemoryAnalyticsDocumentStore {
    fn read_document(&mut self, key: &str) -> Option<Value> {
        self.documents.get(key).cloned()
    }

    fn write_document(&mut self, key: &str, value: &Value) -> Result<(), String> {
        self.documents.insert(key.to_owned(), value.clone());
        Ok(())
    }
}

/// Bridges a [`AnalyticsDocumentStore`] to the [`AnalyticsStorage`] trait used
/// by [`AnalyticsService`], so every mutation is persisted immediately.
pub struct StoreAnalyticsStorage<S: AnalyticsDocumentStore> {
    store: S,
}

impl<S: AnalyticsDocumentStore> AnalyticsStorage for StoreAnalyticsStorage<S> {
    fn read(&mut self, key: &str) -> Option<Value> {
        self.store.read_document(key)
    }

    fn write(&mut self, key: &str, value: &Value) -> bool {
        self.store.write_document(key, value).is_ok()
    }
}

/// Analytics session owned by the app shell.  Construction reads the existing
/// analytics document through the store; callers use [`Self::load_started`] at
/// startup (or [`Self::start`] when launch timing is supplied later). Every
/// mutation is written back through the store.
pub struct StartupAnalytics<S: AnalyticsDocumentStore> {
    service: AnalyticsService<StoreAnalyticsStorage<S>>,
}

impl<S: AnalyticsDocumentStore> StartupAnalytics<S> {
    pub fn load(store: S, platform: impl Into<String>, now_ms: f64) -> Self {
        let service = AnalyticsService::new(StoreAnalyticsStorage { store }, platform, now_ms);
        Self { service }
    }

    pub fn service(&self) -> &AnalyticsService<StoreAnalyticsStorage<S>> {
        &self.service
    }

    pub fn service_mut(&mut self) -> &mut AnalyticsService<StoreAnalyticsStorage<S>> {
        &mut self.service
    }

    /// Record this process launch and persist the updated document.
    pub fn start(&mut self, now_ms: f64) {
        self.service.start(now_ms);
    }

    /// Load the local document and record one launch in the same operation.
    pub fn load_started(store: S, platform: impl Into<String>, now_ms: f64) -> Self {
        let mut analytics = Self::load(store, platform, now_ms);
        analytics.start(now_ms);
        analytics
    }

    pub fn track_song_play(&mut self, now_ms: f64) {
        self.service.track_song_play(now_ms);
    }

    pub fn track_play_time(&mut self, seconds: f64) {
        self.service.track_play_time(seconds);
    }

    pub fn track_search(&mut self, keyword: &str, now_ms: f64) {
        self.service.track_search(keyword, now_ms);
    }

    pub fn track_feature(&mut self, feature: crate::services::analytics::Feature, now_ms: f64) {
        self.service.track_feature(feature, now_ms);
    }

    pub fn tick_usage(&mut self, seconds: f64, now_ms: f64) {
        self.service.tick_usage(seconds, now_ms);
    }

    pub fn stop(&mut self, now_ms: f64) {
        self.service.stop(now_ms);
    }

    pub fn store(&self) -> &S {
        &self.service.storage().store
    }
}

impl<S: AnalyticsDocumentStore> AnalyticsDocumentStore for std::rc::Rc<std::cell::RefCell<S>> {
    fn read_document(&mut self, key: &str) -> Option<Value> {
        self.borrow_mut().read_document(key)
    }

    fn write_document(&mut self, key: &str, value: &Value) -> Result<(), String> {
        self.borrow_mut().write_document(key, value)
    }
}

/// Startup sequence helper: hydration feeds the dismissed announcement list,
/// then the network checks run.
pub async fn run_startup(
    current_version: &str,
    platform: &str,
    dismissed_announcements: Option<&str>,
) -> StartupNetworkResults {
    let dismissed =
        crate::services::announcements::parse_dismissed_fingerprints(dismissed_announcements);
    run_startup_network_checks(current_version, platform, &dismissed).await
}

/// Fetch the update only (used when the caller already loaded announcements).
pub async fn check_update_only(
    current_version: &str,
    platform: &str,
) -> AppResult<GithubUpdateInfo> {
    check_github_update(current_version, platform).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::analytics::ANALYTICS_STORAGE_KEY;

    #[test]
    fn startup_check_exposes_value_or_error() {
        let loaded: StartupCheck<u32> = StartupCheck::Loaded(3);
        assert_eq!(loaded.value(), Some(&3));
        assert!(loaded.error().is_none());
        let failed: StartupCheck<u32> = StartupCheck::Failed("offline".to_owned());
        assert!(failed.value().is_none());
        assert_eq!(failed.error(), Some("offline"));
    }

    #[tokio::test]
    async fn startup_results_keep_each_network_failure_independent() {
        let update = async { Err(crate::error::AppError::Network("offline".to_owned())) };
        let announcement = async {
            Ok(vec![GithubAnnouncement {
                id: "42".to_owned(),
                body: "hello".to_owned(),
                html_url: "https://example.test/announcement".to_owned(),
                author: "ryderwe".to_owned(),
                created_at: Some("2026-12-01T00:00:00Z".to_owned()),
                updated_at: None,
            }])
        };
        let results = collect_startup_network_results(update, announcement, &[]).await;
        assert!(results.update.error().is_some());
        assert_eq!(
            results.announcement.value().unwrap().as_ref().unwrap().id,
            "42"
        );
        assert!(results.has_failures());
    }

    #[test]
    fn startup_analytics_loads_existing_document_and_persists_changes() {
        let existing = serde_json::json!({
            "deviceId": "device-1",
            "platform": "linux",
            "version": "1.3.8",
            "totalLaunches": 5,
            "totalPlayTime": 300.0,
            "totalUsageTime": 400.0,
            "songsPlayed": 10,
            "searchCount": 2,
            "sessionStart": 0.0,
            "lastActive": 2000.0,
            "featuresUsed": {"lyrics": 1, "favorites": 2, "playlists": 3, "download": 4}
        });
        let shared = std::rc::Rc::new(std::cell::RefCell::new(
            MemoryAnalyticsDocumentStore::with_document(ANALYTICS_STORAGE_KEY, existing),
        ));
        let mut analytics = StartupAnalytics::load(shared.clone(), "linux", 3_000.0);
        assert_eq!(analytics.service().data().total_launches, 5);
        assert_eq!(analytics.service().data().device_id, "device-1");
        analytics.service_mut().start(3_000.0);
        analytics.service_mut().track_song_play(3_100.0);
        let saved = shared
            .borrow_mut()
            .read_document(ANALYTICS_STORAGE_KEY)
            .unwrap();
        assert_eq!(saved["totalLaunches"], 6);
        assert_eq!(saved["songsPlayed"], 11);
    }

    #[test]
    fn startup_analytics_without_document_starts_fresh() {
        let analytics =
            StartupAnalytics::load(MemoryAnalyticsDocumentStore::default(), "web", 500.0);
        assert_eq!(analytics.service().data().total_launches, 0);
        assert_eq!(analytics.service().platform(), "web");
    }

    #[test]
    fn load_started_persists_the_launch_before_other_events() {
        let shared = std::rc::Rc::new(std::cell::RefCell::new(
            MemoryAnalyticsDocumentStore::default(),
        ));
        let mut analytics = StartupAnalytics::load_started(shared.clone(), "web", 500.0);
        analytics.track_song_play(600.0);
        analytics.track_search("hello", 700.0);
        analytics.track_feature(crate::services::analytics::Feature::Lyrics, 800.0);
        let saved = shared
            .borrow_mut()
            .read_document(ANALYTICS_STORAGE_KEY)
            .unwrap();
        assert_eq!(saved["totalLaunches"], 1);
        assert_eq!(saved["songsPlayed"], 1);
        assert_eq!(saved["searchCount"], 1);
        assert_eq!(saved["featuresUsed"]["lyrics"], 1);
    }
}
