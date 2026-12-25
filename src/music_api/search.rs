//! Shared orchestration for the online search and catalogue detail APIs.
//!
//! Platform adapters only need to implement [`SearchProvider`].  This module owns the
//! behaviour which used to live in `services/api.ts`: query normalisation, cache keys,
//! pagination metadata and the distinction between recoverable search failures and
//! detail-page failures.  The actual HTTP/signing code intentionally stays in each
//! platform provider.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::cache::{CacheKeyPart, cache_key};
use crate::domain::dislike_rules::{DislikeRuleSet, filter_disliked_songs};
use crate::domain::search_history::SearchHistory;
use crate::error::{AppError, AppResult};
use crate::model::catalog::{
    Album, AlbumDetail, PaginatedSongsResult, PlaylistDetail, PlaylistSummary, SearchResult,
};
use crate::model::song::{Platform, Song};

/// A boxed provider future keeps the provider contract usable without an async-trait
/// dependency and allows each platform adapter to use its own async implementation.
///
/// Native targets require `Send` so providers can run on the Tokio runtime;
/// browser (`wasm32`) futures are single-threaded (`gloo-net`/`fetch` futures
/// are `!Send`) and are executed on the WebView's event loop.
#[cfg(not(target_arch = "wasm32"))]
pub type ProviderFuture<'a, T> = Pin<Box<dyn Future<Output = AppResult<T>> + Send + 'a>>;
#[cfg(target_arch = "wasm32")]
pub type ProviderFuture<'a, T> = Pin<Box<dyn Future<Output = AppResult<T>> + 'a>>;

/// Search categories used in the legacy cache key and provider routing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SearchKind {
    Songs,
    Albums,
    Playlists,
    Aggregate,
}

impl SearchKind {
    pub const fn cache_segment(self) -> &'static str {
        match self {
            Self::Songs => "songsV2",
            Self::Albums => "albums",
            Self::Playlists => "playlists",
            Self::Aggregate => "aggregate",
        }
    }
}

/// Normalised page request shared by all search providers.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SearchRequest {
    pub platform: Platform,
    pub keyword: String,
    pub page: u64,
    pub limit: u64,
}

impl SearchRequest {
    /// Trims the keyword and rejects an empty query.  Page and limit are kept as
    /// supplied so the provider can preserve its established defaults.
    pub fn new(platform: Platform, keyword: &str, page: u64, limit: u64) -> Option<Self> {
        let keyword = trim_javascript_whitespace(keyword);
        if keyword.is_empty() {
            return None;
        }
        Some(Self {
            platform,
            keyword: keyword.to_owned(),
            page,
            limit,
        })
    }
}

/// Detail request used by album/playlist providers.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DetailRequest {
    pub platform: Platform,
    pub id: String,
}

impl DetailRequest {
    pub fn new(platform: Platform, id: &str) -> Option<Self> {
        let id = trim_javascript_whitespace(id);
        if id.is_empty() {
            return None;
        }
        Some(Self {
            platform,
            id: id.to_owned(),
        })
    }
}

/// A paged provider response before it is mapped to the public DTOs.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProviderPage<T> {
    pub items: Vec<T>,
    pub total: u64,
    pub page: u64,
    pub limit: u64,
    /// Some providers report a page count rather than a total item count.
    pub all_page: Option<u64>,
}

impl<T> ProviderPage<T> {
    pub fn new(items: Vec<T>, total: u64, page: u64, limit: u64) -> Self {
        Self {
            items,
            total,
            page,
            limit,
            all_page: None,
        }
    }

    pub fn with_all_page(mut self, all_page: Option<u64>) -> Self {
        self.all_page = all_page;
        self
    }
}

/// The result shape used for album and playlist searches.  Songs use the shared
/// [`SearchResult`] DTO from the model module for wire compatibility.
#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumSearchResult {
    pub albums: Vec<Album>,
    pub has_more: bool,
    pub total: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistSearchResult {
    pub playlists: Vec<PlaylistSummary>,
    pub has_more: bool,
    pub total: u64,
}

pub type SearchAlbumsResult = AlbumSearchResult;
pub type SearchPlaylistsResult = PlaylistSearchResult;

/// Aggregate page DTOs keep the legacy aggregate DTO untouched while carrying
/// page-level and per-platform `hasMore` metadata for the search controller.
#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AggregateSongsPageBucket {
    pub platform: Platform,
    pub songs: Vec<Song>,
    pub has_more: bool,
    pub total: u64,
}

#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AggregateSongsPage {
    pub keyword: String,
    pub total: u64,
    pub has_more: bool,
    pub results: Vec<AggregateSongsPageBucket>,
}

#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AggregateAlbumsPageBucket {
    pub platform: Platform,
    pub albums: Vec<Album>,
    pub has_more: bool,
    pub total: u64,
}

#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AggregateAlbumsPage {
    pub keyword: String,
    pub total: u64,
    pub has_more: bool,
    pub results: Vec<AggregateAlbumsPageBucket>,
}

#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AggregatePlaylistsPageBucket {
    pub platform: Platform,
    pub playlists: Vec<PlaylistSummary>,
    pub has_more: bool,
    pub total: u64,
}

#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AggregatePlaylistsPage {
    pub keyword: String,
    pub total: u64,
    pub has_more: bool,
    pub results: Vec<AggregatePlaylistsPageBucket>,
}

/// Generic page metadata after provider values have been normalised.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NormalizedPage<T> {
    pub items: Vec<T>,
    pub total: u64,
    pub page: u64,
    pub limit: u64,
    pub has_more: bool,
}

/// Cache hooks are deliberately value based.  The application cache can decide
/// its own TTL/eviction policy while this module remains deterministic and easy to
/// exercise with an in-memory fixture.
pub trait SearchCache {
    fn lookup(&self, key: &str) -> Option<Value>;
    fn store(&mut self, key: &str, value: Value);
    fn remove(&mut self, key: &str);
}

/// Result of a request issued through [`SearchController`].  A stale or
/// cancelled request is deliberately not represented as an empty search result:
/// callers can keep displaying the newer page while the old provider future
/// finishes in the background.
#[derive(Clone, Debug, PartialEq)]
pub enum SearchExecutionStatus<T> {
    Applied(T),
    Stale,
    Cancelled,
    Failed(AppError),
}

#[derive(Clone, Debug, PartialEq)]
pub struct SearchExecution<T> {
    pub request_id: SearchRequestId,
    pub status: SearchExecutionStatus<T>,
}

impl<T> SearchExecution<T> {
    pub fn applied(request_id: SearchRequestId, value: T) -> Self {
        Self {
            request_id,
            status: SearchExecutionStatus::Applied(value),
        }
    }

    pub fn stale(request_id: SearchRequestId) -> Self {
        Self {
            request_id,
            status: SearchExecutionStatus::Stale,
        }
    }

    pub fn cancelled(request_id: SearchRequestId) -> Self {
        Self {
            request_id,
            status: SearchExecutionStatus::Cancelled,
        }
    }

    pub fn failed(request_id: SearchRequestId, error: AppError) -> Self {
        Self {
            request_id,
            status: SearchExecutionStatus::Failed(error),
        }
    }

