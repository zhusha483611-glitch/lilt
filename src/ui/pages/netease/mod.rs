//! Netease-only routes.
//!
//! The pages consume the persisted [`NeteaseAuthDocumentState`] and the typed
//! native auth contract.  They do not infer a logged-in user from a stale
//! playlist cache: every page has the same login gate and every authenticated
//! request is constructed with the stored Cookie.

use dioxus::prelude::*;

use crate::model::netease_auth::{
    NeteaseLoginType, NeteasePlaylistSummaryData, NeteaseUserData, NeteaseUserPlaylistsData,
};
use crate::model::song::Song;
use crate::ui::components::netease::{
    FmControls, LoginGate, LoginModal, MvModal, MvPlaybackState, PlaylistEditForm, PlaylistEditor,
    QrLoginState, QrScannedUser,
};
use crate::ui::components::shared::{CoverImage, PageFrame, SongRow, StateNotice};
use crate::ui::state::app_state;

#[cfg(not(target_arch = "wasm32"))]
use crate::netease::domain_dto::{
    NeteaseLikeRequest, NeteasePlaylistEditRequest, NeteasePlaylistTrackEditRequest,
    NeteasePlaylistTrackOperation,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::netease::{auth::NeteaseAuth, domain::NeteaseDomain};

#[derive(Clone, Debug, PartialEq)]
struct PlaylistCard {
    id: i64,
    name: String,
    cover: String,
    track_count: i64,
}

#[derive(Clone, Debug, PartialEq)]
struct HomeData {
    playlists: Vec<PlaylistCard>,
}

#[derive(Clone, Debug, PartialEq)]
struct PlaylistInfoData {
    name: String,
    description: String,
    track_count: i64,
    creator_user_id: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
struct PlaylistData {
    id: i64,
    info: PlaylistInfoData,
    songs: Vec<Song>,
    has_more: bool,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or_default()
}

fn error_text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn mv_playback_state(
    loading: bool,
    result: Option<&Result<Option<String>, String>>,
) -> MvPlaybackState {
    if loading || result.is_none() {
        return MvPlaybackState::Loading;
    }
    match result.unwrap() {
        Ok(Some(url)) if !url.trim().is_empty() => MvPlaybackState::Ready { url: url.clone() },
        Ok(Some(_)) | Ok(None) => MvPlaybackState::Empty,
        Err(message) => MvPlaybackState::Error(message.clone()),
    }
}

#[cfg(not(target_arch = "wasm32"))]
async fn load_mv(cookie: String, id: i64) -> Result<Option<String>, String> {
    if id <= 0 {
        return Err("MV ID 无效".to_owned());
    }
    let api = NeteaseDomain::with_cookie(cookie);
    api.mv_url_fallback(id, &[1080, 720, 480, 240])
        .await
        .map(|playback| playback.map(|value| value.url))
        .map_err(error_text)
}

#[cfg(target_arch = "wasm32")]
async fn load_mv(_: String, id: i64) -> Result<Option<String>, String> {
    if id <= 0 {
        return Err("MV ID 无效".to_owned());
    }
    // Netease's public MV endpoint is called without a Cookie. Unlike the
    // authenticated session APIs, its browser CORS availability is not known
    // until the supported endpoint is checked in the target browser.
    Err("网易云 MV 地址服务暂未验证浏览器 CORS 支持".to_owned())
}

#[cfg(target_arch = "wasm32")]
const WEB_AUTH_BLOCKER: &str =
    "网易云登录需要同源且允许凭据的 CORS 代理；当前浏览器端尚未接入代理服务。";

#[cfg(not(target_arch = "wasm32"))]
async fn load_home(cookie: String, user_id: i64) -> Result<HomeData, String> {
    if cookie.trim().is_empty() || user_id <= 0 {
        return Err("登录会话已失效，请重新登录".to_owned());
    }
    let api = NeteaseDomain::with_cookie(cookie);
    api.user_playlist_groups(user_id)
        .await
        .map(|groups| HomeData {
            playlists: groups
                .playlists
                .into_iter()
                .map(|playlist| PlaylistCard {
                    id: playlist.id,
                    name: playlist.name,
                    cover: playlist.cover,
                    track_count: playlist.track_count,
                })
                .collect(),
        })
        .map_err(error_text)
}

#[cfg(target_arch = "wasm32")]
async fn load_home(_: String, _: i64) -> Result<HomeData, String> {
    Err(WEB_AUTH_BLOCKER.to_owned())
}

#[cfg(not(target_arch = "wasm32"))]
async fn load_playlist(cookie: String, id: i64) -> Result<PlaylistData, String> {
    if cookie.trim().is_empty() || id <= 0 {
        return Err("歌单 ID 或登录会话无效".to_owned());
    }
    let api = NeteaseDomain::with_cookie(cookie);
    let info = api
        .playlist_info(id)
        .await
        .map_err(error_text)?
        .ok_or_else(|| "歌单不存在或已被删除".to_owned())?;
    let page = api
        .playlist_detail_page(id, 500, 0)
        .await
        .map_err(error_text)?;
    Ok(PlaylistData {
        id,
        info: PlaylistInfoData {
            name: info.name,
            description: info.description,
            track_count: info.track_count,
            creator_user_id: info.creator.map(|creator| creator.user_id),
        },
        songs: page.songs,
        has_more: page.has_more,
    })
}

#[cfg(target_arch = "wasm32")]
async fn load_playlist(_: String, _: i64) -> Result<PlaylistData, String> {
    Err(WEB_AUTH_BLOCKER.to_owned())
}

#[cfg(not(target_arch = "wasm32"))]
async fn load_daily(cookie: String) -> Result<Vec<Song>, String> {
    if cookie.trim().is_empty() {
        return Err("登录会话已失效，请重新登录".to_owned());
    }
    NeteaseDomain::with_cookie(cookie)
        .daily_recommend()
        .await
        .map_err(error_text)
}

#[cfg(target_arch = "wasm32")]
async fn load_daily(_: String) -> Result<Vec<Song>, String> {
    Err(WEB_AUTH_BLOCKER.to_owned())
}

#[cfg(not(target_arch = "wasm32"))]
async fn load_fm(cookie: String) -> Result<Vec<Song>, String> {
    if cookie.trim().is_empty() {
        return Err("登录会话已失效，请重新登录".to_owned());
    }
    NeteaseDomain::with_cookie(cookie)
        .personal_fm()
        .await
        .map_err(error_text)
}

#[cfg(not(target_arch = "wasm32"))]
async fn refresh_account_data(
    mut state: crate::ui::state::AppStateSignal,
    cookie: String,
    user_id: i64,
) {
    let api = NeteaseDomain::with_cookie(cookie);
    if let Ok(groups) = api.user_playlist_groups(user_id).await {
        let map_playlists = |playlists: Vec<crate::netease::auth::NeteasePlaylistSummary>| {
            playlists
                .into_iter()
                .map(|playlist| NeteasePlaylistSummaryData {
                    id: serde_json::json!(playlist.id),
                    name: playlist.name,
                    cover: Some(playlist.cover),
                    description: Some(playlist.description),
                    track_count: Some(playlist.track_count),
                    play_count: Some(playlist.play_count),
                    subscribed: Some(playlist.subscribed),
                })
                .collect()
        };
        state.write().auth.user_playlists = NeteaseUserPlaylistsData {
            user_id,
            playlists: map_playlists(groups.playlists),
            created_playlists: map_playlists(groups.created_playlists),
            collected_playlists: map_playlists(groups.collected_playlists),
            last_updated: Some(now_ms()),
        };
    }
    if let Ok(ids) = api.likelist(user_id).await {
        state.write().auth.set_like_song_ids(ids);
    }
}

#[cfg(target_arch = "wasm32")]
async fn load_fm(_: String) -> Result<Vec<Song>, String> {
    Err(WEB_AUTH_BLOCKER.to_owned())
}

/// Owns the QR/Cookie actions shared by each login-gated page.
#[component]
fn NeteaseLoginPrompt() -> Element {
    let state = app_state();
    let mut modal_open = use_signal(|| false);
    let qr = use_signal(QrLoginState::default);
    let mut cookie_input = use_signal(String::new);
    let cookie_error = use_signal(|| None::<String>);
    let busy = use_signal(|| false);

    let mut poll_enabled = use_signal(|| false);
    #[cfg(not(target_arch = "wasm32"))]
    use_future(move || {
        let mut qr = qr;
        let mut state = state;
        let mut busy = busy;
        let mut poll_enabled = poll_enabled;
        let mut modal_open = modal_open;
        async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_millis(
                    crate::netease::auth::QR_POLL_INTERVAL_MS,
                ))
                .await;
                if !poll_enabled() || !qr.read().is_polling() || busy() {
                    continue;
                }
                let Some(key) = qr.read().key.clone() else {
                    continue;
                };
                busy.set(true);
                let api = NeteaseAuth::default();
                let result = api.qr_status(&key).await;
                if !poll_enabled() || qr.read().key.as_deref() != Some(key.as_str()) {
                    busy.set(false);
                    continue;
                }
                match result {
                    Ok(status) => {
                        let scanned_user = status.nickname.clone().map(|nickname| QrScannedUser {
                            nickname,
                            avatar_url: status.avatar_url.clone(),
                        });
                        let next = qr.read().clone().apply_code(status.code, scanned_user);
                        qr.set(next);
                        if status.code == 803 {
                            match NeteaseAuth::new(Some(status.cookie.clone()))
                                .user_account()
                                .await
                            {
                                Ok(Some(account)) => {
                                    let cookie = status.cookie.clone();
                                    state.write().auth.set_login_data(
                                        NeteaseUserData::from(&account),
                                        cookie.clone(),
                                        NeteaseLoginType::Qr,
                                        None,
                                        now_ms(),
                                    );
                                    spawn(async move {
                                        refresh_account_data(state, cookie, account.user_id).await;
                                    });
                                    poll_enabled.set(false);
                                    modal_open.set(false);
                                }
                                Ok(None) => {
                                    let next = qr.read().clone().error("无法读取网易云账号信息");
                                    qr.set(next);
                                }
                                Err(error) => {
                                    let next = qr.read().clone().error(error_text(error));
                                    qr.set(next);
                                    poll_enabled.set(false);
                                }
                            }
                        }
                        if status.code == 800 || status.code == 803 {
                            poll_enabled.set(false);
                        }
                    }
                    Err(error) => {
                        let next = qr.read().clone().error(error_text(error));
                        qr.set(next);
                        poll_enabled.set(false);
                    }
                }
                busy.set(false);
            }
        }
    });

    let refresh_qr = {
        let mut qr = qr;
        let mut busy = busy;
        let mut poll_enabled = poll_enabled;
        move |_| {
            poll_enabled.set(false);
            busy.set(true);
            qr.set(QrLoginState::loading());
            #[cfg(not(target_arch = "wasm32"))]
            {
                let mut qr = qr;
                let mut busy = busy;
                let mut poll_enabled = poll_enabled;
                spawn(async move {
                    match NeteaseAuth::default().qr_key().await {
                        Ok(key) => {
                            qr.set(QrLoginState::waiting(key.unikey).with_image(key.qrimg));
                            poll_enabled.set(true);
                        }
                        Err(error) => {
                            qr.set(QrLoginState::default().error(error_text(error)));
                            poll_enabled.set(false);
                        }
                    }
                    busy.set(false);
                });
            }
            #[cfg(target_arch = "wasm32")]
            {
                qr.set(QrLoginState::default().error(WEB_AUTH_BLOCKER));
                busy.set(false);
            }
        }
    };

    let submit_cookie = {
        let mut busy = busy;
        let mut cookie_error = cookie_error;
        let cookie_input = cookie_input;
        move |_| {
            let cookie = cookie_input.read().trim().to_owned();
            if cookie.is_empty() {
                cookie_error.set(Some("请输入 Cookie".to_owned()));
                return;
            }
            cookie_error.set(None);
            busy.set(true);
            #[cfg(not(target_arch = "wasm32"))]
            {
                let mut state = state;
                let mut busy = busy;
                let mut cookie_error = cookie_error;
                spawn(async move {
                    let api = NeteaseAuth::new(Some(cookie.clone()));
                    match api.validate_cookie().await {
                        Ok(account) => {
                            state.write().auth.set_login_data(
                                NeteaseUserData::from(&account),
                                cookie.clone(),
                                NeteaseLoginType::Cookie,
                                None,
                                now_ms(),
                            );
                            spawn(async move {
                                refresh_account_data(state, cookie, account.user_id).await;
                            });
                            modal_open.set(false);
                        }
                        Err(error) => cookie_error.set(Some(error_text(error))),
                    }
                    busy.set(false);
                });
            }
            #[cfg(target_arch = "wasm32")]
            {
                cookie_error.set(Some(WEB_AUTH_BLOCKER.to_owned()));
                busy.set(false);
            }
        }
    };

    let open_modal = {
        let mut modal_open = modal_open;
        let mut refresh_qr = refresh_qr;
        move |_| {
            modal_open.set(true);
            refresh_qr(());
        }
    };
    let authenticated = state.read().auth.is_logged_in;
    rsx! {
        LoginGate { authenticated, on_login: open_modal }
        LoginModal {
            open: modal_open(),
            qr: qr(),
            cookie_input: cookie_input(),
            cookie_error: cookie_error(),
            busy: busy(),
            on_close: move |_| {
                modal_open.set(false);
                poll_enabled.set(false);
            },
            on_refresh_qr: refresh_qr,
            on_cookie_input: move |value| cookie_input.set(value),
            on_cookie_submit: submit_cookie,
        }
    }
}

