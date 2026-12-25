use std::collections::BTreeMap;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use lilt::error::{AppError, AppResult};
use lilt::model::catalog::{PaginatedSongsResult, PlaylistDetail};
use lilt::model::song::Platform;
use lilt::music_api::search::{
    DetailRequest, ProviderFuture, SearchCache, SearchProvider, playlist_detail_cache_key,
};
use lilt::services::online_playlist_refresh::{
    ConcreteOnlinePlaylistFetcher, OnlinePlaylistFetcher, fetch_imported_online_playlist,
};
use lilt::services::online_playlists::ImportOptions;
use serde_json::Value;

#[derive(Default)]
struct FixtureCache(BTreeMap<String, Value>);

impl SearchCache for FixtureCache {
    fn lookup(&self, key: &str) -> Option<Value> {
        self.0.get(key).cloned()
    }

    fn store(&mut self, key: &str, value: Value) {
        self.0.insert(key.to_owned(), value);
    }

    fn remove(&mut self, key: &str) {
        self.0.remove(key);
    }
}

struct FixtureProvider {
    complete: AppResult<Option<PlaylistDetail>>,
    pages: BTreeMap<u64, AppResult<PaginatedSongsResult>>,
    supports_page: bool,
    complete_calls: Arc<AtomicUsize>,
    page_calls: Arc<AtomicUsize>,
}

impl SearchProvider for FixtureProvider {
    fn playlist_detail<'a>(
        &'a self,
        _request: &'a DetailRequest,
    ) -> ProviderFuture<'a, Option<PlaylistDetail>> {
        self.complete_calls.fetch_add(1, Ordering::SeqCst);
        let result = self.complete.clone();
        Box::pin(async move { result })
    }

    fn playlist_detail_page<'a>(
        &'a self,
        _request: &'a DetailRequest,
        page: u64,
    ) -> ProviderFuture<'a, PaginatedSongsResult> {
        self.page_calls.fetch_add(1, Ordering::SeqCst);
        if !self.supports_page {
            return Box::pin(async {
                Err(AppError::Platform(
                    "Playlist detail pagination is not supported by this provider".to_owned(),
                ))
            });
        }
        let result = self
            .pages
            .get(&page)
            .cloned()
            .unwrap_or_else(|| Err(AppError::Network(format!("missing page {page}"))));
        Box::pin(async move { result })
    }
}

fn page_one() -> PaginatedSongsResult {
    serde_json::from_str(include_str!("fixtures/online_playlist_service/page1.json"))
        .expect("playlist page fixture")
}

fn page_two() -> PaginatedSongsResult {
    serde_json::from_str(include_str!("fixtures/online_playlist_service/page2.json"))
        .expect("playlist page fixture")
}

fn provider_with_pages() -> FixtureProvider {
    FixtureProvider {
        // Mirrors the production adapter, whose detail convenience method is
        // only page one. The concrete service must aggregate via page detail.
        complete: Ok(Some(complete_detail())),
        pages: BTreeMap::from([(1, Ok(page_one())), (2, Ok(page_two()))]),
        supports_page: true,
        complete_calls: Arc::new(AtomicUsize::new(0)),
        page_calls: Arc::new(AtomicUsize::new(0)),
    }
}

fn complete_detail() -> PlaylistDetail {
    let page = page_one();
    let mut detail = page.info.clone().expect("detail info fixture");
    detail.cover = "https://example.test/music/api?type=pic&source=qq&id=42".to_owned();
    detail.songs = page.songs;
    detail
}

#[tokio::test]
async fn paginated_fetch_dedupes_songs_falls_back_to_song_cover_and_caches_detail() {
    let provider = provider_with_pages();
    let complete_calls = provider.complete_calls.clone();
    let page_calls = provider.page_calls.clone();
    let mut cache = FixtureCache::default();
    let mut fetcher = ConcreteOnlinePlaylistFetcher::new(&provider, &mut cache);

    let detail = fetcher
        .fetch_detail(Platform::Qq, " 42 ")
        .await
        .expect("paged detail")
        .expect("detail exists");
    assert_eq!(detail.id, "42");
    assert_eq!(detail.songs.len(), 2);
    assert_eq!(detail.cover, "https://img.example/s1.jpg");
    assert_eq!(complete_calls.load(Ordering::SeqCst), 0);
    assert_eq!(page_calls.load(Ordering::SeqCst), 2);

    let calls_before_cache_hit = page_calls.load(Ordering::SeqCst);
    let detail_again = fetcher
        .fetch_detail(Platform::Qq, "42")
        .await
        .expect("cache hit")
        .expect("detail exists");
    assert_eq!(detail_again.songs, detail.songs);
    assert_eq!(page_calls.load(Ordering::SeqCst), calls_before_cache_hit);
    assert!(
        cache
            .0
            .contains_key(&playlist_detail_cache_key(&Platform::Qq, "42"))
    );
}

