//! Stable boundary for online-playlist refresh providers.
//!
//! The refresh rules live in [`super::online_playlist_refresh`], while the
//! platform detail provider is supplied by the online-service stage.  Keeping
//! this name in its own module lets the startup/library callers depend on one
//! contract without importing a provider implementation.

use std::future::Future;
use std::pin::Pin;

use crate::model::catalog::PlaylistDetail;
use crate::model::song::Platform;
use crate::services::online_playlist_refresh::OnlinePlaylistFetcher;

/// Future returned by an online-playlist detail provider.
pub type OnlinePlaylistDetailFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Option<PlaylistDetail>, String>> + 'a>>;

/// Provider contract consumed by the refresh/application layers.
///
/// A `None` detail means that the source no longer has the requested playlist;
/// an `Err` carries a transport/provider failure.  Neither case authorizes a
/// caller to replace the stored playlist: refresh rules retain its previous
/// sync timestamp and record the failure instead.
pub trait OnlinePlaylistRefresh {
    fn fetch_detail<'a>(
        &'a mut self,
        platform: Platform,
        source_id: &'a str,
    ) -> OnlinePlaylistDetailFuture<'a>;
}

/// Existing refresh workers already implement [`OnlinePlaylistFetcher`].  The
/// blanket adapter gives them the named S1 contract without a second provider
/// implementation or a compatibility wrapper at each call site.
impl<T: OnlinePlaylistFetcher + ?Sized> OnlinePlaylistRefresh for T {
    fn fetch_detail<'a>(
        &'a mut self,
        platform: Platform,
        source_id: &'a str,
    ) -> OnlinePlaylistDetailFuture<'a> {
        OnlinePlaylistFetcher::fetch_detail(self, platform, source_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FixtureFetcher {
        detail: Option<PlaylistDetail>,
    }

    impl OnlinePlaylistFetcher for FixtureFetcher {
        fn fetch_detail<'a>(
            &'a mut self,
            _platform: Platform,
            _source_id: &'a str,
        ) -> Pin<Box<dyn Future<Output = Result<Option<PlaylistDetail>, String>> + 'a>> {
            let detail = self.detail.clone();
            Box::pin(async move { Ok(detail) })
        }
    }

    #[test]
    fn existing_fetcher_is_available_through_named_refresh_contract() {
        fn accepts_contract<T: OnlinePlaylistRefresh>(_provider: &mut T) {}

        let mut provider = FixtureFetcher { detail: None };
        accepts_contract(&mut provider);
    }
}