    pub fn is_applied(&self) -> bool {
        matches!(&self.status, SearchExecutionStatus::Applied(_))
    }
}

/// Monotonic identity assigned to each search operation.  The id is carried
/// through the async provider call and must match the controller's latest active
/// id before a result can be applied.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct SearchRequestId(pub u64);

impl SearchRequestId {
    pub const fn value(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SearchRequestState {
    Current,
    Stale,
    Cancelled,
}

#[derive(Debug)]
struct SearchSequence {
    next: AtomicU64,
    active: AtomicU64,
    cancelled: AtomicU64,
}

/// Search orchestration independent of a UI shell.  It owns only request
/// sequencing; provider/cache lifetimes remain with the caller, which keeps the
/// controller usable on both native and WASM targets.
#[derive(Clone, Debug)]
pub struct SearchController {
    sequence: Arc<SearchSequence>,
}

impl Default for SearchController {
    fn default() -> Self {
        Self::new()
    }
}

impl SearchController {
    pub fn new() -> Self {
        Self {
            sequence: Arc::new(SearchSequence {
                next: AtomicU64::new(1),
                active: AtomicU64::new(0),
                cancelled: AtomicU64::new(0),
            }),
        }
    }

    /// Start a request and make every earlier request stale.
    pub fn begin_request(&self) -> SearchRequestId {
        let id = self.sequence.next.fetch_add(1, Ordering::SeqCst);
        let id = if id == 0 {
            self.sequence.next.fetch_add(1, Ordering::SeqCst)
        } else {
            id
        };
        self.sequence.cancelled.store(0, Ordering::SeqCst);
        self.sequence.active.store(id, Ordering::SeqCst);
        SearchRequestId(id)
    }

    /// Alias used by callers that model the request as a token.
    pub fn start_request(&self) -> SearchRequestId {
        self.begin_request()
    }

    pub fn request_state(&self, request_id: SearchRequestId) -> SearchRequestState {
        if self.sequence.cancelled.load(Ordering::SeqCst) == request_id.0 {
            return SearchRequestState::Cancelled;
        }
        if self.sequence.active.load(Ordering::SeqCst) == request_id.0 {
            return SearchRequestState::Current;
        }
        SearchRequestState::Stale
    }

    pub fn is_current(&self, request_id: SearchRequestId) -> bool {
        self.request_state(request_id) == SearchRequestState::Current
    }

    /// Cancel only the active request.  Cancelling an already stale request is a
    /// no-op and cannot invalidate the newer operation.
    pub fn cancel(&self, request_id: SearchRequestId) -> bool {
        if self.sequence.active.load(Ordering::SeqCst) != request_id.0 {
            return false;
        }
        self.sequence
            .cancelled
            .store(request_id.0, Ordering::SeqCst);
        self.sequence.active.store(0, Ordering::SeqCst);
        true
    }

    pub fn cancel_request(&self, request_id: SearchRequestId) -> bool {
        self.cancel(request_id)
    }

    fn execution<T>(&self, request_id: SearchRequestId, value: T) -> SearchExecution<T> {
        match self.request_state(request_id) {
            SearchRequestState::Current => SearchExecution::applied(request_id, value),
            SearchRequestState::Cancelled => SearchExecution::cancelled(request_id),
            SearchRequestState::Stale => SearchExecution::stale(request_id),
        }
    }

    pub fn begin_search(
        &self,
        state: &mut SearchControllerState,
        query: &str,
        platform: SearchPlatformFilter,
        category: SearchCategory,
        page: u64,
    ) -> SearchRequestId {
        let id = self.begin_request();
        state.begin(query, platform, category, page);
        id
    }

    /// Execute a single-platform song search.  The service retains its legacy
    /// recoverable-error mapping (an empty result); stale/cancelled responses are
    /// dropped after the provider future resolves.
    #[allow(clippy::too_many_arguments)]
    pub async fn search_songs_with_request<P: SearchProvider + ?Sized>(
        &self,
        service: &OnlineSearchService,
        provider: &P,
        cache: &mut dyn SearchCache,
        request_id: SearchRequestId,
        platform: Platform,
        keyword: &str,
        limit: u64,
        page: u64,
    ) -> SearchExecution<SearchResult> {
        if self.request_state(request_id) != SearchRequestState::Current {
            return self.execution(request_id, empty_songs_result());
        }
        let result = service
            .search_songs(provider, cache, platform, keyword, limit, page)
            .await;
        self.execution(request_id, result)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn search_albums_with_request<P: SearchProvider + ?Sized>(
        &self,
        service: &OnlineSearchService,
        provider: &P,
        cache: &mut dyn SearchCache,
        request_id: SearchRequestId,
        platform: Platform,
        keyword: &str,
        limit: u64,
        page: u64,
    ) -> SearchExecution<AlbumSearchResult> {
        if self.request_state(request_id) != SearchRequestState::Current {
            return self.execution(request_id, empty_albums_result());
        }
        let result = service
            .search_albums(provider, cache, platform, keyword, limit, page)
            .await;
        self.execution(request_id, result)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn search_playlists_with_request<P: SearchProvider + ?Sized>(
        &self,
        service: &OnlineSearchService,
        provider: &P,
        cache: &mut dyn SearchCache,
        request_id: SearchRequestId,
        platform: Platform,
        keyword: &str,
        limit: u64,
        page: u64,
    ) -> SearchExecution<PlaylistSearchResult> {
        if self.request_state(request_id) != SearchRequestState::Current {
            return self.execution(request_id, empty_playlists_result());
        }
        let result = service
            .search_playlists(provider, cache, platform, keyword, limit, page)
            .await;
        self.execution(request_id, result)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn aggregate_songs_with_request(
        &self,
        service: &OnlineSearchService,
        providers: &[(Platform, &dyn SearchProvider)],
        cache: &mut dyn SearchCache,
        request_id: SearchRequestId,
        keyword: &str,
        limit: u64,
        page: u64,
    ) -> SearchExecution<AggregateSongsPage> {
        if self.request_state(request_id) != SearchRequestState::Current {
            return self.execution(request_id, empty_aggregate_songs_page());
        }
        let result = service
            .aggregate_songs_page(providers, cache, keyword, limit, page)
            .await;
        self.execution(request_id, result)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn aggregate_albums_with_request(
        &self,
        service: &OnlineSearchService,
        providers: &[(Platform, &dyn SearchProvider)],
        cache: &mut dyn SearchCache,
        request_id: SearchRequestId,
        keyword: &str,
        limit: u64,
        page: u64,
    ) -> SearchExecution<AggregateAlbumsPage> {
        if self.request_state(request_id) != SearchRequestState::Current {
            return self.execution(request_id, empty_aggregate_albums_page());
        }
        let result = service
            .aggregate_albums_page(providers, cache, keyword, limit, page)
            .await;
        self.execution(request_id, result)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn aggregate_playlists_with_request(
        &self,
        service: &OnlineSearchService,
        providers: &[(Platform, &dyn SearchProvider)],
        cache: &mut dyn SearchCache,
        request_id: SearchRequestId,
        keyword: &str,
        limit: u64,
        page: u64,
    ) -> SearchExecution<AggregatePlaylistsPage> {
        if self.request_state(request_id) != SearchRequestState::Current {
            return self.execution(request_id, empty_aggregate_playlists_page());
        }
        let result = service
            .aggregate_playlists_page(providers, cache, keyword, limit, page)
            .await;
        self.execution(request_id, result)
    }
}

pub const ALL_SEARCH_PLATFORMS: [Platform; 5] = [
    Platform::Netease,
    Platform::Qq,
    Platform::Kuwo,
    Platform::Kugou,
    Platform::Migu,
];

pub const ALL_PLATFORM_SEARCH_LIMIT: u64 = 8;
pub const SINGLE_PLATFORM_SEARCH_LIMIT: u64 = 20;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SearchCategory {
    #[default]
    Songs,
    Albums,
    Playlists,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum SearchPlatformFilter {
    #[default]
    All,
    Single(Platform),
}

impl SearchPlatformFilter {
    pub const fn limit(&self) -> u64 {
        match self {
            Self::All => ALL_PLATFORM_SEARCH_LIMIT,
            Self::Single(_) => SINGLE_PLATFORM_SEARCH_LIMIT,
        }
    }

    pub fn platform(&self) -> Option<Platform> {
        match self {
            Self::All => None,
            Self::Single(platform) => Some(platform.clone()),
        }
    }
}

/// Mutable result state used by non-UI callers (and suitable for a UI adapter).
/// Page two and later are appended; page one replaces the previous category.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SearchControllerState {
    pub query: String,
    pub history: Vec<String>,
    pub platform: SearchPlatformFilter,
    pub category: SearchCategory,
    pub page: u64,
    pub is_searching: bool,
    pub has_more: bool,
    pub songs: Vec<Song>,
    pub albums: Vec<Album>,
    pub playlists: Vec<PlaylistSummary>,
    pub total: u64,
    pub error: Option<String>,
}

impl SearchControllerState {
    pub fn begin(
        &mut self,
        query: &str,
        platform: SearchPlatformFilter,
        category: SearchCategory,
        page: u64,
    ) {
        self.query = trim_javascript_whitespace(query).to_owned();
        self.platform = platform;
        self.category = category;
        self.page = page.max(1);
        self.is_searching = true;
        self.error = None;
        if self.page == 1 {
            self.songs.clear();
            self.albums.clear();
            self.playlists.clear();
            self.total = 0;
            self.has_more = false;
        }
    }

    pub fn add_history(&mut self, query: &str) {
        let mut history = SearchHistory::from_queries(self.history.iter().cloned());
        history.add(query.to_owned());
        self.history = history.queries().to_vec();
    }

    pub fn reset_results(&mut self) {
        self.songs.clear();
        self.albums.clear();
        self.playlists.clear();
        self.total = 0;
        self.has_more = false;
        self.page = 1;
        self.error = None;
    }

    pub fn has_results(&self) -> bool {
        !self.songs.is_empty() || !self.albums.is_empty() || !self.playlists.is_empty()
    }

    pub fn show_songs(&mut self, result: SearchResult, rules: &DislikeRuleSet) {
        self.songs = filter_disliked_songs(&result.songs, rules)
            .into_iter()
            .cloned()
            .collect();
        self.total = result.total;
        self.has_more = result.has_more;
        self.albums.clear();
        self.playlists.clear();
    }

    pub fn append_songs(&mut self, result: SearchResult, rules: &DislikeRuleSet) {
        for song in filter_disliked_songs(&result.songs, rules) {
            if !self
                .songs
                .iter()
                .any(|existing| existing.id == song.id && existing.platform == song.platform)
            {
                self.songs.push(song.clone());
            }
        }
        self.total = result.total;
        self.has_more = result.has_more;
    }

    pub fn show_albums(&mut self, result: AlbumSearchResult) {
        self.albums = result.albums;
        self.total = result.total;
        self.has_more = result.has_more;
        self.songs.clear();
        self.playlists.clear();
    }

    pub fn append_albums(&mut self, result: AlbumSearchResult) {
        for album in result.albums {
            if !self
                .albums
                .iter()
                .any(|existing| existing.id == album.id && existing.platform == album.platform)
            {
                self.albums.push(album);
            }
        }
        self.total = result.total;
        self.has_more = result.has_more;
    }

    pub fn show_playlists(&mut self, result: PlaylistSearchResult) {
        self.playlists = result.playlists;
        self.total = result.total;
        self.has_more = result.has_more;
        self.songs.clear();
        self.albums.clear();
    }

    pub fn append_playlists(&mut self, result: PlaylistSearchResult) {
        for playlist in result.playlists {
            if !self.playlists.iter().any(|existing| {
                existing.id == playlist.id && existing.platform == playlist.platform
            }) {
                self.playlists.push(playlist);
            }
        }
        self.total = result.total;
        self.has_more = result.has_more;
    }
}

fn interleave_owned<T: Clone>(buckets: impl IntoIterator<Item = Vec<T>>) -> Vec<T> {
    let buckets = buckets.into_iter().collect::<Vec<_>>();
    let max_length = buckets.iter().map(Vec::len).max().unwrap_or(0);
    let mut merged = Vec::new();
    for index in 0..max_length {
        for bucket in &buckets {
            if let Some(item) = bucket.get(index) {
                merged.push(item.clone());
            }
        }
    }
    merged
}

impl SearchController {
    fn provider_list<P: SearchProvider>(provider: &P) -> Vec<(Platform, &dyn SearchProvider)> {
        ALL_SEARCH_PLATFORMS
            .iter()
            .cloned()
            .map(|platform| (platform, provider as &dyn SearchProvider))
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn search_songs_into<P: SearchProvider>(
        &self,
        service: &OnlineSearchService,
        provider: &P,
        state: &mut SearchControllerState,
        rules: &DislikeRuleSet,
        cache: &mut dyn SearchCache,
        request_id: SearchRequestId,
        platform: SearchPlatformFilter,
        keyword: &str,
        page: u64,
    ) -> SearchExecution<bool> {
        let page = page.max(1);
        if self.request_state(request_id) != SearchRequestState::Current {
            return self.execution(request_id, false);
        }
        state.query = trim_javascript_whitespace(keyword).to_owned();
        state.platform = platform.clone();
        state.category = SearchCategory::Songs;
        state.page = page;
        state.is_searching = true;
        state.error = None;
        if page == 1 {
            state.add_history(keyword);
        }
        let limit = platform.limit();
        let execution = match platform {
            SearchPlatformFilter::Single(platform) => {
                self.search_songs_with_request(
                    service, provider, cache, request_id, platform, keyword, limit, page,
                )
                .await
            }
            SearchPlatformFilter::All => {
                let providers = Self::provider_list(provider);
                self.aggregate_songs_with_request(
                    service, &providers, cache, request_id, keyword, limit, page,
                )
                .await
                .map_songs_result()
            }
        };
        match execution.status {
            SearchExecutionStatus::Applied(result) => {
                if page == 1 {
                    state.show_songs(result, rules);
                } else {
                    state.append_songs(result, rules);
                }
                state.is_searching = false;
                self.execution(request_id, state.has_results())
            }
            SearchExecutionStatus::Cancelled => {
                state.is_searching = false;
                SearchExecution::cancelled(request_id)
            }
            SearchExecutionStatus::Stale => SearchExecution::stale(request_id),
            SearchExecutionStatus::Failed(error) => {
                state.is_searching = false;
                state.error = Some(error.to_string());
                SearchExecution::failed(request_id, error)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn search_albums_into<P: SearchProvider>(
        &self,
        service: &OnlineSearchService,
        provider: &P,
        state: &mut SearchControllerState,
        cache: &mut dyn SearchCache,
        request_id: SearchRequestId,
        platform: SearchPlatformFilter,
        keyword: &str,
        page: u64,
    ) -> SearchExecution<bool> {
        let page = page.max(1);
        if self.request_state(request_id) != SearchRequestState::Current {
            return self.execution(request_id, false);
        }
        state.query = trim_javascript_whitespace(keyword).to_owned();
        state.platform = platform.clone();
        state.category = SearchCategory::Albums;
        state.page = page;
        state.is_searching = true;
        state.error = None;
        if page == 1 {
            state.add_history(keyword);
        }
        let limit = platform.limit();
        let execution = match platform {
            SearchPlatformFilter::Single(platform) => {
                self.search_albums_with_request(
                    service, provider, cache, request_id, platform, keyword, limit, page,
                )
                .await
            }
            SearchPlatformFilter::All => {
                let providers = Self::provider_list(provider);
                self.aggregate_albums_with_request(
                    service, &providers, cache, request_id, keyword, limit, page,
                )
                .await
                .map_albums_result()
            }
        };
        match execution.status {
            SearchExecutionStatus::Applied(result) => {
                if page == 1 {
                    state.show_albums(result);
                } else {
                    state.append_albums(result);
                }
                state.is_searching = false;
                self.execution(request_id, state.has_results())
            }
            SearchExecutionStatus::Cancelled => {
                state.is_searching = false;
                SearchExecution::cancelled(request_id)
            }
            SearchExecutionStatus::Stale => SearchExecution::stale(request_id),
            SearchExecutionStatus::Failed(error) => {
                state.is_searching = false;
                state.error = Some(error.to_string());
                SearchExecution::failed(request_id, error)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn search_playlists_into<P: SearchProvider>(
        &self,
        service: &OnlineSearchService,
        provider: &P,
        state: &mut SearchControllerState,
        cache: &mut dyn SearchCache,
        request_id: SearchRequestId,
        platform: SearchPlatformFilter,
        keyword: &str,
        page: u64,
    ) -> SearchExecution<bool> {
        let page = page.max(1);
        if self.request_state(request_id) != SearchRequestState::Current {
            return self.execution(request_id, false);
        }
        state.query = trim_javascript_whitespace(keyword).to_owned();
        state.platform = platform.clone();
        state.category = SearchCategory::Playlists;
        state.page = page;
        state.is_searching = true;
        state.error = None;
        if page == 1 {
            state.add_history(keyword);
        }
        let limit = platform.limit();
        let execution = match platform {
            SearchPlatformFilter::Single(platform) => {
                self.search_playlists_with_request(
                    service, provider, cache, request_id, platform, keyword, limit, page,
                )
                .await
            }
            SearchPlatformFilter::All => {
                let providers = Self::provider_list(provider);
                self.aggregate_playlists_with_request(
                    service, &providers, cache, request_id, keyword, limit, page,
                )
                .await
                .map_playlists_result()
            }
        };
        match execution.status {
            SearchExecutionStatus::Applied(result) => {
                if page == 1 {
                    state.show_playlists(result);
                } else {
                    state.append_playlists(result);
                }
                state.is_searching = false;
                self.execution(request_id, state.has_results())
            }
            SearchExecutionStatus::Cancelled => {
                state.is_searching = false;
                SearchExecution::cancelled(request_id)
            }
            SearchExecutionStatus::Stale => SearchExecution::stale(request_id),
            SearchExecutionStatus::Failed(error) => {
                state.is_searching = false;
                state.error = Some(error.to_string());
                SearchExecution::failed(request_id, error)
            }
        }
    }
}

impl SearchExecution<AggregateSongsPage> {
    fn map_songs_result(self) -> SearchExecution<SearchResult> {
        let request_id = self.request_id;
        match self.status {
            SearchExecutionStatus::Applied(page) => SearchExecution::applied(
                request_id,
                SearchResult {
                    songs: interleave_owned(page.results.into_iter().map(|bucket| bucket.songs)),
                    artists: None,
                    albums: None,
                    playlists: None,
                    has_more: page.has_more,
                    total: page.total,
                },
            ),
            SearchExecutionStatus::Stale => SearchExecution::stale(request_id),
            SearchExecutionStatus::Cancelled => SearchExecution::cancelled(request_id),
            SearchExecutionStatus::Failed(error) => SearchExecution::failed(request_id, error),
        }
    }
}

impl SearchExecution<AggregateAlbumsPage> {
    fn map_albums_result(self) -> SearchExecution<AlbumSearchResult> {
        let request_id = self.request_id;
        match self.status {
            SearchExecutionStatus::Applied(page) => SearchExecution::applied(
                request_id,
                AlbumSearchResult {
                    albums: interleave_owned(page.results.into_iter().map(|bucket| bucket.albums)),
                    has_more: page.has_more,
                    total: page.total,
                },
            ),
            SearchExecutionStatus::Stale => SearchExecution::stale(request_id),
            SearchExecutionStatus::Cancelled => SearchExecution::cancelled(request_id),
            SearchExecutionStatus::Failed(error) => SearchExecution::failed(request_id, error),
        }
    }
}

impl SearchExecution<AggregatePlaylistsPage> {
    fn map_playlists_result(self) -> SearchExecution<PlaylistSearchResult> {
        let request_id = self.request_id;
        match self.status {
            SearchExecutionStatus::Applied(page) => SearchExecution::applied(
                request_id,
                PlaylistSearchResult {
                    playlists: interleave_owned(
                        page.results.into_iter().map(|bucket| bucket.playlists),
                    ),
                    has_more: page.has_more,
                    total: page.total,
                },
            ),
            SearchExecutionStatus::Stale => SearchExecution::stale(request_id),
            SearchExecutionStatus::Cancelled => SearchExecution::cancelled(request_id),
            SearchExecutionStatus::Failed(error) => SearchExecution::failed(request_id, error),
        }
    }
}

/// Read a typed cache value.  Invalid serialized entries are treated as misses and
/// removed, matching the old cache consumer behaviour without leaking parse errors
/// into the UI path.
pub fn cache_lookup<T: DeserializeOwned>(cache: &mut dyn SearchCache, key: &str) -> Option<T> {
    let value = cache.lookup(key)?;
    match serde_json::from_value(value) {
        Ok(value) => Some(value),
        Err(_) => {
            cache.remove(key);
            None
        }
    }
}

pub fn cache_store<T: serde::Serialize>(
    cache: &mut dyn SearchCache,
    key: &str,
    value: &T,
) -> AppResult<()> {
    let value = serde_json::to_value(value).map_err(|error| AppError::Parse(error.to_string()))?;
    cache.store(key, value);
    Ok(())
}

/// Build the exact key shape used by the legacy `cache` service.
pub fn search_cache_key(
    kind: SearchKind,
    platform: Option<&Platform>,
    keyword: &str,
    page: u64,
    limit: u64,
) -> String {
    let mut args = vec![CacheKeyPart::Text(kind.cache_segment())];
    if let Some(platform) = platform {
        args.push(CacheKeyPart::Text(platform_name(platform)));
    }
    args.extend([
        CacheKeyPart::Text(keyword),
        CacheKeyPart::Number(limit as f64),
        CacheKeyPart::Number(page as f64),
    ]);
    cache_key("search", &args)
}

pub fn aggregate_cache_key(keyword: &str, page: u64, limit: u64) -> String {
    search_cache_key(SearchKind::Aggregate, None, keyword, page, limit)
}

pub fn album_detail_cache_key(platform: &Platform, id: &str) -> String {
    cache_key(
        "albumDetail",
        &[
            CacheKeyPart::Text(platform_name(platform)),
            CacheKeyPart::Text(id),
        ],
    )
}

pub fn playlist_detail_cache_key(platform: &Platform, id: &str) -> String {
    cache_key(
        "playlistDetail",
        &[
            CacheKeyPart::Text(platform_name(platform)),
            CacheKeyPart::Text(id),
        ],
    )
}

pub fn playlist_page_cache_key(platform: &Platform, id: &str, page: u64) -> String {
    cache_key(
        "playlistDetailPage",
        &[
            CacheKeyPart::Text(platform_name(platform)),
            CacheKeyPart::Text(id),
            CacheKeyPart::Number(page as f64),
        ],
    )
}

pub fn toplist_page_cache_key(platform: &Platform, id: &str, page: u64) -> String {
    cache_key(
        "toplistSongsPage",
        &[
            CacheKeyPart::Text(platform_name(platform)),
            CacheKeyPart::Text(id),
            CacheKeyPart::Number(page as f64),
        ],
    )
}

/// Normalise provider pagination exactly as the old `getHasMore` helper does:
/// positive `allPage` wins, then positive `total`, then the returned count.
pub fn normalize_page<T>(
    requested_page: u64,
    requested_limit: u64,
    page: ProviderPage<T>,
) -> NormalizedPage<T> {
    normalize_search_page(requested_page, requested_limit, page)
}

fn normalize_search_page<T>(
    requested_page: u64,
    requested_limit: u64,
    page: ProviderPage<T>,
) -> NormalizedPage<T> {
    let page_number = if page.page > 0 {
        page.page
    } else {
        requested_page
    };
    // The provider's own limit is the page size actually returned; use the
    // requested limit only when the provider did not report one.  This matches
    // officialSearchApi.ts, where getHasMore receives the effective limit
    // (including the default page size of 20).
    let limit = if page.limit > 0 {
        page.limit
    } else {
        requested_limit
    };
    let count = page.items.len() as u64;
    let has_more = match page.all_page.filter(|value| *value > 0) {
        Some(all_page) => page_number < all_page,
        None if page.total > 0 => page_number.saturating_mul(limit) < page.total,
        None => limit > 0 && count >= limit,
    };
    NormalizedPage {
        items: page.items,
        total: page.total,
        page: page_number,
        limit,
        has_more,
    }
}

pub fn songs_result(
    page: ProviderPage<Song>,
    requested_page: u64,
    requested_limit: u64,
) -> SearchResult {
    let page = normalize_search_page(requested_page, requested_limit, page);
    let total = page.total.max(page.items.len() as u64);
    SearchResult {
        songs: page.items,
        artists: None,
        albums: None,
        playlists: None,
        has_more: page.has_more,
        total,
    }
}

pub fn albums_result(
    page: ProviderPage<Album>,
    requested_page: u64,
    requested_limit: u64,
) -> AlbumSearchResult {
    let page = normalize_search_page(requested_page, requested_limit, page);
    let total = page.total.max(page.items.len() as u64);
    AlbumSearchResult {
        albums: page.items,
        has_more: page.has_more,
        total,
    }
}

pub fn playlists_result(
    page: ProviderPage<PlaylistSummary>,
    requested_page: u64,
    requested_limit: u64,
) -> PlaylistSearchResult {
    let page = normalize_search_page(requested_page, requested_limit, page);
    let total = page.total.max(page.items.len() as u64);
    PlaylistSearchResult {
        playlists: page.items,
        has_more: page.has_more,
        total,
    }
}

pub fn songs_page_result(
    page: ProviderPage<Song>,
    requested_page: u64,
    _requested_limit: u64,
    info: Option<PlaylistDetail>,
) -> PaginatedSongsResult {
    let page_number = if page.page > 0 {
        page.page
    } else {
        requested_page
    };
    let limit = if page.limit > 0 {
        page.limit
    } else {
        page.items.len() as u64
    };
    let has_more = page.total > 0 && limit > 0 && page_number.saturating_mul(limit) < page.total;
    PaginatedSongsResult {
        songs: page.items,
        total: page.total,
        page: page_number,
        limit,
        has_more,
        info,
    }
}

/// A provider adapter implements only network/response mapping.  Default methods
/// make a capability explicit without forcing every platform to support every
/// catalogue operation.
pub trait SearchProvider: Send + Sync {
    fn search_songs<'a>(
        &'a self,
        _request: &'a SearchRequest,
    ) -> ProviderFuture<'a, ProviderPage<Song>> {
        Box::pin(async {
            Err(AppError::Platform(
                "Song search is not supported by this provider".to_owned(),
            ))
        })
    }

    fn search_albums<'a>(
        &'a self,
        _request: &'a SearchRequest,
    ) -> ProviderFuture<'a, ProviderPage<Album>> {
        Box::pin(async {
            Err(AppError::Platform(
                "Album search is not supported by this provider".to_owned(),
            ))
        })
    }

    fn search_playlists<'a>(
        &'a self,
        _request: &'a SearchRequest,
    ) -> ProviderFuture<'a, ProviderPage<PlaylistSummary>> {
        Box::pin(async {
            Err(AppError::Platform(
                "Playlist search is not supported by this provider".to_owned(),
            ))
        })
    }

    fn album_detail<'a>(
        &'a self,
        _request: &'a DetailRequest,
    ) -> ProviderFuture<'a, Option<AlbumDetail>> {
        Box::pin(async {
            Err(AppError::Platform(
                "Album detail is not supported by this provider".to_owned(),
            ))
        })
    }

    fn playlist_detail<'a>(
        &'a self,
        _request: &'a DetailRequest,
    ) -> ProviderFuture<'a, Option<PlaylistDetail>> {
        Box::pin(async {
            Err(AppError::Platform(
                "Playlist detail is not supported by this provider".to_owned(),
            ))
        })
    }

    fn playlist_detail_page<'a>(
        &'a self,
        request: &'a DetailRequest,
        page: u64,
    ) -> ProviderFuture<'a, PaginatedSongsResult> {
        let _ = (request, page);
        Box::pin(async {
            Err(AppError::Platform(
                "Playlist detail pagination is not supported by this provider".to_owned(),
            ))
        })
    }

    fn toplist_page<'a>(
        &'a self,
        request: &'a DetailRequest,
        page: u64,
    ) -> ProviderFuture<'a, PaginatedSongsResult> {
        let _ = (request, page);
        Box::pin(async {
            Err(AppError::Platform(
                "Toplist pagination is not supported by this provider".to_owned(),
            ))
        })
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct OnlineSearchService;

impl OnlineSearchService {
    /// Search failures intentionally map to an empty result, as in `api.search`.
    /// Empty keywords are returned without touching the provider or cache.
    pub async fn search_songs<P: SearchProvider + ?Sized>(
        &self,
        provider: &P,
        cache: &mut dyn SearchCache,
        platform: Platform,
        keyword: &str,
        limit: u64,
        page: u64,
    ) -> SearchResult {
        let Some(request) = SearchRequest::new(platform, keyword, page, limit) else {
            return empty_songs_result();
        };
        let key = search_cache_key(
            SearchKind::Songs,
            Some(&request.platform),
            &request.keyword,
            request.page,
            request.limit,
        );
        if let Some(cached) = cache_lookup(cache, &key) {
            return cached;
        }
        let result = match provider.search_songs(&request).await {
            Ok(result) => songs_result(result, request.page, request.limit),
            Err(_) => return empty_songs_result(),
        };
        let _ = cache_store(cache, &key, &result);
        result
    }

    pub async fn search_albums<P: SearchProvider + ?Sized>(
        &self,
        provider: &P,
        cache: &mut dyn SearchCache,
        platform: Platform,
        keyword: &str,
        limit: u64,
        page: u64,
    ) -> AlbumSearchResult {
        let Some(request) = SearchRequest::new(platform, keyword, page, limit) else {
            return empty_albums_result();
        };
        let key = search_cache_key(
            SearchKind::Albums,
            Some(&request.platform),
            &request.keyword,
            request.page,
            request.limit,
        );
        if let Some(cached) = cache_lookup(cache, &key) {
            return cached;
        }
        let result = match provider.search_albums(&request).await {
            Ok(result) => albums_result(result, request.page, request.limit),
            Err(_) => return empty_albums_result(),
        };
        let _ = cache_store(cache, &key, &result);
        result
    }

    pub async fn search_playlists<P: SearchProvider + ?Sized>(
        &self,
        provider: &P,
        cache: &mut dyn SearchCache,
        platform: Platform,
        keyword: &str,
        limit: u64,
        page: u64,
    ) -> PlaylistSearchResult {
        let Some(request) = SearchRequest::new(platform, keyword, page, limit) else {
            return empty_playlists_result();
        };
        let key = search_cache_key(
            SearchKind::Playlists,
            Some(&request.platform),
            &request.keyword,
            request.page,
            request.limit,
        );
        if let Some(cached) = cache_lookup(cache, &key) {
            return cached;
        }
        let result = match provider.search_playlists(&request).await {
            Ok(result) => playlists_result(result, request.page, request.limit),
            Err(_) => return empty_playlists_result(),
        };
        let _ = cache_store(cache, &key, &result);
        result
    }

    /// Aggregate search preserves platform order and the legacy all-or-nothing
    /// failure mapping. A provider failure returns an empty aggregate and is not
    /// written to cache.
    pub async fn aggregate_search(
        &self,
        providers: &[(Platform, &dyn SearchProvider)],
        cache: &mut dyn SearchCache,
        keyword: &str,
        limit: u64,
        page: u64,
    ) -> crate::model::catalog::AggregateSearchResult {
        let keyword = trim_javascript_whitespace(keyword);
        if keyword.is_empty() {
            return crate::model::catalog::AggregateSearchResult {
                keyword: String::new(),
                total: 0,
                results: Vec::new(),
            };
        }
        let key = aggregate_cache_key(keyword, page, limit);
        if let Some(cached) = cache_lookup(cache, &key) {
            return cached;
        }
        let mut results = Vec::with_capacity(providers.len());
        let mut total = 0_u64;
        for (platform, provider) in providers {
            let Some(request) = SearchRequest::new(platform.clone(), keyword, page, limit) else {
                continue;
            };
            let page_result = match provider.search_songs(&request).await {
                Ok(result) => result,
                Err(_) => {
                    return crate::model::catalog::AggregateSearchResult {
                        keyword: keyword.to_owned(),
                        total: 0,
                        results: Vec::new(),
                    };
                }
            };
            let mapped = songs_result(page_result, page, limit);
            total = total.saturating_add(mapped.total);
            results.push(crate::model::catalog::PlatformSearchResult {
                platform: platform.clone(),
                songs: mapped.songs,
            });
        }
        let aggregate = crate::model::catalog::AggregateSearchResult {
            keyword: keyword.to_owned(),
            total,
            results,
        };
        let _ = cache_store(cache, &key, &aggregate);
        aggregate
    }

    /// Aggregate song search with page metadata.  `aggregate_search` remains
    /// available for callers that consume its legacy DTO; this method is the
    /// controller-facing variant and keeps each platform's pagination signal.
    pub async fn aggregate_songs_page(
        &self,
        providers: &[(Platform, &dyn SearchProvider)],
        cache: &mut dyn SearchCache,
        keyword: &str,
        limit: u64,
        page: u64,
    ) -> AggregateSongsPage {
        let keyword = trim_javascript_whitespace(keyword);
        if keyword.is_empty() {
            return empty_aggregate_songs_page();
        }
        let key = aggregate_cache_key(keyword, page, limit);
        if let Some(cached) = cache_lookup(cache, &key) {
            return cached;
        }

        let mut results = Vec::with_capacity(providers.len());
        let mut total = 0_u64;
        let mut has_more = false;
        for (platform, provider) in providers {
            let Some(request) = SearchRequest::new(platform.clone(), keyword, page, limit) else {
                continue;
            };
            let page_result = match provider.search_songs(&request).await {
                Ok(result) => result,
                Err(_) => return empty_aggregate_songs_page_for(keyword),
            };
            let mapped = normalize_search_page(page, limit, page_result);
            total = total.saturating_add(mapped.total.max(mapped.items.len() as u64));
            has_more |= mapped.has_more;
            results.push(AggregateSongsPageBucket {
                platform: platform.clone(),
                songs: mapped.items,
                has_more: mapped.has_more,
                total: mapped.total,
            });
        }

        let aggregate = AggregateSongsPage {
            keyword: keyword.to_owned(),
            total,
            has_more,
            results,
        };
        let _ = cache_store(cache, &key, &aggregate);
        aggregate
    }

    /// Aggregate album search.  Album and playlist aggregate caches are kept at
    /// their existing per-platform keys, so no new wire/cache key is introduced.
    pub async fn aggregate_albums_page(
        &self,
        providers: &[(Platform, &dyn SearchProvider)],
        cache: &mut dyn SearchCache,
        keyword: &str,
        limit: u64,
        page: u64,
    ) -> AggregateAlbumsPage {
        let keyword = trim_javascript_whitespace(keyword);
        if keyword.is_empty() {
            return empty_aggregate_albums_page();
        }
        let mut results = Vec::with_capacity(providers.len());
        let mut total = 0_u64;
        let mut has_more = false;
        for (platform, provider) in providers {
            let result = self
                .search_albums(*provider, cache, platform.clone(), keyword, limit, page)
                .await;
            total = total.saturating_add(result.total);
            has_more |= result.has_more;
            results.push(AggregateAlbumsPageBucket {
                platform: platform.clone(),
                albums: result.albums,
                has_more: result.has_more,
                total: result.total,
            });
        }
        AggregateAlbumsPage {
            keyword: keyword.to_owned(),
            total,
            has_more,
            results,
        }
    }

    /// Aggregate playlist search with the same partial-provider error mapping as
    /// the existing single-platform search methods.
    pub async fn aggregate_playlists_page(
        &self,
        providers: &[(Platform, &dyn SearchProvider)],
        cache: &mut dyn SearchCache,
        keyword: &str,
        limit: u64,
        page: u64,
    ) -> AggregatePlaylistsPage {
        let keyword = trim_javascript_whitespace(keyword);
        if keyword.is_empty() {
            return empty_aggregate_playlists_page();
        }
        let mut results = Vec::with_capacity(providers.len());
        let mut total = 0_u64;
        let mut has_more = false;
        for (platform, provider) in providers {
            let result = self
                .search_playlists(*provider, cache, platform.clone(), keyword, limit, page)
                .await;
            total = total.saturating_add(result.total);
            has_more |= result.has_more;
            results.push(AggregatePlaylistsPageBucket {
                platform: platform.clone(),
                playlists: result.playlists,
                has_more: result.has_more,
                total: result.total,
            });
        }
        AggregatePlaylistsPage {
            keyword: keyword.to_owned(),
            total,
            has_more,
            results,
        }
    }

    /// Album and complete-playlist details preserve the old `null` mapping for
    /// both provider errors and a provider's explicit not-found response.
    pub async fn album_detail<P: SearchProvider + ?Sized>(
        &self,
        provider: &P,
        cache: &mut dyn SearchCache,
        platform: Platform,
        id: &str,
    ) -> Option<AlbumDetail> {
        let request = DetailRequest::new(platform, id)?;
        let key = album_detail_cache_key(&request.platform, &request.id);
        if let Some(cached) = cache_lookup(cache, &key) {
            return Some(cached);
        }
        let detail = provider.album_detail(&request).await.ok().flatten()?;
        let _ = cache_store(cache, &key, &detail);
        Some(detail)
    }

    pub async fn playlist_detail<P: SearchProvider + ?Sized>(
        &self,
        provider: &P,
        cache: &mut dyn SearchCache,
        platform: Platform,
        id: &str,
    ) -> Option<PlaylistDetail> {
        let mut request = DetailRequest::new(platform, id)?;
        request.id = normalize_detail_id(&request.platform, &request.id);
        let key = playlist_detail_cache_key(&request.platform, &request.id);
        if let Some(cached) = cache_lookup(cache, &key) {
            return Some(cached);
        }
        let detail = provider.playlist_detail(&request).await.ok().flatten()?;
        let _ = cache_store(cache, &key, &detail);
        Some(detail)
    }

    /// Paginated details preserve provider failures so the caller can show a
    /// failure state and retry, matching `getPlaylistDetailPage`/`getToplistPage`.
    pub async fn playlist_detail_page<P: SearchProvider + ?Sized>(
        &self,
        provider: &P,
        cache: &mut dyn SearchCache,
        platform: Platform,
        id: &str,
        page: u64,
    ) -> AppResult<PaginatedSongsResult> {
        let mut request = DetailRequest::new(platform, id)
            .ok_or_else(|| AppError::InvalidInput("Detail ID cannot be empty".to_owned()))?;
        request.id = normalize_detail_id(&request.platform, &request.id);
        let key = playlist_page_cache_key(&request.platform, &request.id, page);
        if let Some(cached) = cache_lookup(cache, &key) {
            return Ok(cached);
        }
        let result = provider.playlist_detail_page(&request, page).await?;
        cache_store(cache, &key, &result)?;
        Ok(result)
    }

    pub async fn toplist_page<P: SearchProvider + ?Sized>(
        &self,
        provider: &P,
        cache: &mut dyn SearchCache,
        platform: Platform,
        id: &str,
        page: u64,
    ) -> AppResult<PaginatedSongsResult> {
        let mut request = DetailRequest::new(platform, id)
            .ok_or_else(|| AppError::InvalidInput("Detail ID cannot be empty".to_owned()))?;
        request.id = normalize_detail_id(&request.platform, &request.id);
        let key = toplist_page_cache_key(&request.platform, &request.id, page);
        if let Some(cached) = cache_lookup(cache, &key) {
            return Ok(cached);
        }
        let result = provider.toplist_page(&request, page).await?;
        cache_store(cache, &key, &result)?;
        Ok(result)
    }
}

pub fn empty_songs_result() -> SearchResult {
    SearchResult {
        songs: Vec::new(),
        artists: None,
        albums: None,
        playlists: None,
        has_more: false,
        total: 0,
    }
}

pub fn empty_albums_result() -> AlbumSearchResult {
    AlbumSearchResult {
        albums: Vec::new(),
        has_more: false,
        total: 0,
    }
}

pub fn empty_playlists_result() -> PlaylistSearchResult {
    PlaylistSearchResult {
        playlists: Vec::new(),
        has_more: false,
        total: 0,
    }
}

pub fn empty_aggregate_songs_page() -> AggregateSongsPage {
    AggregateSongsPage {
        keyword: String::new(),
        total: 0,
        has_more: false,
        results: Vec::new(),
    }
}

fn empty_aggregate_songs_page_for(keyword: &str) -> AggregateSongsPage {
    AggregateSongsPage {
        keyword: keyword.to_owned(),
        ..empty_aggregate_songs_page()
    }
}

pub fn empty_aggregate_albums_page() -> AggregateAlbumsPage {
    AggregateAlbumsPage {
        keyword: String::new(),
        total: 0,
        has_more: false,
        results: Vec::new(),
    }
}

pub fn empty_aggregate_playlists_page() -> AggregatePlaylistsPage {
    AggregatePlaylistsPage {
        keyword: String::new(),
        total: 0,
        has_more: false,
        results: Vec::new(),
    }
}

fn is_javascript_whitespace(character: char) -> bool {
    matches!(
        character,
        '\u{0009}'..='\u{000d}'
            | '\u{0020}'
            | '\u{00a0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200a}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
            | '\u{feff}'
    )
}

fn trim_javascript_whitespace(value: &str) -> &str {
    let start = value
        .char_indices()
        .find(|(_, character)| !is_javascript_whitespace(*character))
        .map_or(value.len(), |(index, _)| index);
    let end = value
        .char_indices()
        .rev()
        .find(|(_, character)| !is_javascript_whitespace(*character))
        .map_or(start, |(index, character)| index + character.len_utf8());
    &value[start..end]
}

pub fn normalize_detail_id(platform: &Platform, id: &str) -> String {
    if *platform == Platform::Kuwo {
        return id
            .rsplit_once("__")
            .and_then(|(_, value)| (!value.is_empty()).then_some(value.to_owned()))
            .unwrap_or_else(|| id.to_owned());
    }
    id.to_owned()
}

pub fn platform_name(platform: &Platform) -> &'static str {
    match platform {
        Platform::Netease => "netease",
        Platform::Kuwo => "kuwo",
        Platform::Qq => "qq",
        Platform::Kugou => "kugou",
        Platform::Migu => "migu",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::song::SongPlatform;
    use std::collections::BTreeMap;

    #[derive(Default)]
    struct FixtureCache {
        values: BTreeMap<String, Value>,
        removed: Vec<String>,
    }

    impl SearchCache for FixtureCache {
        fn lookup(&self, key: &str) -> Option<Value> {
            self.values.get(key).cloned()
        }

        fn store(&mut self, key: &str, value: Value) {
            self.values.insert(key.to_owned(), value);
        }

        fn remove(&mut self, key: &str) {
            self.values.remove(key);
            self.removed.push(key.to_owned());
        }
    }

    struct FixtureProvider {
        songs: ProviderPage<Song>,
        fail_songs: bool,
    }

    impl SearchProvider for FixtureProvider {
        fn search_songs<'a>(
            &'a self,
            _request: &'a SearchRequest,
        ) -> ProviderFuture<'a, ProviderPage<Song>> {
            let result = if self.fail_songs {
                Err(AppError::Network("offline".to_owned()))
            } else {
                Ok(self.songs.clone())
            };
            Box::pin(async move { result })
        }
    }