#[tokio::test]
async fn provider_errors_are_preserved_and_failures_are_not_cached() {
    let provider = FixtureProvider {
        complete: Err(AppError::Network("offline".to_owned())),
        pages: BTreeMap::new(),
        supports_page: false,
        complete_calls: Arc::new(AtomicUsize::new(0)),
        page_calls: Arc::new(AtomicUsize::new(0)),
    };
    let complete_calls = provider.complete_calls.clone();
    let mut cache = FixtureCache::default();
    let mut fetcher = ConcreteOnlinePlaylistFetcher::new(&provider, &mut cache);
    let error = fetcher
        .fetch_detail(Platform::Qq, "42")
        .await
        .expect_err("network error");
    assert_eq!(error, "offline");
    assert_eq!(complete_calls.load(Ordering::SeqCst), 1);
    assert!(cache.0.is_empty());
}

#[tokio::test]
async fn force_bypasses_complete_detail_cache_and_import_builds_stable_record() {
    let provider = FixtureProvider {
        complete: Ok(Some(complete_detail())),
        pages: BTreeMap::new(),
        supports_page: false,
        complete_calls: Arc::new(AtomicUsize::new(0)),
        page_calls: Arc::new(AtomicUsize::new(0)),
    };
    let complete_calls = provider.complete_calls.clone();
    let mut cache = FixtureCache::default();
    let key = playlist_detail_cache_key(&Platform::Qq, "42");
    cache.store(
        &key,
        serde_json::json!({
            "id": "42",
            "name": "Cached",
            "description": "",
            "cover": "https://img.example/cached.jpg",
            "author": "",
            "songs": [],
            "platform": "qq"
        }),
    );
    let mut fetcher = ConcreteOnlinePlaylistFetcher::new(&provider, &mut cache);
    let cached = fetcher
        .fetch_detail(Platform::Qq, "42")
        .await
        .expect("cache hit")
        .expect("cached detail");
    assert_eq!(cached.name, "Cached");
    assert_eq!(complete_calls.load(Ordering::SeqCst), 0);

    fetcher.set_force(true);
    let imported = fetch_imported_online_playlist(
        &mut fetcher,
        Platform::Qq,
        " 42 ",
        &ImportOptions::default(),
        "2026-12-25T00:00:00Z",
    )
    .await
    .expect("forced fetch")
    .expect("import result");
    assert_eq!(complete_calls.load(Ordering::SeqCst), 1);
    assert_eq!(imported.playlist.id, "online_qq_42");
    assert_eq!(imported.playlist.song_count, 1);
    assert_eq!(
        imported.playlist.cover.as_deref(),
        Some("https://img.example/s1.jpg")
    );
}

#[tokio::test]
async fn cancellation_happens_before_provider_and_import_trims_empty_inputs() {
    let provider = provider_with_pages();
    let complete_calls = provider.complete_calls.clone();
    let mut cache = FixtureCache::default();
    let mut fetcher = ConcreteOnlinePlaylistFetcher::new(&provider, &mut cache);
    let cancellation = fetcher.cancellation();
    cancellation.cancel();
    let error = fetcher
        .fetch_detail(Platform::Qq, "42")
        .await
        .expect_err("cancelled fetch");
    assert_eq!(error, "Operation cancelled");
    assert_eq!(complete_calls.load(Ordering::SeqCst), 0);

    let result = fetch_imported_online_playlist(
        &mut fetcher,
        Platform::Qq,
        "  ",
        &ImportOptions::default(),
        "2026-12-25T00:00:00Z",
    )
    .await
    .expect("empty input is a no-op");
    assert!(result.is_none());
}
