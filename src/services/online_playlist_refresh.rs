//! Startup / periodic refresh worker for auto-updating online playlists.
//!
//! Mirrors `src/services/onlinePlaylistAutoUpdate.ts`: only playlists with
//! `autoUpdate = true` whose `lastSyncedAt` is missing or older than 12 hours
//! are refreshed; a failed fetch stores `lastSyncError` and keeps the previous
//! `lastSyncedAt`; cover refresh failures are ignored and keep old values.

use crate::error::AppError;
use crate::library::UserLibraryState;
use crate::model::catalog::{OnlinePlaylist, PaginatedSongsResult, PlaylistDetail};
use crate::model::song::Platform;
use crate::music_api::search::{
    DetailRequest, SearchCache, SearchProvider, cache_lookup, cache_store, normalize_detail_id,
    playlist_detail_cache_key, playlist_page_cache_key,
};
use crate::services::online_playlists::{
    AutoUpdateSummary, ImportOptions, ImportedOnlinePlaylist, build_imported_online_playlist,
    has_invalid_playlist_detail_cache, mark_sync_status, prepare_playlist_detail,
    select_auto_update_playlists, upsert_online_playlist,
};

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::Waker;

/// Fetch the fresh playlist detail for one stored playlist.
pub trait OnlinePlaylistFetcher {
    fn fetch_detail<'a>(
        &'a mut self,
        platform: Platform,
        source_id: &'a str,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<Option<PlaylistDetail>, String>> + 'a>,
    >;
}

/// Cooperative cancellation shared by one online-playlist import or refresh.
///
/// The provider boundary does not impose a cancellation type, so a fetch checks
/// this flag before each request and after every awaited page.  Cancellation is
/// reported as `Operation cancelled` and never turns into a successful cache
/// entry or a partial playlist.
#[derive(Clone, Debug, Default)]
pub struct OnlinePlaylistCancellation {
    cancelled: Arc<AtomicBool>,
    waker: Arc<Mutex<Option<Waker>>>,
}

impl OnlinePlaylistCancellation {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        if let Some(waker) = self.waker.lock().expect("cancellation waker lock").take() {
            waker.wake();
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    async fn cancelled(&self) {
        std::future::poll_fn(|context| {
            if self.is_cancelled() {
                return std::task::Poll::Ready(());
            }
            *self.waker.lock().expect("cancellation waker lock") = Some(context.waker().clone());
            if self.is_cancelled() {
                std::task::Poll::Ready(())
            } else {
                std::task::Poll::Pending
            }
        })
        .await
    }
}

async fn race_cancellation<F: Future>(
    cancellation: OnlinePlaylistCancellation,
    future: F,
) -> Result<F::Output, String> {
    match futures_util::future::select(Box::pin(future), Box::pin(cancellation.cancelled())).await {
        futures_util::future::Either::Left((result, _)) => Ok(result),
        futures_util::future::Either::Right(((), _)) => Err(AppError::Cancelled.to_string()),
    }
}

/// Concrete detail fetcher consumed by S1's [`OnlinePlaylistRefresh`] trait.
///
/// The platform provider owns HTTP/signing/response mapping. This service
/// owns detail cache keys, the legacy all-pages window (at most 20 pages),
/// gateway-cover fallback and conversion-independent error/cancel semantics.
/// It uses the paginated capability first so page-one-only convenience methods
/// still produce a complete imported playlist; direct detail is used only when
/// pagination is explicitly unsupported.
pub struct ConcreteOnlinePlaylistFetcher<'a, P: SearchProvider + ?Sized> {
    provider: &'a P,
    cache: &'a mut dyn SearchCache,
    force: bool,
    max_pages: u64,
    cancellation: OnlinePlaylistCancellation,
}

impl<'a, P: SearchProvider + ?Sized> ConcreteOnlinePlaylistFetcher<'a, P> {
    pub const MAX_DETAIL_PAGES: u64 = 20;

    pub fn new(provider: &'a P, cache: &'a mut dyn SearchCache) -> Self {
        Self {
            provider,
            cache,
            force: false,
            max_pages: Self::MAX_DETAIL_PAGES,
            cancellation: OnlinePlaylistCancellation::new(),
        }
    }

