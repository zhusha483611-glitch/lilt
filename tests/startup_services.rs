use std::future::Future;
use std::pin::Pin;

use lilt::model::catalog::PlaylistDetail;
use lilt::model::song::Platform;
use lilt::services::analytics::ANALYTICS_STORAGE_KEY;
use lilt::services::announcements::{
    GithubAnnouncement, MAX_COMMENT_PAGES, map_announcement_comments, pages_to_fetch,
    parse_dismissed_fingerprints, parse_last_page, select_visible_announcement,
};
use lilt::services::online_playlist_contract::OnlinePlaylistRefresh;
use lilt::services::online_playlist_refresh::OnlinePlaylistFetcher;
use lilt::services::startup::{
    AnalyticsDocumentStore, MemoryAnalyticsDocumentStore, StartupAnalytics,
    collect_startup_network_results,
};
use lilt::services::updates::map_release_info;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone)]
struct FixtureFetcher;

impl OnlinePlaylistFetcher for FixtureFetcher {
    fn fetch_detail<'a>(
        &'a mut self,
        _platform: Platform,
        _source_id: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Option<PlaylistDetail>, String>> + 'a>> {
        Box::pin(async { Ok(None) })
    }
}

fn accepts_refresh_contract<T: OnlinePlaylistRefresh>(_provider: &mut T) {}

#[test]
fn online_playlist_fetcher_fixture_uses_the_stable_contract() {
    let mut provider = FixtureFetcher;
    accepts_refresh_contract(&mut provider);
}

#[test]
fn announcement_page_window_is_bounded_to_ten_requests() {
    assert_eq!(
        parse_last_page(Some(
            "<https://api.github.com/x?per_page=100&page=14>; rel=\"last\"",
        )),
        14
    );
    assert_eq!(pages_to_fetch(14).len(), MAX_COMMENT_PAGES as usize);
    assert_eq!(pages_to_fetch(14), vec![1, 6, 7, 8, 9, 10, 11, 12, 13, 14]);
}

#[test]
fn announcement_fixture_keeps_author_filter_and_fingerprint() {
    let comments: serde_json::Value = serde_json::from_str(include_str!(
        "fixtures/startup_services/announcement_comments.json"
    ))
    .unwrap();
    let announcements = map_announcement_comments(comments.as_array().unwrap(), 1, "ryderwe");
    assert_eq!(announcements.len(), 1);
    assert_eq!(announcements[0].fingerprint(), "42:2026-12-21T00:00:00Z");
    let dismissed = parse_dismissed_fingerprints(Some(r#"["42:2026-12-21T00:00:00Z"]"#));
    assert!(select_visible_announcement(&announcements, &dismissed).is_none());
}

#[test]
fn release_fixture_selects_the_platform_asset() {
    let release: serde_json::Value = serde_json::from_str(include_str!(
        "fixtures/startup_services/github_release.json"
    ))
    .unwrap();
    let linux = map_release_info(&release, "1.3.8", "linux");
    assert!(linux.has_update);
    assert_eq!(linux.latest_version, "1.4.0");
    assert_eq!(
        linux.download_url,
        "https://example.test/Sollin-1.4.0.AppImage"
    );
}

#[derive(Default)]
struct RecordingDocumentStore {
    documents: BTreeMap<String, Value>,
    writes: Vec<String>,
}

impl AnalyticsDocumentStore for RecordingDocumentStore {
    fn read_document(&mut self, key: &str) -> Option<Value> {
        self.documents.get(key).cloned()
    }

    fn write_document(&mut self, key: &str, value: &Value) -> Result<(), String> {
        self.writes.push(key.to_owned());
        self.documents.insert(key.to_owned(), value.clone());
        Ok(())
    }
}

#[tokio::test]
async fn startup_network_results_keep_success_when_the_other_check_fails() {
    let update = async { Err(lilt::error::AppError::Network("offline".to_owned())) };
    let announcement = async {
        Ok(vec![GithubAnnouncement {
            id: "announcement-1".to_owned(),
            body: "maintenance".to_owned(),
            html_url: "https://example.test/announcement".to_owned(),
            author: "ryderwe".to_owned(),
            created_at: Some("2026-12-20T00:00:00Z".to_owned()),
            updated_at: None,
        }])
    };
    let result = collect_startup_network_results(update, announcement, &[]).await;
    assert!(result.update.error().is_some());
    assert_eq!(
        result.announcement.value().unwrap().as_ref().unwrap().id,
        "announcement-1"
    );
}

#[test]
fn startup_analytics_records_launch_play_search_and_feature_locally() {
    let shared = std::rc::Rc::new(std::cell::RefCell::new(RecordingDocumentStore::default()));
    let mut analytics = StartupAnalytics::load_started(shared.clone(), "linux", 1_000.0);
    analytics.track_song_play(2_000.0);
    analytics.track_play_time(30.0);
    analytics.track_search("maintenance", 3_000.0);
    analytics.track_feature(lilt::services::analytics::Feature::Lyrics, 4_000.0);
    analytics.tick_usage(60.0, 61_000.0);

    let mut store = shared.borrow_mut();
    let saved = store.read_document(ANALYTICS_STORAGE_KEY).unwrap();
    assert_eq!(saved["totalLaunches"], 1);
    assert_eq!(saved["songsPlayed"], 1);
    assert_eq!(saved["searchCount"], 1);
    assert_eq!(saved["featuresUsed"]["lyrics"], 1);
    assert_eq!(saved["totalPlayTime"], 30.0);
    assert_eq!(saved["totalUsageTime"], 60.0);
    assert!(store.writes.iter().all(|key| {
        key == ANALYTICS_STORAGE_KEY || key == lilt::services::analytics::DEVICE_ID_STORAGE_KEY
    }));
}

#[test]
fn analytics_fixture_round_trips_existing_local_document() {
    let document: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/startup_services/analytics.json")).unwrap();
    let shared = std::rc::Rc::new(std::cell::RefCell::new(
        MemoryAnalyticsDocumentStore::with_document(ANALYTICS_STORAGE_KEY, document),
    ));
    let analytics = StartupAnalytics::load(shared, "linux", 5_000.0);
    assert_eq!(analytics.service().data().device_id, "device-fixture");
    assert_eq!(analytics.service().data().total_launches, 4);
    assert_eq!(analytics.service().data().songs_played, 8);
}
