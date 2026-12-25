use std::collections::BTreeMap;

use lilt::error::{AppError, AppResult};
use lilt::model::song::{Platform, Song};
use lilt::music_api::search::{
    DetailRequest, OnlineSearchService, ProviderFuture, ProviderPage, SearchCache, SearchKind,
    SearchProvider, SearchRequest, album_detail_cache_key, normalize_page,
    playlist_detail_cache_key, search_cache_key, songs_result,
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

struct FixtureProvider {
    songs: AppResult<ProviderPage<Song>>,
}

impl SearchProvider for FixtureProvider {
    fn search_songs<'a>(
        &'a self,
        _request: &'a SearchRequest,
    ) -> ProviderFuture<'a, ProviderPage<Song>> {
        let result = self.songs.clone();
        Box::pin(async move { result })
    }
}

fn song(id: &str) -> Song {
    Song {
        id: id.to_owned(),
        name: id.to_owned(),
        artist: "artist".to_owned(),
        artists: None,
        album: "album".to_owned(),
        album_id: None,
        duration: 1.0,
        cover: None,
        url: None,
        lrc: None,
        platform: lilt::model::song::SongPlatform::Qq,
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

#[test]
fn cache_keys_match_legacy_search_and_detail_names() {
    assert_eq!(
        search_cache_key(SearchKind::Songs, Some(&Platform::Qq), "hello", 2, 10),
        "search-songsV2-qq-hello-10-2"
    );
    assert_eq!(
        album_detail_cache_key(&Platform::Netease, "a1"),
        "albumDetail-netease-a1"
    );
    assert_eq!(
        playlist_detail_cache_key(&Platform::Kuwo, "p1"),
        "playlistDetail-kuwo-p1"
    );
}

#[test]
fn pagination_normalises_missing_provider_metadata() {
    let page = ProviderPage::new(vec![1, 2], 0, 0, 0);
    let page = normalize_page(3, 2, page);
    assert_eq!(page.page, 3);
    assert_eq!(page.limit, 2);
    assert!(page.has_more);
}

#[tokio::test]
async fn search_maps_provider_failure_to_empty_and_caches_success_only() {
    let service = OnlineSearchService;
    let mut cache = FixtureCache::default();
    let failed = FixtureProvider {
        songs: Err(AppError::Network("offline".to_owned())),
    };
    let result = service
        .search_songs(&failed, &mut cache, Platform::Qq, "title", 20, 1)
        .await;
    assert!(result.songs.is_empty());
    assert!(cache.0.is_empty());

    let success = FixtureProvider {
        songs: Ok(ProviderPage::new(vec![song("one")], 1, 1, 20)),
    };
    let result = service
        .search_songs(&success, &mut cache, Platform::Qq, "title", 20, 1)
        .await;
    assert_eq!(result.songs[0].id, "one");
    assert_eq!(cache.0.len(), 1);
}

#[test]
fn song_mapping_keeps_result_total_when_items_are_present_without_total() {
    let mapped = songs_result(ProviderPage::new(vec![song("one")], 0, 1, 20), 1, 20);
    assert_eq!(mapped.total, 1);
}

#[test]
fn provider_request_trims_search_keyword_but_rejects_blank() {
    let request = SearchRequest::new(Platform::Migu, "  song ", 1, 20).unwrap();
    assert_eq!(request.keyword, "song");
    assert!(SearchRequest::new(Platform::Migu, "\t", 1, 20).is_none());
    assert_eq!(DetailRequest::new(Platform::Migu, " id ").unwrap().id, "id");
}