    /// Make the next fetch bypass both complete-detail and per-page cache
    /// entries.  The flag remains set for subsequent calls until changed.
    pub fn set_force(&mut self, force: bool) {
        self.force = force;
    }

    pub fn with_force(mut self, force: bool) -> Self {
        self.set_force(force);
        self
    }

    /// Limit the page window for deterministic callers/tests.  Values below
    /// one still fetch the first page only.
    pub fn with_max_pages(mut self, max_pages: u64) -> Self {
        self.max_pages = max_pages.max(1);
        self
    }

    pub fn cancellation(&self) -> OnlinePlaylistCancellation {
        self.cancellation.clone()
    }

    pub fn cancel(&self) {
        self.cancellation.cancel();
    }

    fn check_cancelled(&self) -> Result<(), String> {
        if self.cancellation.is_cancelled() {
            return Err(AppError::Cancelled.to_string());
        }
        Ok(())
    }

    async fn fetch_page(
        &mut self,
        platform: Platform,
        source_id: &str,
        page: u64,
    ) -> Result<PaginatedSongsResult, String> {
        self.check_cancelled()?;
        let mut request = DetailRequest::new(platform.clone(), source_id)
            .ok_or_else(|| "歌单来源 ID 为空".to_owned())?;
        request.id = normalize_detail_id(&request.platform, &request.id);
        let request_id = request.id.clone();
        let key = playlist_page_cache_key(&request.platform, &request_id, page);
        if !self.force {
            if let Some(cached) = cache_lookup::<PaginatedSongsResult>(self.cache, &key) {
                return Ok(cached);
            }
        } else {
            self.cache.remove(&key);
        }
        let cancellation = self.cancellation.clone();
        let result = race_cancellation(
            cancellation,
            self.provider.playlist_detail_page(&request, page),
        )
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())?;
        cache_store(self.cache, &key, &result).map_err(|error| error.to_string())?;
        Ok(result)
    }

    async fn fetch_paged_detail(
        &mut self,
        platform: Platform,
        source_id: &str,
    ) -> Result<Option<PlaylistDetail>, String> {
        let first = self.fetch_page(platform.clone(), source_id, 1).await?;
        self.check_cancelled()?;
        let Some(mut info) = first.info else {
            return Err("歌单详情缺少基本信息".to_owned());
        };
        let mut songs = first.songs;
        let total = first.total.max(songs.len() as u64);
        let limit = if first.limit > 0 {
            first.limit
        } else {
            songs.len() as u64
        };
        let total_pages = if total > songs.len() as u64 && limit > 0 {
            total.div_ceil(limit).min(self.max_pages)
        } else {
            1
        };

        for page in 2..=total_pages {
            self.check_cancelled()?;
            // The legacy loader tolerates a later-page failure and still asks
            // for the remaining pages (Promise.all + per-page catch).  A
            // cancellation remains explicit.
            match self.fetch_page(platform.clone(), source_id, page).await {
                Ok(next) => songs.extend(next.songs),
                Err(error) if self.cancellation.is_cancelled() => return Err(error),
                Err(_) => continue,
            }
        }
        info.id = if info.id.trim().is_empty() {
            source_id.to_owned()
        } else {
            info.id
        };
        info.platform = platform;
        info.songs = songs;
        Ok(Some(prepare_playlist_detail(info)))
    }

    async fn fetch_detail_inner(
        &mut self,
        platform: Platform,
        source_id: &str,
    ) -> Result<Option<PlaylistDetail>, String> {
        self.check_cancelled()?;
        let mut request = DetailRequest::new(platform.clone(), source_id)
            .ok_or_else(|| "歌单来源 ID 为空".to_owned())?;
        request.id = normalize_detail_id(&request.platform, &request.id);
        let request_id = normalize_detail_id(&request.platform, &request.id);
        let key = playlist_detail_cache_key(&request.platform, &request_id);
        if !self.force {
            if let Some(cached) = cache_lookup::<PlaylistDetail>(self.cache, &key) {
                if !has_invalid_playlist_detail_cache(&cached) {
                    return Ok(Some(cached));
                }
                self.cache.remove(&key);
            }
        } else {
            self.cache.remove(&key);
        }

        let detail = match self.fetch_paged_detail(platform.clone(), &request_id).await {
            Ok(detail) => detail,
            Err(error)
                if {
                    let normalized = error.to_ascii_lowercase();
                    normalized.contains("not supported") || normalized.contains("not available")
                } =>
            {
                self.check_cancelled()?;
                let cancellation = self.cancellation.clone();
                match race_cancellation(cancellation, self.provider.playlist_detail(&request))
                    .await?
                {
                    Ok(detail) => detail.map(prepare_playlist_detail),
                    Err(error) => return Err(error.to_string()),
                }
            }
            Err(error) => return Err(error),
        };
        self.check_cancelled()?;
        if let Some(detail) = &detail {
            cache_store(self.cache, &key, detail).map_err(|error| error.to_string())?;
        }
        Ok(detail)
    }
}

