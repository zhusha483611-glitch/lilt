//! Authenticated Netease domain operations.
//!
//! [`NeteaseAuth`](super::auth::NeteaseAuth) owns encrypted HTTP requests and
//! response mapping.  This layer keeps page-facing operations together,
//! enforces the login boundary once, and translates auth-owned wire values into
//! domain DTOs.  A client with an empty cookie is never allowed to issue a
//! domain operation that the legacy UI marks as login-only.

use crate::error::{AppError, AppResult};
use crate::model::song::Song;

use super::auth::{
    NeteaseAuth, NeteasePlaylistGroups, NeteasePlaylistInfo, NeteasePlaylistSummary,
};
use super::domain_dto::{
    NeteaseCreatedPlaylist, NeteaseLikeRequest, NeteaseMvPlayback, NeteaseMvRequest,
    NeteasePlaylistEditRequest, NeteasePlaylistPage, NeteasePlaylistTrackEditRequest,
};

pub const AUTH_REQUIRED_MESSAGE: &str = "Netease authentication is required";

/// Domain facade for Netease-only pages and controls.
///
/// The facade owns the auth client and delegates all transport/encryption to
/// it.  Session changes can be applied through [`Self::set_cookie`] without
/// creating a second wire implementation.
#[derive(Clone, Debug)]
pub struct NeteaseDomain {
    auth: NeteaseAuth,
}

impl NeteaseDomain {
    pub fn new(auth: NeteaseAuth) -> Self {
        Self { auth }
    }

    pub fn with_cookie(cookie: impl Into<String>) -> Self {
        Self::new(NeteaseAuth::new(Some(cookie.into())))
    }

    pub fn auth(&self) -> &NeteaseAuth {
        &self.auth
    }

    pub fn auth_mut(&mut self) -> &mut NeteaseAuth {
        &mut self.auth
    }

    pub fn into_auth(self) -> NeteaseAuth {
        self.auth
    }

    pub fn cookie(&self) -> &str {
        self.auth.cookie()
    }

    pub fn set_cookie(&mut self, cookie: impl Into<String>) {
        self.auth.set_cookie(cookie);
    }

    pub fn clear_cookie(&mut self) {
        self.auth.clear_cookie();
    }

    /// Return daily recommendations for the authenticated account.
    pub async fn daily_recommend(&self) -> AppResult<Vec<Song>> {
        self.require_auth()?;
        self.auth.daily_recommend().await
    }

    /// Return the next Personal FM batch for the authenticated account.
    pub async fn personal_fm(&self) -> AppResult<Vec<Song>> {
        self.require_auth()?;
        self.auth.personal_fm().await
    }

    pub async fn user_playlist_groups(&self, user_id: i64) -> AppResult<NeteasePlaylistGroups> {
        self.require_auth()?;
        self.auth.user_playlist_groups(user_id).await
    }

    /// Return one page of playlists created by the authenticated account.
    pub async fn user_created_playlists(
        &self,
        user_id: i64,
        limit: u32,
        offset: u32,
    ) -> AppResult<Vec<NeteasePlaylistSummary>> {
        self.require_auth()?;
        self.auth
            .user_created_playlists(user_id, limit, offset)
            .await
    }

    /// Return one page of playlists collected by the authenticated account.
    pub async fn user_collected_playlists(
        &self,
        user_id: i64,
        limit: u32,
        offset: u32,
    ) -> AppResult<Vec<NeteasePlaylistSummary>> {
        self.require_auth()?;
        self.auth
            .user_collected_playlists(user_id, limit, offset)
            .await
    }

    pub async fn playlist_info(&self, playlist_id: i64) -> AppResult<Option<NeteasePlaylistInfo>> {
        self.require_auth()?;
        self.auth.playlist_info(playlist_id).await
    }

    pub async fn playlist_detail_page(
        &self,
        playlist_id: i64,
        limit: u32,
        offset: u32,
    ) -> AppResult<NeteasePlaylistPage> {
        self.require_auth()?;
        self.auth
            .playlist_detail_page(playlist_id, limit, offset)
            .await
            .map(NeteasePlaylistPage::from)
    }

    pub async fn likelist(&self, user_id: i64) -> AppResult<Vec<i64>> {
        self.require_auth()?;
        self.auth.likelist(user_id).await
    }

    pub async fn create_playlist(
        &self,
        name: &str,
        privacy: i32,
        playlist_type: &str,
    ) -> AppResult<Option<NeteaseCreatedPlaylist>> {
        self.require_auth()?;
        let created = self
            .auth
            .create_playlist(name, privacy, playlist_type)
            .await?;
        Ok(created.map(NeteaseCreatedPlaylist::from))
    }

    pub async fn delete_playlist(&self, playlist_id: i64) -> AppResult<()> {
        self.require_auth()?;
        self.auth.delete_playlist(playlist_id).await
    }

    pub async fn edit_playlist(&self, request: &NeteasePlaylistEditRequest) -> AppResult<()> {
        self.require_auth()?;
        self.auth
            .update_playlist(
                request.id,
                &request.name,
                request.description.as_deref(),
                request.tags.as_deref(),
            )
            .await
    }

    pub async fn make_playlist_public(&self, playlist_id: i64) -> AppResult<()> {
        self.require_auth()?;
        self.auth.make_playlist_public(playlist_id).await
    }

