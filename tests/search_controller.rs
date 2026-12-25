use std::collections::BTreeMap;
use std::sync::Arc;

use lilt::domain::dislike_rules::parse_dislike_rules;
use lilt::model::catalog::{Album, PlaylistSummary};
use lilt::model::song::{Platform, Song, SongPlatform};
use lilt::music_api::search::{
    OnlineSearchService, ProviderFuture, ProviderPage, SearchCache, SearchCategory,
    SearchController, SearchControllerState, SearchExecutionStatus, SearchPlatformFilter,
    SearchProvider, SearchRequest,
};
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

#[derive(Clone)]
struct FixtureProvider {
    invalidate_request: Option<Arc<SearchController>>,
}

impl FixtureProvider {
    fn platform_name(platform: &Platform) -> &'static str {
        match platform {
            Platform::Netease => "netease",
            Platform::Qq => "qq",
            Platform::Kuwo => "kuwo",
            Platform::Kugou => "kugou",
            Platform::Migu => "migu",
        }
    }

    fn song(platform: &Platform, page: u64, name: &str) -> Song {
        let song_platform = match platform {
            Platform::Netease => SongPlatform::Netease,
            Platform::Qq => SongPlatform::Qq,
            Platform::Kuwo => SongPlatform::Kuwo,
            Platform::Kugou => SongPlatform::Kugou,
            Platform::Migu => SongPlatform::Migu,
        };
        Song {
            id: format!("{}-{page}", Self::platform_name(platform)),
            name: name.to_owned(),
            artist: "artist".to_owned(),
            artists: None,
            album: "album".to_owned(),
            album_id: None,
            duration: 1.0,
            cover: None,
            url: None,
            lrc: None,
            platform: song_platform,
            quality: None,
            lx: None,
            local_path: None,
            local_folder: None,
            local_file_size: None,
            local_modified_at: None,
            local_track_no: None,
            local_disc_no: None,
            replay_gain: None,
        }
    }

    fn album(platform: &Platform, page: u64) -> Album {
        Album {
            id: format!("{}-{page}", Self::platform_name(platform)),
            name: "album".to_owned(),
            artist: "artist".to_owned(),
            artist_id: None,
            cover: None,
            release_date: None,
            songs: None,
            platform: platform.clone(),
        }
    }

    fn playlist(platform: &Platform, page: u64) -> PlaylistSummary {
        PlaylistSummary {
            id: format!("{}-{page}", Self::platform_name(platform)),
            name: "playlist".to_owned(),
            creator: None,
            cover: None,
            track_count: None,
            play_count: None,
            platform: platform.clone(),
        }
    }
}

impl SearchProvider for FixtureProvider {
    fn search_songs<'a>(
        &'a self,
        request: &'a SearchRequest,
    ) -> ProviderFuture<'a, ProviderPage<Song>> {
        let invalidator = self.invalidate_request.clone();
        let request = request.clone();
        Box::pin(async move {
            if let Some(controller) = invalidator {
                controller.begin_request();
            }
            let name = if request.keyword == "blocked" {
                "blocked"
            } else {
                "allowed"
            };
            Ok(ProviderPage::new(
                vec![FixtureProvider::song(&request.platform, request.page, name)],
                16,
                request.page,
                request.limit,
            ))
        })
    }

    fn search_albums<'a>(
        &'a self,
        request: &'a SearchRequest,
    ) -> ProviderFuture<'a, ProviderPage<Album>> {
        let request = request.clone();
        Box::pin(async move {
            Ok(ProviderPage::new(
                vec![FixtureProvider::album(&request.platform, request.page)],
                16,
                request.page,
                request.limit,
            ))
        })
    }

    fn search_playlists<'a>(
        &'a self,
        request: &'a SearchRequest,
    ) -> ProviderFuture<'a, ProviderPage<PlaylistSummary>> {
        let request = request.clone();
        Box::pin(async move {
            Ok(ProviderPage::new(
                vec![FixtureProvider::playlist(&request.platform, request.page)],
                16,
                request.page,
                request.limit,
            ))
        })
    }
}

#[tokio::test]
async fn aggregate_song_pages_append_and_preserve_has_more() {
    let controller = SearchController::new();
    let service = OnlineSearchService;
    let provider = FixtureProvider {
        invalidate_request: None,
    };
    let mut cache = FixtureCache::default();
    let mut state = SearchControllerState::default();
    let request_id = controller.begin_search(
        &mut state,
        "query",
        SearchPlatformFilter::All,
        SearchCategory::Songs,
        1,
    );

    let first = controller
        .search_songs_into(
            &service,
            &provider,
            &mut state,
            &parse_dislike_rules(""),
            &mut cache,
            request_id,
            SearchPlatformFilter::All,
            "query",
            1,
        )
        .await;
    assert!(matches!(first.status, SearchExecutionStatus::Applied(true)));
    assert_eq!(state.songs.len(), 5);
    assert!(state.has_more);

    let second = controller
        .search_songs_into(
            &service,
            &provider,
            &mut state,
            &parse_dislike_rules(""),
            &mut cache,
            request_id,
            SearchPlatformFilter::All,
            "query",
            2,
        )
        .await;
    assert!(matches!(
        second.status,
        SearchExecutionStatus::Applied(true)
    ));
    assert_eq!(state.songs.len(), 10);
    assert!(!state.has_more);
}

