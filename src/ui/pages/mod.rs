//! Route-level view modules consumed by the application router.

pub mod discovery;
pub mod downloads;
pub mod library;
pub mod netease;
pub mod playlists;
pub mod recent;
pub mod search_state;
pub mod settings;

use dioxus::prelude::*;

#[component]
pub fn Home() -> Element {
    rsx! { discovery::Home {} }
}

#[component]
pub fn Search() -> Element {
    rsx! { discovery::Search {} }
}

#[component]
pub fn LocalMusic() -> Element {
    rsx! { library::LocalMusicPage {} }
}

#[component]
pub fn Library() -> Element {
    rsx! { library::LibraryPage {} }
}

#[component]
pub fn Favorites() -> Element {
    rsx! { library::FavoritesPage {} }
}

#[component]
pub fn LocalFavorites() -> Element {
    rsx! { library::LocalFavoritesPage {} }
}

#[component]
pub fn Recent() -> Element {
    rsx! { recent::RecentPage {} }
}

#[component]
pub fn Downloads() -> Element {
    rsx! { downloads::DownloadsPage {} }
}

#[component]
pub fn PlaylistDetail(id: String) -> Element {
    rsx! { playlists::PlaylistDetailPage { id: id } }
}

#[component]
pub fn NeteasePlaylistDetail(id: String) -> Element {
    rsx! { netease::NeteasePlaylistDetailPage { id: id } }
}

#[component]
pub fn OnlinePlaylistDetail(platform: String, id: String) -> Element {
    rsx! { discovery::OnlinePlaylistDetail { platform: platform, id: id } }
}

#[component]
pub fn OnlineAlbumDetail(platform: String, id: String) -> Element {
    rsx! { discovery::OnlineAlbumDetail { platform: platform, id: id } }
}

#[component]
pub fn MyOnlinePlaylistDetail(id: String) -> Element {
    rsx! { playlists::MyOnlinePlaylistDetailPage { id: id } }
}

#[component]
pub fn NeteaseHome() -> Element {
    rsx! { netease::NeteaseHomePage {} }
}

#[component]
pub fn PersonalFm() -> Element {
    rsx! { netease::PersonalFmPage {} }
}

#[component]
pub fn Toplist() -> Element {
    rsx! { discovery::Toplist {} }
}

#[component]
pub fn ToplistDetail(platform: String, id: String) -> Element {
    rsx! { discovery::ToplistDetail { platform: platform, id: id } }
}

#[component]
pub fn ArtistDetail(id: String) -> Element {
    rsx! { discovery::ArtistDetail { id } }
}

#[component]
pub fn AlbumDetail(id: String) -> Element {
    rsx! { discovery::AlbumDetail { id } }
}

#[component]
pub fn PlaylistExplore() -> Element {
    rsx! { discovery::PlaylistExplore {} }
}

#[component]
pub fn DailyRecommend() -> Element {
    rsx! { netease::DailyRecommendPage {} }
}

#[component]
pub fn Settings() -> Element {
    rsx! { settings::Settings {} }
}