/// Netease home: account summary and cached/remote user playlists.
#[component]
pub fn NeteaseHomePage() -> Element {
    let state = app_state();
    let session = use_memo(move || {
        let auth = state.read().auth.clone();
        let user_id = auth
            .user_data
            .as_ref()
            .map(|user| user.user_id)
            .unwrap_or_default();
        (
            auth.is_logged_in,
            auth.cookie.clone().unwrap_or_default(),
            user_id,
            auth.user_data
                .as_ref()
                .map(|user| user.nickname.clone())
                .unwrap_or_else(|| "网易云用户".to_owned()),
        )
    });
    let mut resource = use_resource({
        move || {
            let (_, cookie, user_id, _) = session.read().clone();
            async move { load_home(cookie, user_id).await }
        }
    });
    let loaded = resource.value().read().clone();
    let (authenticated, _, _, nickname) = session.read().clone();
    let playlists = loaded
        .as_ref()
        .and_then(|result| result.as_ref().ok())
        .map(|data| data.playlists.clone())
        .unwrap_or_default();
    let loading = *resource.state().read() == UseResourceState::Pending;
    let retry = move |_| resource.restart();
    let mut mv_input = use_signal(String::new);
    let mut mv_error = use_signal(|| None::<String>);
    let mut mv_id = use_signal(|| None::<i64>);
    let mut mv_open = use_signal(|| false);
    let mut mv_resource = use_resource({
        move || {
            let id = *mv_id.read();
            async move {
                match id {
                    Some(id) => load_mv(String::new(), id).await,
                    None => Ok(None),
                }
            }
        }
    });
    let mv_loaded = mv_resource.value().read().clone();
    let mv_state = mv_playback_state(mv_resource.pending(), mv_loaded.as_ref());
    let open_mv = move |_| {
        let parsed = mv_input.read().trim().parse::<i64>();
        let Ok(id) = parsed else {
            mv_error.set(Some("请输入有效的 MV ID".to_owned()));
            return;
        };
        if id <= 0 {
            mv_error.set(Some("请输入有效的 MV ID".to_owned()));
            return;
        }
        mv_error.set(None);
        mv_id.set(Some(id));
        mv_open.set(true);
    };
    let retry_mv = move |_| mv_resource.restart();
    if !authenticated {
        return rsx! {
            PageFrame { title: "网易云音乐".to_owned(), subtitle: "登录后访问网易云专属内容。".to_owned(),
                NeteaseLoginPrompt {}
            }
        };
    }
    rsx! {
        PageFrame { title: "网易云音乐".to_owned(), subtitle: "你的网易云账号、歌单和个性化入口。".to_owned(),
            style { {include_str!("../../components/netease/styles.css")} }
            div { class: "netease-account-summary",
                strong { "{nickname}" }
                if loading { p { "正在读取歌单…" } } else { p { "{playlists.len()} 个歌单" } }
            }
            div { class: "page-toolbar",
                a { class: "button button-primary", href: "/daily-recommend", "每日推荐" }
                a { class: "button button-secondary", href: "/personal-fm", "私人 FM" }
                button { class: "button button-quiet", onclick: retry, "刷新" }
            }
            section { class: "netease-mv-lookup",
                label { "按 MV ID 播放"
                    input {
                        r#type: "text",
                        inputmode: "numeric",
                        value: mv_input(),
                        placeholder: "网易云 MV ID",
                        aria_label: "网易云 MV ID",
                        oninput: move |event| mv_input.set(event.value()),
                    }
                }
                button { class: "button button-secondary", onclick: open_mv, "播放 MV" }
                if let Some(message) = mv_error.read().as_deref() {
                    p { class: "netease-form-error", role: "alert", "{message}" }
                }
            }
            if loading { p { class: "state-loading", role: "status", "正在读取网易云歌单…" } }
            if let Some(error) = loaded
                .as_ref()
                .and_then(|result| result.as_ref().err())
            {
                p { class: "netease-form-error", role: "alert", "{error}" }
            }
            if !loading && loaded.as_ref().is_some_and(Result::is_ok) && playlists.is_empty() {
                StateNotice { status: crate::ui::components::shared::PageStatus::Empty, action_href: "/daily-recommend".to_owned(), action_label: "打开每日推荐".to_owned() }
            }
            if !playlists.is_empty() {
                section { class: "netease-playlist-grid", aria_label: "网易云歌单",
                    for playlist in playlists {
                        a { class: "netease-playlist-card", href: "/netease-playlist/{playlist.id}",
                            if !playlist.cover.is_empty() { img { src: "{playlist.cover}", alt: "{playlist.name}" } }
                            strong { "{playlist.name}" }
                            span { "{playlist.track_count} 首歌曲" }
                        }
                    }
                }
            }
            MvModal {
                open: mv_open(),
                title: mv_id().map(|id| format!("网易云 MV · {id}")).unwrap_or_else(|| "网易云 MV".to_owned()),
                state: mv_state,
                on_close: move |_| mv_open.set(false),
                on_retry: retry_mv,
            }
        }
    }
}

