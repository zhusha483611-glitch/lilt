//! Online discovery, search, ranking and catalogue detail pages.
//!
//! Provider-backed views keep request state local and consume the
//! [`OnlineSearchService`] contract. Routes without provider capabilities show
//! that limitation instead of fabricating catalogue data.

use dioxus::prelude::*;

use crate::domain::dislike_rules::parse_dislike_rules;
use crate::domain::search_history::SearchHistory;
use crate::model::catalog::{Album, PlaylistDetail, PlaylistSummary, RecommendPlaylist};
use crate::model::song::{Platform, Song, SongPlatform};
use crate::music_api::providers::PlatformSearchProvider;
use crate::music_api::search::{
    OnlineSearchService, SearchCategory as ServiceSearchCategory,
    SearchController as SequencedSearchController, SearchControllerState, SearchExecutionStatus,
    SearchPlatformFilter as ServiceSearchPlatformFilter, SearchRequestId, SearchRequestState,
};
use crate::ui::components::shared::PageFrame;
use crate::ui::pages::search_state::{SearchCategory, SearchPlatformFilter};
use crate::ui::services::{UiServices, ui_services};
use crate::ui::state::{AppStateSignal, app_state};

const DISCOVERY_STYLES: &str = r#"
.discovery-search-controls,.discovery-filter-row{display:flex;flex-wrap:wrap;gap:.6rem;align-items:center}
.discovery-search-controls{margin-bottom:1.25rem;flex-direction:column;align-items:stretch}
.discovery-search-input{width:100%;border:1px solid var(--border-color,#d4d4d8);border-radius:.7rem;padding:.65rem .8rem;background:var(--surface,#fff);color:inherit}
.discovery-results,.discovery-section{margin-top:1.25rem}
.discovery-section h2{font-size:1.15rem;margin:0 0 .75rem}
.discovery-card-grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(13rem,1fr));gap:.75rem}
.discovery-card{display:flex;flex-direction:column;gap:.3rem;border:1px solid var(--border-color,#e4e4e7);border-radius:.75rem;padding:.85rem;text-decoration:none;color:inherit;background:var(--surface,#fff);transition:transform .16s ease,box-shadow .16s ease}
.discovery-card:hover{transform:translateY(-1px);box-shadow:0 6px 18px rgb(0 0 0 / 9%)}
.discovery-card span,.discovery-card small{color:var(--text-secondary,#71717a);font-size:.82rem}
.discovery-song-list{display:flex;flex-direction:column;gap:.4rem;padding:0;margin:0;list-style:none}
.discovery-song-row{display:flex;align-items:center;gap:.7rem;border-bottom:1px solid var(--border-color,#e4e4e7);padding:.6rem 0}
.discovery-song-index{width:1.5rem;text-align:right;color:var(--text-muted,#71717a);font-variant-numeric:tabular-nums}
.discovery-song-main{display:flex;flex:1;min-width:0;flex-direction:column;gap:.2rem}.discovery-song-main strong,.discovery-song-main span{overflow:hidden;text-overflow:ellipsis;white-space:nowrap}.discovery-song-main span,.discovery-song-platform{color:var(--text-secondary,#71717a);font-size:.82rem}
.discovery-play,.discovery-favorite{white-space:nowrap}.discovery-state{border:1px dashed var(--border-color,#d4d4d8);border-radius:.75rem;padding:1.5rem;text-align:center}.discovery-state h2{font-size:1.05rem;margin:0 0 .35rem}.discovery-state p{margin:0;color:var(--text-secondary,#71717a)}
.discovery-state-error{border-color:#fca5a5}.discovery-state-loading{opacity:.8}.discovery-load-more{display:block;margin:1rem auto}.discovery-detail-header{margin:1rem 0 1.25rem}.discovery-detail-header h1{margin:0 0 .45rem}.discovery-detail-header p{margin:.2rem 0;color:var(--text-secondary,#71717a)}
"#;

#[component]
fn DiscoveryStyles() -> Element {
    rsx! { style { "{DISCOVERY_STYLES}" } }
}

/// A route-level state status.  Keeping this value independent from Dioxus
/// makes the loading/error/empty rules easy to exercise with deterministic
/// provider fixtures.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiscoveryStatus {
    Loading,
    Error,
    Empty,
    Ready,
    Unavailable,
}

impl DiscoveryStatus {
    pub fn from_resource<T>(
        pending: bool,
        result: Option<&Result<T, String>>,
        has_content: bool,
    ) -> Self {
        if pending || result.is_none() {
            return Self::Loading;
        }
        if result.is_some_and(Result::is_err) {
            return Self::Error;
        }
        if has_content {
            return Self::Ready;
        }
        Self::Empty
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SearchViewData {
    pub songs: Vec<Song>,
    pub albums: Vec<Album>,
    pub playlists: Vec<PlaylistSummary>,
    pub has_more: bool,
    pub total: u64,
    pub page: u64,
    pub error: Option<String>,
    query: String,
    request_id: SearchRequestId,
}

impl SearchViewData {
    fn from_state(
        state: SearchControllerState,
        request_id: SearchRequestId,
        error: Option<String>,
    ) -> Self {
        Self {
            songs: state.songs,
            albums: state.albums,
            playlists: state.playlists,
            has_more: state.has_more,
            total: state.total,
            page: state.page.max(1),
            error,
            query: state.query,
            request_id,
        }
    }

    pub fn has_content(&self, category: SearchCategory) -> bool {
        match category {
            SearchCategory::Songs => !self.songs.is_empty(),
            SearchCategory::Albums => !self.albums.is_empty(),
            SearchCategory::Playlists => !self.playlists.is_empty(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HomeViewData {
    pub playlists: Vec<RecommendPlaylist>,
}

impl HomeViewData {
    pub fn has_content(&self) -> bool {
        !self.playlists.is_empty()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DetailViewData {
    pub id: String,
    pub title: String,
    pub description: String,
    pub cover: String,
    pub author: String,
    pub songs: Vec<Song>,
    pub total: u64,
    pub page: u64,
    pub has_more: bool,
    pub error: Option<String>,
}

impl DetailViewData {
    pub fn has_content(&self) -> bool {
        !self.songs.is_empty()
    }
}

pub fn platform_from_route(value: &str) -> Option<Platform> {
    match value.trim().to_ascii_lowercase().as_str() {
        "netease" | "wy" => Some(Platform::Netease),
        "qq" | "tx" => Some(Platform::Qq),
        "kuwo" | "kw" => Some(Platform::Kuwo),
        "kugou" | "kg" => Some(Platform::Kugou),
        "migu" | "mg" => Some(Platform::Migu),
        _ => None,
    }
}

fn platform_name(platform: &Platform) -> &'static str {
    match platform {
        Platform::Netease => "网易云",
        Platform::Qq => "QQ 音乐",
        Platform::Kuwo => "酷我",
        Platform::Kugou => "酷狗",
        Platform::Migu => "咪咕",
    }
}

fn status_class(status: DiscoveryStatus) -> &'static str {
    match status {
        DiscoveryStatus::Loading => "discovery-state-loading",
        DiscoveryStatus::Error => "discovery-state-error",
        DiscoveryStatus::Empty => "discovery-state-empty",
        DiscoveryStatus::Ready => "discovery-state-ready",
        DiscoveryStatus::Unavailable => "discovery-state-unavailable",
    }
}

fn song_platform_name(platform: &SongPlatform) -> &'static str {
    match platform {
        SongPlatform::Netease => "网易云",
        SongPlatform::Qq => "QQ 音乐",
        SongPlatform::Kuwo => "酷我",
        SongPlatform::Kugou => "酷狗",
        SongPlatform::Migu => "咪咕",
        SongPlatform::Local => "本地",
    }
}

fn append_unique_songs(target: &mut Vec<Song>, songs: impl IntoIterator<Item = Song>) {
    for song in songs {
        if target
            .iter()
            .any(|item| item.id == song.id && item.platform == song.platform)
        {
            continue;
        }
        target.push(song);
    }
}

struct SearchLoadRequest {
    controller: SequencedSearchController,
    request_id: SearchRequestId,
    query: String,
    platform: SearchPlatformFilter,
    category: SearchCategory,
    page: u64,
    services: UiServices,
    dislike_rules: String,
    history: Vec<String>,
}

async fn load_search(
    SearchLoadRequest {
        controller,
        request_id,
        query,
        platform,
        category,
        page,
        services,
        dislike_rules,
        history,
    }: SearchLoadRequest,
) -> Result<Option<SearchViewData>, (SearchRequestId, String)> {
    let query = query.trim().to_owned();
    let mut normalized_history = SearchHistory::default();
    for item in history.into_iter().rev() {
        normalized_history.add(item);
    }
    let mut state = SearchControllerState {
        history: normalized_history.queries().to_vec(),
        ..SearchControllerState::default()
    };
    if query.is_empty() {
        return Ok(Some(SearchViewData::from_state(state, request_id, None)));
    }

    let service = OnlineSearchService;
    let provider = PlatformSearchProvider;
    let rules = parse_dislike_rules(&dislike_rules);
    let service_platform = match platform {
        SearchPlatformFilter::All => ServiceSearchPlatformFilter::All,
        SearchPlatformFilter::Single(platform) => ServiceSearchPlatformFilter::Single(platform),
    };
    let service_category = match category {
        SearchCategory::Songs => ServiceSearchCategory::Songs,
        SearchCategory::Albums => ServiceSearchCategory::Albums,
        SearchCategory::Playlists => ServiceSearchCategory::Playlists,
    };

    for page_number in 1..=page.max(1) {
        let execution = match service_category {
            ServiceSearchCategory::Songs => {
                let mut cache = {
                    let mut cache = services.cache.borrow_mut();
                    std::mem::take(&mut *cache)
                };
                let execution = controller
                    .search_songs_into(
                        &service,
                        &provider,
                        &mut state,
                        &rules,
                        &mut cache,
                        request_id,
                        service_platform.clone(),
                        &query,
                        page_number,
                    )
                    .await;
                *services.cache.borrow_mut() = cache;
                execution
            }
            ServiceSearchCategory::Albums => {
                let mut cache = {
                    let mut cache = services.cache.borrow_mut();
                    std::mem::take(&mut *cache)
                };
                let execution = controller
                    .search_albums_into(
                        &service,
                        &provider,
                        &mut state,
                        &mut cache,
                        request_id,
                        service_platform.clone(),
                        &query,
                        page_number,
                    )
                    .await;
                *services.cache.borrow_mut() = cache;
                execution
            }
            ServiceSearchCategory::Playlists => {
                let mut cache = {
                    let mut cache = services.cache.borrow_mut();
                    std::mem::take(&mut *cache)
                };
                let execution = controller
                    .search_playlists_into(
                        &service,
                        &provider,
                        &mut state,
                        &mut cache,
                        request_id,
                        service_platform.clone(),
                        &query,
                        page_number,
                    )
                    .await;
                *services.cache.borrow_mut() = cache;
                execution
            }
        };

        match execution.status {
            SearchExecutionStatus::Applied(_) => {}
            SearchExecutionStatus::Stale | SearchExecutionStatus::Cancelled => return Ok(None),
            SearchExecutionStatus::Failed(error) => {
                if page_number > 1 && state.has_results() {
                    return Ok(Some(SearchViewData::from_state(
                        state,
                        request_id,
                        Some(error.to_string()),
                    )));
                }
                return Err((request_id, error.to_string()));
            }
        }
    }

    if controller.request_state(request_id) != SearchRequestState::Current {
        return Ok(None);
    }

    Ok(Some(SearchViewData::from_state(state, request_id, None)))
}

async fn load_home(platform: Platform, services: UiServices) -> Result<HomeViewData, String> {
    let service = OnlineSearchService;
    let provider = PlatformSearchProvider;
    // Playlist search is the stable cross-platform catalogue contract.  It is
    // used as a recommendation feed until a provider exposes a dedicated
    // recommendation endpoint; the view remains the same when that endpoint is
    // added behind `SearchProvider`.
    let playlists = {
        let mut cache = {
            let mut cache = services.cache.borrow_mut();
            std::mem::take(&mut *cache)
        };
        let result = service
            .search_playlists(&provider, &mut cache, platform.clone(), "热门", 8, 1)
            .await;
        *services.cache.borrow_mut() = cache;
        result.playlists
    }
    .into_iter()
    .map(|playlist| RecommendPlaylist {
        id: playlist.id,
        name: playlist.name,
        cover: playlist.cover.unwrap_or_default(),
        play_count: playlist.play_count,
        description: None,
        platform: playlist.platform,
    })
    .collect::<Vec<_>>();

    Ok(HomeViewData { playlists })
}

async fn load_toplist(
    platform: Platform,
    id: String,
    page: u64,
    services: UiServices,
) -> Result<DetailViewData, String> {
    let service = OnlineSearchService;
    let provider = PlatformSearchProvider;
    let mut songs = Vec::new();
    let mut total = 0;
    let mut has_more = false;
    let mut loaded_page = 0;
    let mut info = None;
    let mut error = None;
    for page_number in 1..=page.max(1) {
        let result = {
            let mut cache = {
                let mut cache = services.cache.borrow_mut();
                std::mem::take(&mut *cache)
            };
            let result = service
                .toplist_page(&provider, &mut cache, platform.clone(), &id, page_number)
                .await;
            *services.cache.borrow_mut() = cache;
            result
        };
        let result = match result {
            Ok(result) => result,
            Err(load_error) if !songs.is_empty() => {
                error = Some(load_error.to_string());
                break;
            }
            Err(load_error) => return Err(load_error.to_string()),
        };
        append_unique_songs(&mut songs, result.songs);
        total = result.total;
        has_more = result.has_more;
        loaded_page = page_number;
        if info.is_none() {
            info = result.info;
        }
        if !has_more {
            break;
        }
    }
    total = total.max(songs.len() as u64);
    Ok(DetailViewData {
        id,
        title: info
            .as_ref()
            .map_or_else(|| "排行榜".to_owned(), |detail| detail.name.clone()),
        description: format!("{} · {}", platform_name(&platform), total),
        cover: info
            .as_ref()
            .map_or_else(String::new, |detail| detail.cover.clone()),
        author: info
            .as_ref()
            .map_or_else(String::new, |detail| detail.author.clone()),
        songs,
        total,
        page: loaded_page,
        has_more,
        error,
    })
}

async fn load_playlist(
    platform: Platform,
    id: String,
    page: u64,
    services: UiServices,
) -> Result<DetailViewData, String> {
    let service = OnlineSearchService;
    let provider = PlatformSearchProvider;
    let mut songs = Vec::new();
    let mut info: Option<PlaylistDetail> = None;
    let mut total = 0;
    let mut has_more = false;
    let mut loaded_page = 0;
    let mut error = None;
    for page_number in 1..=page.max(1) {
        let result = {
            let mut cache = {
                let mut cache = services.cache.borrow_mut();
                std::mem::take(&mut *cache)
            };
            let result = service
                .playlist_detail_page(&provider, &mut cache, platform.clone(), &id, page_number)
                .await;
            *services.cache.borrow_mut() = cache;
            result
        };
        let result = match result {
            Ok(result) => result,
            Err(load_error) if !songs.is_empty() => {
                error = Some(load_error.to_string());
                break;
            }
            Err(load_error) => return Err(load_error.to_string()),
        };
        append_unique_songs(&mut songs, result.songs);
        total = result.total;
        has_more = result.has_more;
        loaded_page = page_number;
        if info.is_none() {
            info = result.info;
        }
        if !has_more {
            break;
        }
    }
    total = total.max(songs.len() as u64);
    let detail = info.unwrap_or_else(|| PlaylistDetail {
        id: id.clone(),
        name: "在线歌单".to_owned(),
        description: String::new(),
        cover: String::new(),
        author: String::new(),
        play_count: None,
        songs: Vec::new(),
        platform,
    });
    Ok(DetailViewData {
        id,
        title: detail.name,
        description: detail.description,
        cover: detail.cover,
        author: detail.author,
        songs,
        total,
        page: loaded_page,
        has_more,
        error,
    })
}

async fn load_album(
    platform: Platform,
    id: String,
    services: UiServices,
) -> Result<DetailViewData, String> {
    if platform != Platform::Qq {
        return Err(format!("{} 专辑详情暂不可用", platform_name(&platform)));
    }
    let service = OnlineSearchService;
    let provider = PlatformSearchProvider;
    let detail = {
        let mut cache = {
            let mut cache = services.cache.borrow_mut();
            std::mem::take(&mut *cache)
        };
        let detail = service
            .album_detail(&provider, &mut cache, platform, &id)
            .await;
        *services.cache.borrow_mut() = cache;
        detail
    }
    .ok_or_else(|| "专辑不存在或暂时无法读取".to_owned())?;
    let total = detail.songs.len() as u64;
    Ok(DetailViewData {
        id: detail.id,
        title: detail.name,
        description: detail.description.unwrap_or_default(),
        cover: detail.cover.unwrap_or_default(),
        author: detail.artist,
        songs: detail.songs,
        total,
        page: 1,
        has_more: false,
        error: None,
    })
}

fn select_song(
    mut state: AppStateSignal,
    song: Song,
    queue: Vec<Song>,
    playlist_id: String,
    playlist_name: String,
) {
    let mut app = state.write();
    app.player
        .set_queue(queue, Some(song), Some(playlist_id), Some(playlist_name));
    app.player.status = crate::playback::session::SessionStatus::Idle;
    app.sync_player_snapshot();
}

fn toggle_favorite(
    mut state: AppStateSignal,
    services: &UiServices,
    song: Song,
) -> Result<(), String> {
    let Some(application) = services.library_application.as_ref() else {
        return Err("收藏服务尚未连接".to_owned());
    };
    let mut application = application.borrow_mut();
    let result = if application.is_favorite(&song.id, &song.platform) {
        application.remove_from_favorites(&song.id, &song.platform)
    } else {
        application.add_to_favorites(song)
    };
    result.map_err(|error| error.to_string())?;
    let library = application.library().clone();
    drop(application);
    state.write().library = library;
    Ok(())
}

#[component]
fn StatusNotice(status: DiscoveryStatus, message: String) -> Element {
    let (title, body) = match status {
        DiscoveryStatus::Loading => ("正在加载", message),
        DiscoveryStatus::Error => ("加载失败", message),
        DiscoveryStatus::Empty => ("暂无内容", message),
        DiscoveryStatus::Ready => ("", message),
        DiscoveryStatus::Unavailable => ("暂不可用", message),
    };
    if title.is_empty() {
        return rsx! { p { class: "discovery-inline-message", "{body}" } };
    }
    rsx! {
        div { class: "discovery-state {status_class(status)}", role: "status",
            h2 { "{title}" }
            p { "{body}" }
        }
    }
}

#[component]
fn SongRows(songs: Vec<Song>, playlist_id: String, playlist_name: String) -> Element {
    let state = app_state();
    let services = ui_services().read().clone();
    let action_error = use_signal(|| None::<String>);
    if songs.is_empty() {
        return rsx! { StatusNotice { status: DiscoveryStatus::Empty, message: "还没有歌曲".to_owned() } };
    }
    rsx! {
        p { class: "discovery-inline-message", "选择歌曲会设为播放器当前曲目；此页面尚未接入实际播放。" }
        if let Some(error) = action_error.read().as_ref() {
            StatusNotice { status: DiscoveryStatus::Error, message: error.clone() }
        }
        ol { class: "discovery-song-list",
            for (index, song) in songs.iter().enumerate() {
                {
                    let row_song = song.clone();
                    let queue = songs.clone();
                    let row_state = state;
                    let row_services = services.clone();
                    let mut row_action_error = action_error;
                    let row_id = row_song.id.clone();
                    let row_platform = row_song.platform.clone();
                    let is_favorite = state.read().library.is_favorite(&row_id, &row_platform);
                    let row_key = format!("{}-{}-{:?}", row_id, index, row_platform);
                    let play_value = row_song.clone();
                    let favorite_value = row_song.clone();
                    let row_playlist_id = playlist_id.clone();
                    let row_playlist_name = playlist_name.clone();
                    rsx! {
                        li { key: "{row_key}", class: "discovery-song-row",
                            button {
                                class: "button button-primary discovery-play",
                                aria_label: "设为当前歌曲：{row_song.name}",
                                onclick: move |_| select_song(row_state, play_value.clone(), queue.clone(), row_playlist_id.clone(), row_playlist_name.clone()),
                                "设为当前"
                            }
                            span { class: "discovery-song-index", "{index + 1}" }
                            div { class: "discovery-song-main",
                                strong { "{row_song.name}" }
                                span { "{row_song.artist} · {row_song.album}" }
                            }
                            span { class: "discovery-song-platform", "{song_platform_name(&row_song.platform)}" }
                            button {
                                class: "button button-secondary discovery-favorite",
                                aria_label: if is_favorite { "取消收藏" } else { "收藏" },
                                onclick: move |_| {
                                    match toggle_favorite(row_state, &row_services, favorite_value.clone()) {
                                        Ok(()) => row_action_error.set(None),
                                        Err(error) => row_action_error.set(Some(error)),
                                    }
                                },
                                if is_favorite { "已收藏" } else { "收藏" }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn Search() -> Element {
    let mut query = use_signal(String::new);
    let mut platform = use_signal(|| SearchPlatformFilter::All);
    let mut category = use_signal(|| SearchCategory::Songs);
    let mut page = use_signal(|| 1_u64);
    let request_controller = use_signal(SequencedSearchController::new);
    let services_signal = ui_services();
    let mut app = app_state();
    let mut dislike_rules = use_signal(|| app.read().feature.dislike_rules.clone());

    use_effect(move || {
        let current_rules = app.read().feature.dislike_rules.clone();
        if *dislike_rules.peek() != current_rules {
            request_controller.peek().begin_request();
            dislike_rules.set(current_rules);
        }
    });

    let mut resource = use_resource(move || {
        let controller = request_controller.peek().clone();
        let request_id = controller.begin_request();
        let query_value = query.read().clone();
        let platform_value = platform.read().clone();
        let category_value = *category.read();
        let page_value = *page.read();
        let services = services_signal.read().clone();
        let current_rules = dislike_rules.read().clone();
        let history = app.peek().feature.search_history.clone();
        async move {
            load_search(SearchLoadRequest {
                controller,
                request_id,
                query: query_value,
                platform: platform_value,
                category: category_value,
                page: page_value,
                services,
                dislike_rules: current_rules,
                history,
            })
            .await
        }
    });

    let resource_value = resource.value();
    let history_controller = request_controller.peek().clone();
    use_effect(move || {
        let Some(Ok(Some(value))) = resource_value.read().clone() else {
            return;
        };
        if history_controller.request_state(value.request_id) != SearchRequestState::Current {
            return;
        }
        if value.query.is_empty() {
            return;
        }
        let mut feature = app.peek().feature.clone();
        let current_history = feature.search_history.clone();
        let mut normalized_history = SearchHistory::default();
        for item in feature.search_history.iter().rev() {
            normalized_history.add(item.clone());
        }
        feature.search_history = normalized_history.queries().to_vec();
        feature.add_search_history(&value.query);
        if feature.search_history != current_history {
            app.write().feature = feature;
        }
    });

    let data = resource.value().read().clone();
    let selected_category = *category.read();
    let selected_platform = platform.read().clone();
    let query_value = query.read().clone();
    let page_value = *page.read();
    let current_data = data
        .as_ref()
        .and_then(|result| result.as_ref().ok())
        .and_then(Option::as_ref)
        .filter(|value| {
            request_controller.peek().request_state(value.request_id) == SearchRequestState::Current
        });
    let album_search_unavailable = selected_category == SearchCategory::Albums
        && selected_platform == SearchPlatformFilter::Single(Platform::Netease);
    let status = match (album_search_unavailable, resource.pending()) {
        (true, _) => DiscoveryStatus::Unavailable,
        (false, true) => DiscoveryStatus::Loading,
        (false, false) => match data.as_ref() {
            Some(Err((request_id, _)))
                if request_controller.peek().request_state(*request_id)
                    == SearchRequestState::Current =>
            {
                DiscoveryStatus::Error
            }
            Some(Err(_)) => DiscoveryStatus::Loading,
            Some(Ok(Some(value)))
                if request_controller.peek().request_state(value.request_id)
                    == SearchRequestState::Current =>
            {
                if value.has_content(selected_category) {
                    DiscoveryStatus::Ready
                } else {
                    DiscoveryStatus::Empty
                }
            }
            Some(Ok(None)) | Some(Ok(Some(_))) | None => DiscoveryStatus::Loading,
        },
    };
    let search_error = data
        .as_ref()
        .and_then(|result| result.as_ref().err())
        .filter(|(request_id, _)| {
            request_controller.peek().request_state(*request_id) == SearchRequestState::Current
        })
        .map(|(_, error)| error.clone());

    rsx! {
        PageFrame { title: "搜索".to_owned(), subtitle: "按歌曲、专辑或歌单查找音乐。".to_owned(), DiscoveryStyles {}
            div { class: "discovery-search-controls",
                input {
                    class: "discovery-search-input",
                    value: "{query_value}",
                    placeholder: "输入歌曲、专辑或歌手",
                    aria_label: "搜索关键词",
                    oninput: move |event| {
                        let next_query = event.value();
                        if query.peek().as_str() == next_query.as_str() {
                            return;
                        }
                        request_controller.peek().begin_request();
                        query.set(next_query);
                        page.set(1);
                    },
                }
                div { class: "discovery-filter-row",
                    button {
                        class: if selected_category == SearchCategory::Songs { "button button-primary" } else { "button button-secondary" },
                        onclick: move |_| {
                            if *category.peek() == SearchCategory::Songs && *page.peek() == 1 {
                                return;
                            }
                            request_controller.peek().begin_request();
                            category.set(SearchCategory::Songs);
                            page.set(1);
                        },
                        "歌曲"
                    }
                    button {
                        class: if selected_category == SearchCategory::Albums { "button button-primary" } else { "button button-secondary" },
                        onclick: move |_| {
                            if *category.peek() == SearchCategory::Albums && *page.peek() == 1 {
                                return;
                            }
                            request_controller.peek().begin_request();
                            category.set(SearchCategory::Albums);
                            page.set(1);
                        },
                        "专辑"
                    }
                    button {
                        class: if selected_category == SearchCategory::Playlists { "button button-primary" } else { "button button-secondary" },
                        onclick: move |_| {
                            if *category.peek() == SearchCategory::Playlists && *page.peek() == 1 {
                                return;
                            }
                            request_controller.peek().begin_request();
                            category.set(SearchCategory::Playlists);
                            page.set(1);
                        },
                        "歌单"
                    }
                }
                div { class: "discovery-filter-row",
                    button {
                        class: if *platform.read() == SearchPlatformFilter::All { "button button-primary" } else { "button button-secondary" },
                        onclick: move |_| {
                            if *platform.peek() == SearchPlatformFilter::All && *page.peek() == 1 {
                                return;
                            }
                            request_controller.peek().begin_request();
                            platform.set(SearchPlatformFilter::All);
                            page.set(1);
                        },
                        "全部平台"
                    }
                    for item in SearchPlatformFilter::ALL_PLATFORMS {
                        {
                            let selected = *platform.read() == SearchPlatformFilter::Single(item.clone());
                            let next_platform = item.clone();
                            rsx! {
                                button {
                                    class: if selected { "button button-primary" } else { "button button-secondary" },
                                    onclick: move |_| {
                                        let next_platform = SearchPlatformFilter::Single(next_platform.clone());
                                        if *platform.peek() == next_platform && *page.peek() == 1 {
                                            return;
                                        }
                                        request_controller.peek().begin_request();
                                        platform.set(next_platform);
                                        page.set(1);
                                    },
                                    "{platform_name(&item)}"
                                }
                            }
                        }
                    }
                }
            }
            div { class: "discovery-results",
                match status {
                    DiscoveryStatus::Loading => rsx! { StatusNotice { status, message: "正在读取在线服务".to_owned() } },
                    DiscoveryStatus::Error => rsx! {
                        StatusNotice { status, message: search_error.clone().unwrap_or_else(|| "暂时无法读取搜索结果".to_owned()) }
                        button {
                            class: "button button-secondary discovery-load-more",
                            onclick: move |_| resource.restart(),
                            "重试"
                        }
                    },
                    DiscoveryStatus::Empty => rsx! { StatusNotice { status, message: if query_value.trim().is_empty() { "输入关键词开始搜索".to_owned() } else { "没有匹配的内容".to_owned() } } },
                    DiscoveryStatus::Unavailable => rsx! {
                        StatusNotice {
                            status,
                            message: "网易云专辑搜索需连接已认证服务，目前暂不可用。".to_owned()
                        }
                    },
                    DiscoveryStatus::Ready => rsx! {
                        if let Some(value) = current_data {
                            if let Some(error) = value.error.clone() {
                                StatusNotice { status: DiscoveryStatus::Error, message: error }
                                button {
                                    class: "button button-secondary discovery-load-more",
                                    onclick: move |_| resource.restart(),
                                    "重试"
                                }
                            }
                            if selected_category == SearchCategory::Songs {
                                SongRows {
                                    songs: value.songs.clone(),
                                    playlist_id: format!("search-{}", value.page),
                                    playlist_name: format!("搜索：{}", query_value),
                                }
                            }
                            if selected_category == SearchCategory::Albums {
                                div { class: "discovery-card-grid",
                                    for album in value.albums.iter() {
                                        {
                                            let href = format!("/online-album/{}/{}/", platform_name_for_route(&album.platform), album.id);
                                            rsx! { a { class: "discovery-card", href: "{href}",
                                                strong { "{album.name}" }
                                                span { "{album.artist}" }
                                                small { "{platform_name(&album.platform)}" }
                                            } }
                                        }
                                    }
                                }
                            }
                            if selected_category == SearchCategory::Playlists {
                                div { class: "discovery-card-grid",
                                    for playlist in value.playlists.iter() {
                                        {
                                            let href = format!("/online-playlist/{}/{}/", platform_name_for_route(&playlist.platform), playlist.id);
                                            rsx! { a { class: "discovery-card", href: "{href}",
                                                strong { "{playlist.name}" }
                                                if let Some(count) = playlist.track_count {
                                                    span { "{count} 首歌曲" }
                                                }
                                                small { "{platform_name(&playlist.platform)}" }
                                            } }
                                        }
                                    }
                                }
                            }
                            if value.has_more && value.error.is_none() {
                                button {
                                    class: "button button-secondary discovery-load-more",
                                    onclick: move |_| {
                                        let next_page = page_value.saturating_add(1);
                                        if next_page == page_value {
                                            return;
                                        }
                                        request_controller.peek().begin_request();
                                        page.set(next_page);
                                    },
                                    "加载更多"
                                }
                            }
                        }
                    },
                }
            }
        }
    }
}

fn platform_name_for_route(platform: &Platform) -> &'static str {
    match platform {
        Platform::Netease => "netease",
        Platform::Qq => "qq",
        Platform::Kuwo => "kuwo",
        Platform::Kugou => "kugou",
        Platform::Migu => "migu",
    }
}

#[component]
pub fn Home() -> Element {
    let mut platform = use_signal(|| Platform::Netease);
    let services_signal = ui_services();
    let mut resource = use_resource(move || {
        let platform_value = platform.read().clone();
        let services = services_signal.read().clone();
        async move { load_home(platform_value, services).await }
    });
    let data = resource.value().read().clone();
    let status = DiscoveryStatus::from_resource(
        resource.pending(),
        data.as_ref(),
        data.as_ref()
            .and_then(|result| result.as_ref().ok())
            .is_some_and(HomeViewData::has_content),
    );
    let selected_platform = platform.read().clone();
    rsx! {
        PageFrame { title: "首页".to_owned(), subtitle: "发现在线歌单。".to_owned(), DiscoveryStyles {}
            div { class: "discovery-filter-row",
                for item in SearchPlatformFilter::ALL_PLATFORMS {
                    {
                        let selected = selected_platform == item;
                        let next_platform = item.clone();
                        rsx! { button {
                            class: if selected { "button button-primary" } else { "button button-secondary" },
                            onclick: move |_| platform.set(next_platform.clone()),
                            "{platform_name(&item)}"
                        } }
                    }
                }
            }
            match status {
                DiscoveryStatus::Loading => rsx! { StatusNotice { status, message: "正在读取推荐内容".to_owned() } },
                DiscoveryStatus::Error => rsx! {
                    StatusNotice {
                        status,
                        message: data.as_ref().and_then(|result| result.as_ref().err()).cloned().unwrap_or_else(|| "推荐内容加载失败".to_owned())
                    }
                    button {
                        class: "button button-secondary discovery-load-more",
                        onclick: move |_| resource.restart(),
                        "重试"
                    }
                },
                DiscoveryStatus::Empty => rsx! { StatusNotice { status, message: "暂无推荐内容".to_owned() } },
                DiscoveryStatus::Unavailable => rsx! {},
                DiscoveryStatus::Ready => rsx! {
                    if let Some(value) = data.as_ref().and_then(|result| result.as_ref().ok()) {
                        section { class: "discovery-section",
                            h2 { "推荐歌单" }
                            div { class: "discovery-card-grid",
                                for playlist in value.playlists.iter() {
                                    {
                                        let href = format!("/online-playlist/{}/{}/", platform_name_for_route(&playlist.platform), playlist.id);
                                        rsx! { a { class: "discovery-card", href: "{href}",
                                            strong { "{playlist.name}" }
                                            small { "{platform_name(&playlist.platform)}" }
                                        } }
                                    }
                                }
                            }
                        }
                    }
                },
            }
        }
    }
}

#[component]
pub fn PlaylistExplore() -> Element {
    let mut platform = use_signal(|| Platform::Netease);
    let services_signal = ui_services();
    let mut resource = use_resource(move || {
        let platform_value = platform.read().clone();
        let services = services_signal.read().clone();
        async move {
            let data = load_home(platform_value, services).await?;
            Ok::<Vec<RecommendPlaylist>, String>(data.playlists)
        }
    });
    let data = resource.value().read().clone();
    let status = DiscoveryStatus::from_resource(
        resource.pending(),
        data.as_ref(),
        data.as_ref()
            .and_then(|result| result.as_ref().ok())
            .is_some_and(|value| !value.is_empty()),
    );
    let selected_platform = platform.read().clone();
    rsx! {
        PageFrame { title: "歌单广场".to_owned(), subtitle: "浏览平台推荐歌单。".to_owned(), DiscoveryStyles {}
            div { class: "discovery-filter-row",
                for item in SearchPlatformFilter::ALL_PLATFORMS {
                    {
                        let selected = selected_platform == item;
                        let next_platform = item.clone();
                        rsx! { button {
                            class: if selected { "button button-primary" } else { "button button-secondary" },
                            onclick: move |_| platform.set(next_platform.clone()),
                            "{platform_name(&item)}"
                        } }
                    }
                }
            }
            match status {
                DiscoveryStatus::Loading => rsx! { StatusNotice { status, message: "正在读取歌单".to_owned() } },
                DiscoveryStatus::Error => rsx! {
                    StatusNotice {
                        status,
                        message: data.as_ref().and_then(|result| result.as_ref().err()).cloned().unwrap_or_else(|| "歌单加载失败".to_owned())
                    }
                    button {
                        class: "button button-secondary discovery-load-more",
                        onclick: move |_| resource.restart(),
                        "重试"
                    }
                },
                DiscoveryStatus::Empty => rsx! { StatusNotice { status, message: "暂无歌单".to_owned() } },
                DiscoveryStatus::Unavailable => rsx! {},
                DiscoveryStatus::Ready => rsx! {
                    if let Some(playlists) = data.as_ref().and_then(|result| result.as_ref().ok()) {
                        div { class: "discovery-card-grid",
                            for playlist in playlists.iter() {
                                {
                                    let href = format!("/online-playlist/{}/{}/", platform_name_for_route(&playlist.platform), playlist.id);
                                    rsx! { a { class: "discovery-card", href: "{href}",
                                        strong { "{playlist.name}" }
                                        if let Some(count) = playlist.play_count {
                                            span { "播放 {count} 次" }
                                        }
                                        small { "{platform_name(&playlist.platform)}" }
                                    } }
                                }
                            }
                        }
                    }
                },
            }
        }
    }
}

#[component]
pub fn Toplist() -> Element {
    rsx! {
        PageFrame { title: "排行榜".to_owned(), subtitle: "查看各平台热门榜单。".to_owned(), DiscoveryStyles {}
            StatusNotice {
                status: DiscoveryStatus::Unavailable,
                message: "平台排行榜列表尚未接入，暂时无法显示榜单。".to_owned()
            }
        }
    }
}

#[component]
pub fn ToplistDetail(platform: String, id: String) -> Element {
    detail_page(platform, id, "排行榜", load_toplist)
}

#[component]
pub fn OnlinePlaylistDetail(platform: String, id: String) -> Element {
    detail_page(platform, id, "在线歌单", load_playlist)
}

#[component]
pub fn OnlineAlbumDetail(platform: String, id: String) -> Element {
    let platform_value = platform_from_route(&platform);
    let services_signal = ui_services();
    let mut resource = use_resource(move || {
        let id_value = id.clone();
        let services = services_signal.read().clone();
        let platform_value = platform_value.clone();
        async move {
            let Some(platform_value) = platform_value else {
                return Err("未知音乐平台".to_owned());
            };
            load_album(platform_value, id_value, services).await
        }
    });
    render_detail_page(&mut resource, "在线专辑")
}

#[component]
pub fn AlbumDetail(id: String) -> Element {
    rsx! { OnlineAlbumDetail { platform: "netease".to_owned(), id } }
}

#[component]
pub fn ArtistDetail(id: String) -> Element {
    rsx! {
        PageFrame { title: "歌手".to_owned(), subtitle: "歌手详情。".to_owned(), DiscoveryStyles {}
            StatusNotice {
                status: DiscoveryStatus::Unavailable,
                message: format!("歌手 ID：{id}。网易云歌手详情暂未接入，暂时无法显示歌曲。")
            }
        }
    }
}

fn detail_page<F, Fut>(platform: String, id: String, kind: &'static str, loader: F) -> Element
where
    F: Fn(Platform, String, u64, UiServices) -> Fut + Copy + 'static,
    Fut: std::future::Future<Output = Result<DetailViewData, String>> + 'static,
{
    let platform_value = platform_from_route(&platform);
    let page = use_signal(|| 1_u64);
    let services_signal = ui_services();
    let mut resource = use_resource(move || {
        let id_value = id.clone();
        let page_value = *page.read();
        let services = services_signal.read().clone();
        let platform_value = platform_value.clone();
        async move {
            let Some(platform_value) = platform_value else {
                return Err("未知音乐平台".to_owned());
            };
            loader(platform_value, id_value, page_value, services).await
        }
    });
    render_detail_page_with_kind(&mut resource, kind, page)
}

fn render_detail_page(
    resource: &mut Resource<Result<DetailViewData, String>>,
    kind: &'static str,
) -> Element {
    render_detail_page_with_kind(resource, kind, use_signal(|| 1_u64))
}

fn render_detail_page_with_kind(
    resource: &mut Resource<Result<DetailViewData, String>>,
    kind: &'static str,
    mut page: Signal<u64>,
) -> Element {
    let data = resource.value().read().clone();
    let has_loaded_content = data
        .as_ref()
        .and_then(|result| result.as_ref().ok())
        .is_some_and(DetailViewData::has_content);
    let status = match (resource.pending(), has_loaded_content) {
        (true, true) => DiscoveryStatus::Ready,
        (pending, has_content) => {
            DiscoveryStatus::from_resource(pending, data.as_ref(), has_content)
        }
    };
    let page_value = *page.read();
    let loading = resource.pending();
    let resource_handle = *resource;
    rsx! {
        PageFrame { title: kind.to_owned(), subtitle: "在线内容详情。".to_owned(), DiscoveryStyles {}
            match status {
                DiscoveryStatus::Loading => rsx! { StatusNotice { status, message: "正在读取详情".to_owned() } },
                DiscoveryStatus::Error => rsx! {
                    StatusNotice { status, message: data.as_ref().and_then(|result| result.as_ref().err()).cloned().unwrap_or_else(|| "详情加载失败".to_owned()) }
                    button {
                        class: "button button-secondary discovery-load-more",
                        onclick: move |_| {
                            let mut resource = resource_handle;
                            resource.restart();
                        },
                        "重试"
                    }
                },
                DiscoveryStatus::Empty => rsx! { StatusNotice { status, message: "暂无歌曲".to_owned() } },
                DiscoveryStatus::Unavailable => rsx! {},
                DiscoveryStatus::Ready => rsx! {
                    if let Some(value) = data.as_ref().and_then(|result| result.as_ref().ok()) {
                        if loading {
                            StatusNotice { status: DiscoveryStatus::Loading, message: "正在读取下一页".to_owned() }
                        }
                        div { class: "discovery-detail-header",
                            h1 { "{value.title}" }
                            if !value.author.is_empty() { p { "{value.author}" } }
                            if !value.description.is_empty() { p { "{value.description}" } }
                            p { "{value.total} 首歌曲" }
                        }
                        if !loading {
                            if let Some(error) = value.error.clone() {
                                StatusNotice { status: DiscoveryStatus::Error, message: error }
                                button {
                                    class: "button button-secondary discovery-load-more",
                                    onclick: move |_| {
                                        let mut resource = resource_handle;
                                        resource.restart();
                                    },
                                    "重试"
                                }
                            }
                        }
                        SongRows { songs: value.songs.clone(), playlist_id: format!("detail-{}", value.id), playlist_name: value.title.clone() }
                        if value.has_more && value.error.is_none() && !loading {
                            button {
                                class: "button button-secondary discovery-load-more",
                                onclick: move |_| page.set(page_value.saturating_add(1)),
                                "加载更多"
                            }
                        }
                    }
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::song::SongPlatform;

    fn song(id: &str, platform: SongPlatform) -> Song {
        serde_json::from_value(serde_json::json!({
            "id": id,
            "name": id,
            "artist": "artist",
            "album": "album",
            "duration": 1.0,
            "platform": platform,
        }))
        .unwrap()
    }

    #[test]
    fn route_platform_accepts_names_and_aliases() {
        assert_eq!(platform_from_route("netease"), Some(Platform::Netease));
        assert_eq!(platform_from_route("TX"), Some(Platform::Qq));
        assert_eq!(platform_from_route("unknown"), None);
    }

    #[test]
    fn appending_pages_deduplicates_song_identity() {
        let mut songs = vec![song("1", SongPlatform::Qq)];
        append_unique_songs(
            &mut songs,
            vec![
                song("1", SongPlatform::Qq),
                song("1", SongPlatform::Kuwo),
                song("2", SongPlatform::Qq),
            ],
        );
        assert_eq!(songs.len(), 3);
        assert_eq!(songs[1].platform, SongPlatform::Kuwo);
    }

    #[test]
    fn status_prioritizes_pending_and_error_before_empty() {
        assert_eq!(
            DiscoveryStatus::from_resource::<()>(true, None, false),
            DiscoveryStatus::Loading
        );
        assert_eq!(
            DiscoveryStatus::from_resource(false, Some(&Err::<(), _>("x".to_owned())), false),
            DiscoveryStatus::Error
        );
        assert_eq!(
            DiscoveryStatus::from_resource(false, Some(&Ok(())), false),
            DiscoveryStatus::Empty
        );
        assert_eq!(
            DiscoveryStatus::from_resource(false, Some(&Ok(())), true),
            DiscoveryStatus::Ready
        );
    }
}