    fn song(id: &str) -> Song {
        Song {
            id: id.to_owned(),
            name: format!("Song {id}"),
            artist: "Artist".to_owned(),
            artists: None,
            album: "Album".to_owned(),
            album_id: None,
            duration: 1.0,
            cover: None,
            url: None,
            lrc: None,
            platform: SongPlatform::Qq,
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
    fn normalises_keyword_and_preserves_legacy_search_key() {
        let request = SearchRequest::new(Platform::Qq, "  hello world  ", 2, 10).unwrap();
        assert_eq!(request.keyword, "hello world");
        assert_eq!(
            search_cache_key(
                SearchKind::Songs,
                Some(&Platform::Qq),
                &request.keyword,
                2,
                10
            ),
            "search-songsV2-qq-hello world-10-2"
        );
    }

    #[test]
    fn empty_keyword_is_rejected_without_normalising_to_a_fake_query() {
        assert!(SearchRequest::new(Platform::Netease, "  \n\t", 1, 20).is_none());
        assert!(DetailRequest::new(Platform::Netease, " ").is_none());
    }

    #[test]
    fn pagination_uses_all_page_then_total_then_count() {
        let page = ProviderPage::new(vec![1, 2], 1_000, 2, 20).with_all_page(Some(3));
        assert!(normalize_page(1, 10, page).has_more);
        let page = ProviderPage::new(vec![1], 41, 2, 20);
        assert!(normalize_page(1, 10, page).has_more);
        let page = ProviderPage::new(vec![1], 41, 3, 20);
        assert!(!normalize_page(1, 10, page).has_more);
        let page = ProviderPage::new(vec![1, 2], 0, 1, 2);
        assert!(normalize_page(1, 2, page).has_more);
    }

    #[test]
    fn songs_mapping_keeps_public_result_shape_and_total() {
        let result = songs_result(ProviderPage::new(vec![song("a")], 9, 1, 20), 1, 20);
        assert_eq!(result.songs[0].id, "a");
        assert_eq!(result.total, 9);
        assert!(!result.has_more);
        let result = songs_result(ProviderPage::new(vec![song("a")], 9, 1, 1), 1, 20);
        assert!(result.has_more);
        assert!(result.artists.is_none());
    }

    #[tokio::test]
    async fn search_uses_cache_and_does_not_call_provider_on_hit() {
        let provider = FixtureProvider {
            songs: ProviderPage::new(vec![song("network")], 1, 1, 20),
            fail_songs: false,
        };
        let service = OnlineSearchService;
        let mut cache = FixtureCache::default();
        let first = service
            .search_songs(&provider, &mut cache, Platform::Qq, "title", 20, 1)
            .await;
        assert_eq!(first.songs[0].id, "network");

        let second = service
            .search_songs(
                &FixtureProvider {
                    songs: ProviderPage::new(vec![song("ignored")], 1, 1, 20),
                    fail_songs: true,
                },
                &mut cache,
                Platform::Qq,
                " title ",
                20,
                1,
            )
            .await;
        assert_eq!(second.songs[0].id, "network");
    }

    #[tokio::test]
    async fn search_errors_map_to_empty_result_and_do_not_cache_failures() {
        let provider = FixtureProvider {
            songs: ProviderPage::new(Vec::new(), 0, 1, 20),
            fail_songs: true,
        };
        let service = OnlineSearchService;
        let mut cache = FixtureCache::default();
        let result = service
            .search_songs(&provider, &mut cache, Platform::Qq, "title", 20, 1)
            .await;
        assert!(result.songs.is_empty());
        assert_eq!(result.total, 0);
        assert!(cache.values.is_empty());
    }

    #[test]
    fn malformed_cache_entries_are_removed_and_treated_as_misses() {
        let mut cache = FixtureCache::default();
        let key = "search-songsV2-qq-title-20-1";
        cache
            .values
            .insert(key.to_owned(), Value::String("bad".to_owned()));
        let result = cache_lookup::<SearchResult>(&mut cache, key);
        assert!(result.is_none());
        assert_eq!(cache.removed, [key]);
    }

    #[test]
    fn controller_makes_older_requests_stale_and_cancels_only_current() {
        let controller = SearchController::new();
        let first = controller.begin_request();
        let second = controller.begin_request();
        assert_eq!(controller.request_state(first), SearchRequestState::Stale);
        assert!(controller.is_current(second));
        assert!(!controller.cancel(first));
        assert!(controller.cancel(second));
        assert_eq!(
            controller.request_state(second),
            SearchRequestState::Cancelled
        );
    }

    #[test]
    fn controller_state_appends_pages_and_caps_normalized_history() {
        let mut state = SearchControllerState::default();
        state.begin(
            "  hello  ",
            SearchPlatformFilter::Single(Platform::Qq),
            SearchCategory::Songs,
            1,
        );
        state.add_history(" hello ");
        state.add_history("hello");
        assert_eq!(state.history, ["hello"]);
        state.show_songs(
            SearchResult {
                songs: vec![song("a")],
                artists: None,
                albums: None,
                playlists: None,
                has_more: true,
                total: 2,
            },
            &DislikeRuleSet::default(),
        );
        state.append_songs(
            SearchResult {
                songs: vec![song("a"), song("b")],
                artists: None,
                albums: None,
                playlists: None,
                has_more: false,
                total: 2,
            },
            &DislikeRuleSet::default(),
        );
        assert_eq!(
            state
                .songs
                .iter()
                .map(|song| song.id.as_str())
                .collect::<Vec<_>>(),
            ["a", "b"]
        );
        assert!(!state.has_more);
    }

    #[test]
    fn aggregate_page_preserves_has_more_metadata_without_changing_legacy_dto() {
        let page = AggregateSongsPage {
            keyword: "title".to_owned(),
            total: 3,
            has_more: true,
            results: vec![AggregateSongsPageBucket {
                platform: Platform::Qq,
                songs: vec![song("a")],
                has_more: true,
                total: 3,
            }],
        };
        let value = serde_json::to_value(&page).unwrap();
        assert_eq!(value["hasMore"], true);
        assert_eq!(value["results"][0]["songs"][0]["id"], "a");
    }
}