/// Netease playlist detail with owner-only edit/public/delete operations.
#[component]
pub fn NeteasePlaylistDetailPage(id: String) -> Element {
    let state = app_state();
    let session = use_memo(move || {
        let auth = state.read().auth.clone();
        (
            auth.is_logged_in,
            auth.cookie.clone().unwrap_or_default(),
            auth.user_data.as_ref().map(|user| user.user_id),
        )
    });
    let navigator = use_navigator();
    let mut confirm_delete = use_signal(|| false);
    let playlist_id = id.parse::<i64>().unwrap_or_default();
    let mut route_playlist_id = use_signal(|| playlist_id);
    if route_playlist_id() != playlist_id {
        route_playlist_id.set(playlist_id);
    }
    let mut resource = use_resource({
        let route_playlist_id = route_playlist_id;
        move || {
            let (_, cookie, _) = session.read().clone();
            let playlist_id = route_playlist_id();
            async move { load_playlist(cookie, playlist_id).await }
        }
    });
    let (authenticated, cookie, user_id) = session.read().clone();
    let loaded = resource.value().read().clone();
    let mut edit_open = use_signal(|| false);
    let mut edit_name = use_signal(String::new);
    let mut edit_description = use_signal(String::new);
    let busy = use_signal(|| false);
    let mut error = use_signal(|| None::<String>);
    let mut message = use_signal(|| None::<String>);
    let mut edit_playlist_id = use_signal(|| None::<i64>);
    let selecting_tracks = use_signal(|| false);
    let mut selected_song_ids = use_signal(Vec::<i64>::new);
    let mut extra_songs = use_signal(Vec::<Song>::new);
    let mut extra_has_more = use_signal(|| None::<bool>);
    let mut extra_playlist_id = use_signal(|| None::<i64>);
    if !authenticated {
        return rsx! {
            PageFrame { title: "网易云歌单".to_owned(), subtitle: "登录后查看歌单内容。".to_owned(), NeteaseLoginPrompt {} }
        };
    }
    if playlist_id <= 0 {
        return rsx! {
            PageFrame { title: "网易云歌单".to_owned(), subtitle: "歌单 ID 无效。".to_owned(),
                a { class: "button button-secondary", href: "/netease-home", "返回网易云首页" }
            }
        };
    }
    let Some(data) = loaded
        .as_ref()
        .and_then(|result| result.as_ref().ok())
        .filter(|data| data.id == playlist_id)
        .cloned()
    else {
        let loading = resource.pending()
            || loaded
                .as_ref()
                .and_then(|result| result.as_ref().ok())
                .is_some_and(|data| data.id != playlist_id);
        let load_error = loaded
            .as_ref()
            .and_then(|result| result.as_ref().err())
            .cloned();
        return rsx! {
            PageFrame { title: "网易云歌单".to_owned(), subtitle: "加载网易云歌单详情。".to_owned(),
                style { {include_str!("../../components/netease/styles.css")} }
                if loading { p { class: "state-loading", role: "status", "正在加载歌单…" } }
                if let Some(error) = load_error { p { class: "netease-form-error", role: "alert", "{error}" } }
                if !loading { button { class: "button button-secondary", onclick: move |_| resource.restart(), "重试" } }
            }
        };
    };
    if *extra_playlist_id.read() != Some(playlist_id) {
        extra_playlist_id.set(Some(playlist_id));
        extra_songs.set(Vec::new());
        extra_has_more.set(None);
        selected_song_ids.set(Vec::new());
    }
    let mut songs = data.songs.clone();
    songs.extend(extra_songs.read().iter().cloned());
    let has_more = extra_has_more.read().unwrap_or(data.has_more);
    if *edit_playlist_id.read() != Some(playlist_id) {
        edit_playlist_id.set(Some(playlist_id));
        edit_name.set(data.info.name.clone());
        edit_description.set(data.info.description.clone());
    }
    let is_owner = data
        .info
        .creator_user_id
        .zip(user_id)
        .is_some_and(|(owner, user)| owner == user);
    let page_busy = use_signal(|| false);
    let mut page_error = use_signal(|| None::<String>);
    let songs_for_load = songs.clone();
    let load_more = {
        let cookie = cookie.clone();
        let mut page_busy = page_busy;
        let mut page_error = page_error;
        let extra_songs = extra_songs;
        let extra_has_more = extra_has_more;
        move |_| {
            if !has_more || page_busy() {
                return;
            }
            page_busy.set(true);
            page_error.set(None);
            let offset = songs_for_load.len() as u32;
            let cookie = cookie.clone();
            let mut page_busy = page_busy;
            let mut page_error = page_error;
            let mut extra_songs = extra_songs;
            let mut extra_has_more = extra_has_more;
            #[cfg(not(target_arch = "wasm32"))]
            spawn(async move {
                match NeteaseDomain::with_cookie(cookie)
                    .playlist_detail_page(playlist_id, 500, offset)
                    .await
                {
                    Ok(page) => {
                        let empty_page = page.songs.is_empty();
                        let mut accumulated = extra_songs.read().clone();
                        accumulated.extend(page.songs);
                        extra_songs.set(accumulated);
                        extra_has_more.set(Some(page.has_more && !empty_page));
                    }
                    Err(value) => page_error.set(Some(error_text(value))),
                }
                page_busy.set(false);
            });
            #[cfg(target_arch = "wasm32")]
            {
                page_error.set(Some(WEB_AUTH_BLOCKER.to_owned()));
                page_busy.set(false);
            }
        }
    };
    let refresh = move |_| {
        error.set(None);
        message.set(None);
        extra_songs.set(Vec::new());
        extra_has_more.set(None);
        page_error.set(None);
        resource.restart();
    };
    let submit_edit = {
        let cookie = cookie.clone();
        let mut busy = busy;
        let edit_open = edit_open;
        let edit_name = edit_name;
        let edit_description = edit_description;
        let mut error = error;
        let mut message = message;
        move |_| {
            busy.set(true);
            error.set(None);
            message.set(None);
            let name = edit_name.read().trim().to_owned();
            let description = edit_description.read().clone();
            let cookie = cookie.clone();
            let mut busy = busy;
            let mut edit_open = edit_open;
            let mut error = error;
            let mut message = message;
            let mut resource = resource;
            #[cfg(not(target_arch = "wasm32"))]
            spawn(async move {
                let request = NeteasePlaylistEditRequest::new(
                    playlist_id,
                    name.clone(),
                    Some(description.clone()),
                    None,
                );
                match NeteaseDomain::with_cookie(cookie)
                    .edit_playlist(&request)
                    .await
                {
                    Ok(()) => {
                        message.set(Some("歌单信息已更新".to_owned()));
                        error.set(None);
                        edit_open.set(false);
                        resource.restart();
                    }
                    Err(value) => error.set(Some(error_text(value))),
                }
                busy.set(false);
            });
            #[cfg(target_arch = "wasm32")]
            {
                error.set(Some(WEB_AUTH_BLOCKER.to_owned()));
                busy.set(false);
            }
        }
    };
    let delete = {
        let cookie = cookie.clone();
        let mut busy = busy;
        let mut error = error;
        move |_| {
            busy.set(true);
            error.set(None);
            let cookie = cookie.clone();
            let mut state = state;
            let mut busy = busy;
            let mut error = error;
            #[cfg(not(target_arch = "wasm32"))]
            spawn(async move {
                match NeteaseDomain::with_cookie(cookie)
                    .delete_playlist(playlist_id)
                    .await
                {
                    Ok(()) => {
                        state.write().set_notice("歌单已删除");
                        navigator.replace("/netease-home");
                    }
                    Err(value) => error.set(Some(error_text(value))),
                }
                busy.set(false);
            });
            #[cfg(target_arch = "wasm32")]
            {
                error.set(Some(WEB_AUTH_BLOCKER.to_owned()));
                busy.set(false);
            }
        }
    };
    let make_public = {
        let cookie = cookie.clone();
        let mut busy = busy;
        let mut error = error;
        let mut message = message;
        move |_| {
            busy.set(true);
            error.set(None);
            message.set(None);
            let cookie = cookie.clone();
            let mut busy = busy;
            let mut error = error;
            let mut message = message;
            #[cfg(not(target_arch = "wasm32"))]
            spawn(async move {
                match NeteaseDomain::with_cookie(cookie)
                    .make_playlist_public(playlist_id)
                    .await
                {
                    Ok(()) => {
                        message.set(Some("歌单已设为公开".to_owned()));
                        error.set(None);
                    }
                    Err(value) => error.set(Some(error_text(value))),
                }
                busy.set(false);
            });
            #[cfg(target_arch = "wasm32")]
            {
                error.set(Some(WEB_AUTH_BLOCKER.to_owned()));
                busy.set(false);
            }
        }
    };
    let remove_selected_tracks = {
        let cookie = cookie.clone();
        let mut busy = busy;
        let mut error = error;
        let message = message;
        let selected_song_ids = selected_song_ids;
        let extra_songs = extra_songs;
        let extra_has_more = extra_has_more;
        move |_| {
            let selected = selected_song_ids.read().clone();
            if selected.is_empty() {
                return;
            }
            busy.set(true);
            error.set(None);
            let cookie = cookie.clone();
            let mut busy = busy;
            let mut error = error;
            let mut message = message;
            let mut selecting_tracks = selecting_tracks;
            let mut selected_song_ids = selected_song_ids;
            let mut extra_songs = extra_songs;
            let mut extra_has_more = extra_has_more;
            let mut resource = resource;
            #[cfg(not(target_arch = "wasm32"))]
            spawn(async move {
                let request = NeteasePlaylistTrackEditRequest::new(
                    playlist_id,
                    selected.clone(),
                    NeteasePlaylistTrackOperation::Delete,
                );
                match NeteaseDomain::with_cookie(cookie)
                    .edit_playlist_tracks(&request)
                    .await
                {
                    Ok(()) => {
                        message.set(Some(format!("已从歌单移除 {} 首歌曲", selected.len())));
                        selected_song_ids.set(Vec::new());
                        extra_songs.set(Vec::new());
                        extra_has_more.set(None);
                        selecting_tracks.set(false);
                        resource.restart();
                    }
                    Err(value) => error.set(Some(error_text(value))),
                }
                busy.set(false);
            });
            #[cfg(target_arch = "wasm32")]
            {
                error.set(Some(WEB_AUTH_BLOCKER.to_owned()));
                busy.set(false);
            }
        }
    };
    let toggle_select_tracks = {
        let mut selecting_tracks = selecting_tracks;
        let mut selected_song_ids = selected_song_ids;
        move |_| {
            let selecting = !selecting_tracks();
            selecting_tracks.set(selecting);
            if !selecting {
                selected_song_ids.set(Vec::new());
            }
        }
    };
    let edit = {
        let mut edit_open = edit_open;
        move |_| edit_open.set(true)
    };
    let ask_delete = {
        let mut confirm_delete = confirm_delete;
        move |_| confirm_delete.set(true)
    };
    let confirm_delete_action = {
        let mut confirm_delete = confirm_delete;
        let delete = Callback::new(delete);
        move |_| {
            confirm_delete.set(false);
            delete.call(());
        }
    };
    rsx! {
        PageFrame { title: data.info.name.clone(), subtitle: "网易云歌单详情与编辑。".to_owned(),
            style { {include_str!("../../components/netease/styles.css")} }
            div { class: "detail-context",
                if !data.info.description.is_empty() { p { "{data.info.description}" } }
                p { "{data.info.track_count} 首歌曲" }
            }
            PlaylistEditor { is_owner, busy: busy(), on_edit: edit, on_delete: ask_delete, on_public: make_public }
            if is_owner {
                div { class: "netease-playlist-actions", role: "toolbar", aria_label: "歌单歌曲操作",
                    button {
                        class: "button button-secondary",
                        disabled: busy(),
                        onclick: toggle_select_tracks,
                        if selecting_tracks() { "取消选择" } else { "移除歌曲" }
                    }
                    if selecting_tracks() {
                        button {
                            class: "button button-quiet danger",
                            disabled: busy() || selected_song_ids.read().is_empty(),
                            onclick: remove_selected_tracks,
                            "从歌单移除 ({selected_song_ids.read().len()})"
                        }
                    }
                }
            }
            if confirm_delete() {
                div { class: "netease-modal-backdrop", role: "presentation",
                    div { class: "netease-modal", role: "alertdialog", aria_modal: "true", aria_label: "删除歌单",
                        h2 { "删除歌单？" }
                        p { "删除后无法恢复。" }
                        div { class: "netease-modal-actions",
                            button { class: "button button-quiet", disabled: busy(), onclick: move |_| confirm_delete.set(false), "取消" }
                            button { class: "button button-quiet danger", disabled: busy(), onclick: confirm_delete_action, "删除歌单" }
                        }
                    }
                }
            }
            div { class: "page-toolbar",
                button {
                    class: "button button-primary",
                    disabled: true,
                    if has_more { "播放已加载歌曲" } else { "播放全部" }
                }
                button { class: "button button-secondary", onclick: refresh, "刷新歌曲" }
            }
            p { class: "netease-playback-unavailable", role: "status", "在线歌曲暂时无法播放：播放器服务尚未接入。" }
            if songs.is_empty() {
                StateNotice { status: crate::ui::components::shared::PageStatus::Empty, action_href: "/netease-home".to_owned(), action_label: "返回网易云首页".to_owned() }
            } else {
                ol { class: "song-list-items",
                    for (index, song) in songs.iter().enumerate() {
                        li { key: "{song.id}-{index}",
                            if selecting_tracks() {
                                if let Ok(song_id) = song.id.parse::<i64>() {
                                    {
                                        let mut selected_song_ids = selected_song_ids;
                                        let selected = selected_song_ids.read().contains(&song_id);
                                        rsx! {
                                            input {
                                                r#type: "checkbox",
                                                disabled: busy(),
                                                checked: selected,
                                                aria_label: "选择 {song.name}",
                                                onchange: move |_| {
                                                    let mut ids = selected_song_ids.read().clone();
                                                    if selected {
                                                        ids.retain(|id| *id != song_id);
                                                    } else {
                                                        ids.push(song_id);
                                                    }
                                                    selected_song_ids.set(ids);
                                                },
                                            }
                                        }
                                    }
                                }
                            }
                            SongRow {
                                song: song.clone(),
                                index: Some(index),
                                show_cover: true,
                                show_album: true,
                                show_platform: false,
                                compact: false,
                                is_playing: false,
                            }
                        }
                    }
                }
            }
            if has_more {
                button {
                    class: "button button-secondary",
                    disabled: page_busy(),
                    onclick: load_more,
                    if page_busy() { "正在加载…" } else { "加载更多" }
                }
            }
            if let Some(value) = page_error.read().as_deref() {
                p { class: "netease-form-error", role: "alert", "{value}" }
            }
            if let Some(value) = error.read().as_deref() { p { class: "netease-form-error", role: "alert", "{value}" } }
            if let Some(value) = message.read().as_deref() { p { class: "netease-login-status", role: "status", "{value}" } }
            PlaylistEditForm {
                open: edit_open(),
                name: edit_name(),
                description: edit_description(),
                busy: busy(),
                on_name: move |value| edit_name.set(value),
                on_description: move |value| edit_description.set(value),
                on_submit: submit_edit,
                on_cancel: move |_| edit_open.set(false),
            }
        }
    }
}