impl<'a, P: SearchProvider + ?Sized> OnlinePlaylistFetcher
    for ConcreteOnlinePlaylistFetcher<'a, P>
{
    fn fetch_detail<'b>(
        &'b mut self,
        platform: Platform,
        source_id: &'b str,
    ) -> Pin<Box<dyn Future<Output = Result<Option<PlaylistDetail>, String>> + 'b>> {
        Box::pin(self.fetch_detail_inner(platform, source_id))
    }
}

/// Fetch one detail and build its persistent online-playlist representation.
///
/// `raw_input` is trimmed once at the service boundary.  An empty value is a
/// no-op (`Ok(None)`), matching the legacy import modal; provider failures and
/// cancellation remain `Err` so callers can surface the actual reason.
pub async fn fetch_imported_online_playlist<
    F: crate::services::online_playlist_contract::OnlinePlaylistRefresh,
>(
    fetcher: &mut F,
    platform: Platform,
    raw_input: &str,
    options: &ImportOptions,
    now_iso: &str,
) -> Result<Option<ImportedOnlinePlaylist>, String> {
    let source_id = raw_input.trim();
    if source_id.is_empty() {
        return Ok(None);
    }
    let Some(detail) =
        crate::services::online_playlist_contract::OnlinePlaylistRefresh::fetch_detail(
            fetcher,
            platform.clone(),
            source_id,
        )
        .await?
    else {
        return Ok(None);
    };
    let playlist = build_imported_online_playlist(&platform, source_id, &detail, options, now_iso);
    Ok(Some(ImportedOnlinePlaylist { detail, playlist }))
}

/// Refresh one playlist in place; returns whether it updated successfully.
pub async fn refresh_online_playlist<
    F: crate::services::online_playlist_contract::OnlinePlaylistRefresh,
>(
    fetcher: &mut F,
    library: &mut UserLibraryState,
    index: usize,
    now_iso: &str,
) -> bool {
    let Some(playlist) = library.online_playlists.get(index).cloned() else {
        return false;
    };
    let source_id = playlist.source_id.trim().to_owned();
    if source_id.is_empty() {
        if let Some(current) = library.online_playlists.get_mut(index) {
            mark_sync_status(current, false, now_iso, Some("歌单来源 ID 为空"));
        }
        return false;
    }
    match crate::services::online_playlist_contract::OnlinePlaylistRefresh::fetch_detail(
        fetcher,
        playlist.source.clone(),
        &source_id,
    )
    .await
    {
        Ok(Some(detail)) => apply_refreshed_playlist(library, &playlist, &detail, now_iso),
        Ok(None) => {
            if let Some(current) = library.online_playlists.get_mut(index) {
                mark_sync_status(current, false, now_iso, None);
            }
            false
        }
        Err(error) => {
            if error == AppError::Cancelled.to_string() {
                return false;
            }
            if let Some(current) = library.online_playlists.get_mut(index) {
                mark_sync_status(current, false, now_iso, Some(&error));
            }
            false
        }
    }
}

/// Run the automatic refresh pass for every due playlist.
pub async fn refresh_due_online_playlists<
    F: crate::services::online_playlist_contract::OnlinePlaylistRefresh,
>(
    fetcher: &mut F,
    library: &mut UserLibraryState,
    now_ms: f64,
    now_iso: &str,
    force: bool,
) -> AutoUpdateSummary {
    let indices = select_auto_update_playlists(&library.online_playlists, now_ms, force);
    let mut summary = AutoUpdateSummary::default();
    for index in indices {
        summary.checked += 1;
        let ok = refresh_online_playlist(fetcher, library, index, now_iso).await;
        if ok {
            summary.updated += 1;
        } else {
            summary.failed += 1;
        }
    }
    summary
}