#[tokio::test]
async fn aggregate_album_and_playlist_pages_append() {
    let controller = SearchController::new();
    let service = OnlineSearchService;
    let provider = FixtureProvider {
        invalidate_request: None,
    };
    let mut cache = FixtureCache::default();

    let mut albums = SearchControllerState::default();
    let album_request = controller.begin_search(
        &mut albums,
        "query",
        SearchPlatformFilter::All,
        SearchCategory::Albums,
        1,
    );
    for page in 1..=2 {
        controller
            .search_albums_into(
                &service,
                &provider,
                &mut albums,
                &mut cache,
                album_request,
                SearchPlatformFilter::All,
                "query",
                page,
            )
            .await;
    }
    assert_eq!(albums.albums.len(), 10);
    assert!(!albums.has_more);

    let mut playlists = SearchControllerState::default();
    let playlist_request = controller.begin_search(
        &mut playlists,
        "query",
        SearchPlatformFilter::All,
        SearchCategory::Playlists,
        1,
    );
    for page in 1..=2 {
        controller
            .search_playlists_into(
                &service,
                &provider,
                &mut playlists,
                &mut cache,
                playlist_request,
                SearchPlatformFilter::All,
                "query",
                page,
            )
            .await;
    }
    assert_eq!(playlists.playlists.len(), 10);
    assert!(!playlists.has_more);
}

#[tokio::test]
async fn stale_song_results_do_not_replace_existing_state() {
    let controller = Arc::new(SearchController::new());
    let request_id = controller.begin_request();
    let service = OnlineSearchService;
    let provider = FixtureProvider {
        invalidate_request: Some(controller.clone()),
    };
    let mut cache = FixtureCache::default();
    let mut state = SearchControllerState::default();
    state
        .songs
        .push(FixtureProvider::song(&Platform::Qq, 9, "existing"));

    let result = controller
        .search_songs_into(
            &service,
            &provider,
            &mut state,
            &parse_dislike_rules(""),
            &mut cache,
            request_id,
            SearchPlatformFilter::Single(Platform::Qq),
            "query",
            1,
        )
        .await;

    assert!(matches!(result.status, SearchExecutionStatus::Stale));
    assert_eq!(state.songs.len(), 1);
    assert_eq!(state.songs[0].id, "qq-9");
}

#[tokio::test]
async fn dislike_filter_and_history_are_applied_by_the_search_controller() {
    let controller = SearchController::new();
    let service = OnlineSearchService;
    let provider = FixtureProvider {
        invalidate_request: None,
    };
    let mut cache = FixtureCache::default();
    let mut state = SearchControllerState::default();
    let request_id = controller.begin_search(
        &mut state,
        " blocked ",
        SearchPlatformFilter::Single(Platform::Qq),
        SearchCategory::Songs,
        1,
    );

    let result = controller
        .search_songs_into(
            &service,
            &provider,
            &mut state,
            &parse_dislike_rules("blocked"),
            &mut cache,
            request_id,
            SearchPlatformFilter::Single(Platform::Qq),
            " blocked ",
            1,
        )
        .await;

    assert!(matches!(
        result.status,
        SearchExecutionStatus::Applied(false)
    ));
    assert!(state.songs.is_empty());
    assert_eq!(state.history, ["blocked"]);
    assert_eq!(state.total, 16);
}

#[test]
fn history_keeps_twenty_normalized_distinct_queries() {
    let mut state = SearchControllerState::default();
    for index in 0..25 {
        state.add_history(&format!(" query  {index} "));
    }
    state.add_history(" query 24 ");

    assert_eq!(state.history.len(), 20);
    assert_eq!(state.history[0], "query 24");
    assert_eq!(state.history[19], "query 5");
}

#[test]
fn has_more_prefers_all_page_then_total_then_returned_count() {
    use lilt::music_api::search::{ProviderPage, normalize_page};

    assert!(
        normalize_page(
            1,
            20,
            ProviderPage::new(vec![1], 100, 2, 20).with_all_page(Some(3))
        )
        .has_more
    );
    assert!(
        !normalize_page(
            3,
            20,
            ProviderPage::new(vec![1], 1_000, 3, 20).with_all_page(Some(3))
        )
        .has_more
    );
    assert!(normalize_page(2, 20, ProviderPage::new(vec![1], 41, 2, 20)).has_more);
    assert!(!normalize_page(2, 20, ProviderPage::new(vec![1], 40, 2, 20)).has_more);
    assert!(normalize_page(1, 2, ProviderPage::new(vec![1, 2], 0, 1, 2)).has_more);
    assert!(!normalize_page(1, 2, ProviderPage::new(vec![1], 0, 1, 2)).has_more);
}