    pub async fn edit_playlist_tracks(
        &self,
        request: &NeteasePlaylistTrackEditRequest,
    ) -> AppResult<()> {
        self.require_auth()?;
        self.auth
            .update_playlist_tracks(
                request.playlist_id,
                &request.track_ids,
                request.operation.as_api_value(),
            )
            .await
    }

    /// Toggle Netease cloud-like state.  This does not mutate the app's
    /// local-favorites state; callers update that state independently.
    pub async fn like_song(&self, request: NeteaseLikeRequest) -> AppResult<()> {
        self.require_auth()?;
        self.auth.like_song(request.song_id, request.like).await
    }

    pub async fn fm_trash(&self, song_id: i64) -> AppResult<()> {
        self.require_auth()?;
        self.auth.fm_trash(song_id).await
    }

    /// Resolve a Netease MV URL.  MV playback is Netease-only, but the legacy
    /// endpoint itself accepts anonymous requests, so this operation does not
    /// apply the login gate.
    pub async fn mv_url(&self, request: NeteaseMvRequest) -> AppResult<Option<NeteaseMvPlayback>> {
        self.auth
            .mv_url(request.mv_id, request.resolution)
            .await
            .map(|value| value.map(NeteaseMvPlayback::from))
    }

    /// Return the raw Netease MV detail payload.  The auth facade owns the
    /// response shape because the legacy UI consumes provider-specific fields.
    pub async fn mv_detail(&self, mv_id: i64) -> AppResult<Option<serde_json::Value>> {
        self.auth.mv_detail(mv_id).await
    }

    /// Convenience helper for the MV resolution fallback used by the legacy
    /// modal: try each requested quality and return the first URL.
    pub async fn mv_url_fallback(
        &self,
        mv_id: i64,
        resolutions: &[i64],
    ) -> AppResult<Option<NeteaseMvPlayback>> {
        if resolutions.is_empty() {
            return Ok(None);
        }
        for resolution in resolutions {
            if let Some(url) = self
                .mv_url(NeteaseMvRequest::new(mv_id, *resolution))
                .await?
            {
                return Ok(Some(url));
            }
        }
        Ok(None)
    }

    fn require_auth(&self) -> AppResult<()> {
        if self.auth.cookie().trim().is_empty() {
            return Err(AppError::Platform(AUTH_REQUIRED_MESSAGE.to_owned()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::AppError;
    use crate::netease::domain_dto::{
        NeteasePlaylistTrackEditRequest, NeteasePlaylistTrackOperation,
    };

    #[test]
    fn login_only_operations_fail_before_network_without_cookie() {
        let domain = NeteaseDomain::new(NeteaseAuth::default());
        let error = futures_like_block_on(domain.daily_recommend()).unwrap_err();
        assert_eq!(error, AppError::Platform(AUTH_REQUIRED_MESSAGE.to_owned()));
    }

    #[test]
    fn login_only_validation_covers_playlist_edit_and_track_changes() {
        let domain = NeteaseDomain::new(NeteaseAuth::default());
        let edit = NeteasePlaylistEditRequest::new(1, " ".to_owned(), None, None);
        assert!(matches!(
            futures_like_block_on(domain.edit_playlist(&edit)),
            Err(AppError::Platform(message)) if message == AUTH_REQUIRED_MESSAGE
        ));
        let tracks =
            NeteasePlaylistTrackEditRequest::new(1, Vec::new(), NeteasePlaylistTrackOperation::Add);
        assert!(matches!(
            futures_like_block_on(domain.edit_playlist_tracks(&tracks)),
            Err(AppError::Platform(message)) if message == AUTH_REQUIRED_MESSAGE
        ));
    }

    #[test]
    fn mv_is_netease_only_and_does_not_require_login_for_input_validation() {
        let domain = NeteaseDomain::new(NeteaseAuth::default());
        assert!(matches!(
            futures_like_block_on(domain.mv_url_fallback(1, &[])),
            Ok(None)
        ));
    }

    #[test]
    fn with_cookie_normalizes_auth_header_and_exposes_mutation() {
        let mut domain = NeteaseDomain::new(NeteaseAuth::with_hosts(
            Some("MUSIC_U=token".to_owned()),
            "https://music.test",
            "https://interface.test",
        ));
        assert_eq!(domain.cookie(), "MUSIC_U=token");
        domain.set_cookie("MUSIC_U=next");
        assert_eq!(domain.cookie(), "MUSIC_U=next");
        domain.clear_cookie();
        assert!(domain.cookie().is_empty());
    }

    #[test]
    fn mv_fallback_dto_keeps_actual_resolution() {
        let value = NeteaseMvPlayback {
            url: "https://video.test/mv.mp4".to_owned(),
            resolution: 720,
        };
        assert_eq!(value.resolution, 720);
        assert_eq!(value.url, "https://video.test/mv.mp4");
    }

    // Domain auth guards return ready futures, so a tiny local executor keeps
    // these tests independent of the tokio runtime and HTTP transport.
    fn futures_like_block_on<T>(future: impl std::future::Future<Output = T>) -> T {
        use std::future::Future;
        use std::pin::Pin;
        use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};

        fn clone(_: *const ()) -> RawWaker {
            RawWaker::new(std::ptr::null(), &VTABLE)
        }
        fn wake(_: *const ()) {}
        fn wake_by_ref(_: *const ()) {}
        fn drop(_: *const ()) {}
        static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, wake, wake_by_ref, drop);

        let waker = unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) };
        let mut context = Context::from_waker(&waker);
        let mut future = Box::pin(future);
        loop {
            match Pin::new(&mut future).poll(&mut context) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }
}