/// Apply a refreshed playlist detail onto the library, preserving identity
/// and sync status.
pub fn apply_refreshed_playlist(
    library: &mut UserLibraryState,
    existing: &OnlinePlaylist,
    detail: &PlaylistDetail,
    now_iso: &str,
) -> bool {
    let options = crate::services::online_playlists::ImportOptions {
        playlist_id: Some(existing.id.clone()),
        external_type: existing
            .external_type
            .as_ref()
            .and_then(|value| value.clone()),
        imported_at: Some(existing.imported_at.clone()),
        auto_update: existing.auto_update,
        last_synced_at: Some(now_iso.to_owned()),
    };
    let mut imported = build_imported_online_playlist(
        &existing.source,
        existing.source_id.trim(),
        detail,
        &options,
        now_iso,
    );
    imported.id = existing.id.clone();
    mark_sync_status(&mut imported, true, now_iso, None);
    let previous_len = library.online_playlists.len();
    let _ = upsert_online_playlist(&mut library.online_playlists, imported);
    library.online_playlists.len() == previous_len
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::online_playlists::AUTO_UPDATE_INTERVAL_MS;

    fn playlist(
        id: &str,
        source_id: &str,
        auto_update: bool,
        synced: Option<&str>,
    ) -> OnlinePlaylist {
        OnlinePlaylist {
            id: id.to_owned(),
            source_id: source_id.to_owned(),
            source: Platform::Qq,
            name: "Playlist".to_owned(),
            description: None,
            author: None,
            cover: None,
            songs: Vec::new(),
            song_count: 0,
            imported_at: "2024-01-01T00:00:00.000Z".to_owned(),
            external_type: Some(Some("playlist".to_owned())),
            auto_update: Some(auto_update),
            last_synced_at: synced.map(|value| Some(value.to_owned())),
            last_sync_error: None,
        }
    }

    fn detail() -> PlaylistDetail {
        PlaylistDetail {
            id: "42".to_owned(),
            name: "Fresh".to_owned(),
            description: "desc".to_owned(),
            cover: "https://example.test/cover.jpg".to_owned(),
            author: "author".to_owned(),
            play_count: Some(10),
            songs: Vec::new(),
            platform: Platform::Qq,
        }
    }

    struct FakeFetcher {
        result: Result<Option<PlaylistDetail>, String>,
        calls: usize,
    }

    struct ContractOnlyFetcher {
        result: Option<PlaylistDetail>,
        calls: Vec<(Platform, String)>,
    }

    impl crate::services::online_playlist_contract::OnlinePlaylistRefresh for ContractOnlyFetcher {
        fn fetch_detail<'a>(
            &'a mut self,
            platform: Platform,
            source_id: &'a str,
        ) -> crate::services::online_playlist_contract::OnlinePlaylistDetailFuture<'a> {
            self.calls.push((platform, source_id.to_owned()));
            let result = self.result.clone();
            Box::pin(async move { Ok(result) })
        }
    }

    impl OnlinePlaylistFetcher for FakeFetcher {
        fn fetch_detail<'a>(
            &'a mut self,
            _platform: Platform,
            _source_id: &'a str,
        ) -> std::pin::Pin<
            Box<dyn std::future::Future<Output = Result<Option<PlaylistDetail>, String>> + 'a>,
        > {
            self.calls += 1;
            let result = self.result.clone();
            Box::pin(async move { result })
        }
    }

    #[tokio::test]
    async fn refresh_updates_playlist_and_marks_sync_status() {
        let mut library = UserLibraryState::default();
        library
            .online_playlists
            .push(playlist("online_qq_42", "42", true, None));
        let mut fetcher = FakeFetcher {
            result: Ok(Some(detail())),
            calls: 0,
        };
        let summary = refresh_due_online_playlists(
            &mut fetcher,
            &mut library,
            1_000.0,
            "2024-02-01T00:00:00.000Z",
            false,
        )
        .await;
        assert_eq!(fetcher.calls, 1);
        assert_eq!(summary.checked, 1);
        assert_eq!(summary.updated, 1);
        let playlist = &library.online_playlists[0];
        assert_eq!(playlist.name, "Fresh");
        assert_eq!(playlist.id, "online_qq_42");
        assert_eq!(playlist.songs.len(), 0);
        assert_eq!(
            playlist.last_synced_at,
            Some(Some("2024-02-01T00:00:00.000Z".to_owned()))
        );
        assert_eq!(playlist.last_sync_error, Some(None));
    }

    #[tokio::test]
    async fn failed_refresh_records_error_and_keeps_previous_synced_time() {
        let mut library = UserLibraryState::default();
        let previous = "2024-01-01T00:00:00.000Z";
        library
            .online_playlists
            .push(playlist("online_qq_42", "42", true, Some(previous)));
        let mut fetcher = FakeFetcher {
            result: Err("network down".to_owned()),
            calls: 0,
        };
        let now_ms = chrono::DateTime::parse_from_rfc3339(previous)
            .unwrap()
            .timestamp_millis() as f64
            + AUTO_UPDATE_INTERVAL_MS;
        let summary = refresh_due_online_playlists(
            &mut fetcher,
            &mut library,
            now_ms,
            "2024-02-01T00:00:00.000Z",
            false,
        )
        .await;
        assert_eq!(summary.checked, 1);
        assert_eq!(summary.failed, 1);
        let playlist = &library.online_playlists[0];
        assert_eq!(playlist.last_synced_at, Some(Some(previous.to_owned())));
        assert_eq!(
            playlist.last_sync_error,
            Some(Some("network down".to_owned()))
        );
        assert_eq!(playlist.name, "Playlist");
    }

    #[tokio::test]
    async fn not_due_or_disabled_playlists_are_not_fetched_and_missing_detail_fails() {
        let mut library = UserLibraryState::default();
        library
            .online_playlists
            .push(playlist("a", "1", true, Some("2099-01-01T00:00:00.000Z")));
        library
            .online_playlists
            .push(playlist("b", "2", false, None));
        let mut fetcher = FakeFetcher {
            result: Ok(None),
            calls: 0,
        };
        let summary = refresh_due_online_playlists(
            &mut fetcher,
            &mut library,
            1_000.0,
            "2024-02-01T00:00:00.000Z",
            false,
        )
        .await;
        assert_eq!(fetcher.calls, 0);
        assert_eq!(summary.checked, 0);

        let summary = refresh_due_online_playlists(
            &mut fetcher,
            &mut library,
            1_000.0,
            "2024-02-01T00:00:00.000Z",
            true,
        )
        .await;
        assert_eq!(fetcher.calls, 1);
        assert_eq!(summary.failed, 1);
        assert_eq!(
            library.online_playlists[0].last_sync_error,
            Some(Some("刷新失败，请检查歌单来源是否有效".to_owned()))
        );
    }

    #[tokio::test]
    async fn import_facade_accepts_only_the_s1_contract_and_trims_source_id() {
        let mut fetcher = ContractOnlyFetcher {
            result: Some(detail()),
            calls: Vec::new(),
        };
        let imported = fetch_imported_online_playlist(
            &mut fetcher,
            Platform::Qq,
            " 42 ",
            &ImportOptions::default(),
            "2024-02-01T00:00:00.000Z",
        )
        .await
        .expect("provider call")
        .expect("playlist detail");

        assert_eq!(fetcher.calls, vec![(Platform::Qq, "42".to_owned())]);
        assert_eq!(imported.playlist.source_id, "42");
        assert_eq!(
            imported.playlist.external_type,
            Some(Some("playlist".to_owned()))
        );
        assert_eq!(imported.playlist.name, "Fresh");
    }

    #[test]
    fn apply_refreshed_playlist_preserves_identity_and_marks_synced() {
        let mut library = UserLibraryState::default();
        let existing = playlist("online_qq_42", "42", true, None);
        library.online_playlists.push(existing.clone());
        assert!(apply_refreshed_playlist(
            &mut library,
            &existing,
            &detail(),
            "2024-02-01T00:00:00.000Z"
        ));
        assert_eq!(library.online_playlists.len(), 1);
        assert_eq!(library.online_playlists[0].id, "online_qq_42");
        assert_eq!(library.online_playlists[0].name, "Fresh");
        assert_eq!(library.online_playlists[0].last_sync_error, Some(None));
    }
}