/// Daily personalised recommendations.
#[component]
pub fn DailyRecommendPage() -> Element {
    let state = app_state();
    let session = use_memo(move || {
        let auth = state.read().auth.clone();
        (auth.is_logged_in, auth.cookie.clone().unwrap_or_default())
    });
    let mut resource = use_resource({
        move || {
            let (_, cookie) = session.read().clone();
            async move { load_daily(cookie).await }
        }
    });
    let loaded = resource.value().read().clone();
    let (authenticated, _) = session.read().clone();
    let songs = loaded
        .as_ref()
        .and_then(|result| result.as_ref().ok())
        .cloned()
        .unwrap_or_default();
    if !authenticated {
        return rsx! { PageFrame { title: "每日推荐".to_owned(), subtitle: "登录后查看每日推荐。".to_owned(), NeteaseLoginPrompt {} } };
    }
    let loading = resource.pending();
    rsx! {
        PageFrame { title: "每日推荐".to_owned(), subtitle: "根据你的音乐口味每日更新。".to_owned(),
            style { {include_str!("../../components/netease/styles.css")} }
            div { class: "page-toolbar",
                button { class: "button button-primary", disabled: true, "播放全部" }
                button { class: "button button-secondary", onclick: move |_| resource.restart(), "刷新" }
            }
            p { class: "netease-playback-unavailable", role: "status", "在线歌曲暂时无法播放：播放器服务尚未接入。" }
            if loading { p { class: "state-loading", role: "status", "正在加载每日推荐…" } }
            if let Some(error) = loaded
                .as_ref()
                .and_then(|result| result.as_ref().err())
            {
                p { class: "netease-form-error", role: "alert", "{error}" }
            }
            if songs.is_empty() && !loading && loaded.as_ref().is_some_and(Result::is_ok) {
                StateNotice { status: crate::ui::components::shared::PageStatus::Empty, action_href: "/netease-home".to_owned(), action_label: "返回网易云首页".to_owned() }
            }
            if !songs.is_empty() {
                ol { class: "song-list-items",
                    for (index, song) in songs.iter().enumerate() {
                        li { key: "{song.id}-{index}",
                            SongRow {
                                song: song.clone(),
                                index: Some(index),
                                show_cover: true,
                                show_album: true,
                                show_platform: false,
                                compact: false,
                                is_playing: false,
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Personal FM with cloud-like and trash operations.
#[component]
pub fn PersonalFmPage() -> Element {
    let state = app_state();
    let session = use_memo(move || {
        let auth = state.read().auth.clone();
        (auth.is_logged_in, auth.cookie.clone().unwrap_or_default())
    });
    let liked_ids = use_memo(move || state.read().auth.like_song_ids.clone());
    let mut resource = use_resource({
        move || {
            let (_, cookie) = session.read().clone();
            async move { load_fm(cookie).await }
        }
    });
    let loaded = resource.value().read().clone();
    let songs = loaded
        .as_ref()
        .and_then(|result| result.as_ref().ok())
        .cloned()
        .unwrap_or_default();
    let current = (!resource.pending())
        .then(|| songs.first().cloned())
        .flatten();
    let busy = use_signal(|| false);
    let action_error = use_signal(|| None::<String>);
    let action_notice = use_signal(|| None::<String>);
    let (authenticated, cookie) = session.read().clone();
    if !authenticated {
        return rsx! { PageFrame { title: "私人 FM".to_owned(), subtitle: "登录后开始私人 FM。".to_owned(), NeteaseLoginPrompt {} } };
    }
    let song_id = current
        .as_ref()
        .and_then(|song| song.id.parse::<i64>().ok());
    let liked = song_id.is_some_and(|id| liked_ids.read().contains(&id));
    let on_like = {
        let cookie = cookie.clone();
        let mut busy = busy;
        let mut action_error = action_error;
        let mut action_notice = action_notice;
        move |_| {
            let Some(id) = song_id else {
                return;
            };
            busy.set(true);
            action_error.set(None);
            action_notice.set(None);
            let target = !liked;
            let cookie = cookie.clone();
            let mut state = state;
            let mut busy = busy;
            let mut action_error = action_error;
            let mut action_notice = action_notice;
            #[cfg(not(target_arch = "wasm32"))]
            spawn(async move {
                match NeteaseDomain::with_cookie(cookie)
                    .like_song(NeteaseLikeRequest::new(id, target))
                    .await
                {
                    Ok(()) => {
                        let mut guard = state.write();
                        let mut ids = guard.auth.like_song_ids.clone();
                        if target {
                            ids.push(id);
                        } else {
                            ids.retain(|item| *item != id);
                        }
                        guard.auth.set_like_song_ids(ids);
                        action_notice.set(Some(if target {
                            "已添加到网易云喜欢".to_owned()
                        } else {
                            "已取消网易云喜欢".to_owned()
                        }));
                    }
                    Err(error) => action_error.set(Some(error_text(error))),
                }
                busy.set(false);
            });
            #[cfg(target_arch = "wasm32")]
            {
                action_error.set(Some(WEB_AUTH_BLOCKER.to_owned()));
                busy.set(false);
            }
        }
    };
    let on_trash = {
        let cookie = cookie.clone();
        let mut busy = busy;
        let mut action_error = action_error;
        let mut action_notice = action_notice;
        move |_| {
            let Some(id) = song_id else {
                return;
            };
            busy.set(true);
            action_error.set(None);
            action_notice.set(None);
            let cookie = cookie.clone();
            let mut busy = busy;
            let mut resource = resource;
            let mut action_error = action_error;
            let mut action_notice = action_notice;
            #[cfg(not(target_arch = "wasm32"))]
            spawn(async move {
                match NeteaseDomain::with_cookie(cookie).fm_trash(id).await {
                    Ok(()) => {
                        action_notice.set(Some("已移至垃圾桶，将减少类似推荐".to_owned()));
                        resource.restart();
                    }
                    Err(error) => action_error.set(Some(error_text(error))),
                }
                busy.set(false);
            });
            #[cfg(target_arch = "wasm32")]
            {
                action_error.set(Some(WEB_AUTH_BLOCKER.to_owned()));
                busy.set(false);
            }
        }
    };
    rsx! {
        PageFrame { title: "私人 FM".to_owned(), subtitle: "喜欢与不喜欢会影响网易云的后续推荐。".to_owned(),
            style { {include_str!("../../components/netease/styles.css")} }
            if let Some(song) = current {
                section { class: "netease-fm-card",
                    CoverImage { src: song.cover.clone(), alt: song.name.clone() }
                    h2 { "{song.name}" }
                    p { "{song.artist} · {song.album}" }
                    div { class: "page-toolbar",
                        button { class: "button button-primary", disabled: true, "播放当前" }
                        FmControls {
                            liked,
                            busy: busy() || resource.pending(),
                            on_like,
                            on_trash,
                            on_next: move |_| resource.restart(),
                        }
                    }
                    p { class: "netease-playback-unavailable", role: "status", "在线歌曲暂时无法播放：播放器服务尚未接入。" }
                }
            } else if resource.pending() {
                p { class: "state-loading", role: "status", "正在加载私人 FM…" }
            } else if loaded.as_ref().is_some_and(Result::is_ok) {
                StateNotice { status: crate::ui::components::shared::PageStatus::Empty, action_href: "/netease-home".to_owned(), action_label: "返回网易云首页".to_owned() }
            }
            if let Some(load_error) = loaded
                .as_ref()
                .and_then(|result| result.as_ref().err())
            {
                p { class: "netease-form-error", role: "alert", "{load_error}" }
                button { class: "button button-secondary", onclick: move |_| resource.restart(), "重试" }
            }
            if let Some(error) = action_error.read().as_deref() {
                p { class: "netease-form-error", role: "alert", "{error}" }
            }
            if let Some(message) = action_notice.read().as_deref() {
                p { class: "netease-login-status", role: "status", "{message}" }
            }
        }
    }
}

// Route-facing aliases used by the app integrator.
pub use DailyRecommendPage as DailyRecommend;
pub use NeteaseHomePage as NeteaseHome;
pub use NeteasePlaylistDetailPage as NeteasePlaylistDetail;
pub use PersonalFmPage as PersonalFm;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::components::netease::{QrLoginPhase, QrLoginState};

    #[test]
    fn login_gate_uses_persisted_auth_only() {
        let state = crate::model::netease_auth::NeteaseAuthDocumentState::default();
        assert!(!state.is_logged_in);
        assert!(state.cookie.is_none());
        assert_eq!(QrLoginState::default().phase, QrLoginPhase::Idle);
    }

    #[test]
    fn persisted_daily_recommend_values_decode_to_typed_songs() {
        let value = serde_json::json!({
            "id": "1", "name": "Track", "artist": "Artist", "album": "Album",
            "duration": 3.0, "platform": "netease"
        });
        let song = serde_json::from_value::<Song>(value).unwrap();
        assert_eq!(song.id, "1");
        assert_eq!(song.artist, "Artist");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn mv_resource_results_keep_loading_empty_and_error_states_distinct() {
        assert_eq!(mv_playback_state(true, None), MvPlaybackState::Loading);
        assert_eq!(mv_playback_state(false, None), MvPlaybackState::Loading);
        assert_eq!(
            mv_playback_state(false, Some(&Ok(None))),
            MvPlaybackState::Empty
        );
        assert_eq!(
            mv_playback_state(false, Some(&Ok(Some(String::new())))),
            MvPlaybackState::Empty
        );
        assert_eq!(
            mv_playback_state(
                false,
                Some(&Ok(Some("https://video.test/mv.mp4".to_owned())))
            ),
            MvPlaybackState::Ready {
                url: "https://video.test/mv.mp4".to_owned()
            }
        );
        assert_eq!(
            mv_playback_state(false, Some(&Err("network failed".to_owned()))),
            MvPlaybackState::Error("network failed".to_owned())
        );
    }

    #[cfg(target_arch = "wasm32")]
    #[test]
    fn web_auth_error_names_the_missing_proxy_contract() {
        assert!(WEB_AUTH_BLOCKER.contains("同源"));
        assert!(WEB_AUTH_BLOCKER.contains("CORS"));
    }
}
