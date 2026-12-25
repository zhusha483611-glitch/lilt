//! Small, data-oriented UI building blocks shared by the route pages.
//!
//! Pages accept typed [`Song`] values from the library/services and render an
//! explicit state when no value has been supplied yet. Playback actions only
//! travel through a real handler supplied by a route or an individual caller.

use dioxus::prelude::*;

use crate::model::song::Song;

use super::player;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PageStatus {
    Unavailable,
    Empty,
    Ready,
    Loading,
    Error,
}

impl PageStatus {
    fn label(self) -> &'static str {
        match self {
            Self::Unavailable => "服务尚未连接",
            Self::Empty => "暂无内容",
            Self::Ready => "内容已加载",
            Self::Loading => "正在加载",
            Self::Error => "加载失败",
        }
    }

    fn message(self) -> &'static str {
        match self {
            Self::Unavailable => "此页面尚未接入对应的数据服务，因此暂时无法载入内容。",
            Self::Empty => "这里还没有可以展示的内容。",
            Self::Ready => "内容已准备好。",
            Self::Loading => "正在读取本地数据或在线服务。",
            Self::Error => "暂时无法读取数据，请稍后重试。",
        }
    }

    fn tone(self) -> &'static str {
        match self {
            Self::Unavailable => "state-unavailable",
            Self::Empty => "state-empty",
            Self::Ready => "state-ready",
            Self::Loading => "state-loading",
            Self::Error => "state-error",
        }
    }
}

impl PageStatus {
    /// Derive a collection status from request state and the returned data.
    /// `source_available` distinguishes an empty response from an unavailable
    /// source; `has_content` distinguishes an empty response from loaded data.
    pub fn from_state(
        loading: bool,
        has_error: bool,
        source_available: bool,
        has_content: bool,
    ) -> Self {
        if loading {
            Self::Loading
        } else if has_error {
            Self::Error
        } else if !source_available {
            Self::Unavailable
        } else if has_content {
            Self::Ready
        } else {
            Self::Empty
        }
    }
}

/// Build a [`PageStatus`] from async request and data-source state.
pub fn page_status(
    loading: bool,
    has_error: bool,
    source_available: bool,
    has_content: bool,
) -> PageStatus {
    PageStatus::from_state(loading, has_error, source_available, has_content)
}

#[cfg(test)]
mod tests {
    use super::PageStatus;

    #[test]
    fn page_status_separates_unavailable_empty_and_ready() {
        let cases = [
            (true, true, false, false, PageStatus::Loading),
            (false, true, true, true, PageStatus::Error),
            (false, false, false, false, PageStatus::Unavailable),
            (false, false, false, true, PageStatus::Unavailable),
            (false, false, true, false, PageStatus::Empty),
            (false, false, true, true, PageStatus::Ready),
        ];

        for (loading, has_error, source_available, has_content, expected) in cases {
            assert_eq!(
                PageStatus::from_state(loading, has_error, source_available, has_content),
                expected
            );
        }
    }
}

#[component]
pub fn PageFrame(
    title: String,
    subtitle: String,
    #[props(default)] on_action: Option<EventHandler<player::PlayerAction>>,
    children: Element,
) -> Element {
    let inherited_action =
        try_use_context::<Option<EventHandler<player::PlayerAction>>>().flatten();
    use_context_provider(|| on_action.or(inherited_action));

    rsx! {
        style { {include_str!("shared/styles.css")} }
        style { {include_str!("player/styles.css")} }
        section {
            class: "sollin-page",
            "aria-labelledby": "page-title",
            header {
                class: "page-header",
                div {
                    h1 { id: "page-title", "{title}" }
                    p { class: "page-subtitle", "{subtitle}" }
                }
                nav {
                    class: "page-nav",
                    aria_label: "主要导航",
                    a { href: "/", "首页" }
                    a { href: "/search", "搜索" }
                    a { href: "/local", "本地音乐" }
                    a { href: "/favorites", "收藏" }
                    a { href: "/recent", "最近播放" }
                }
            }
            div { class: "page-content", {children} }
        }
    }
}

/// Provide the real playback-action handler to every route below this scope.
/// Without a handler, song rows remain readable but playback controls are disabled.
#[component]
pub fn PlayerActionScope(
    #[props(default)] on_action: Option<EventHandler<player::PlayerAction>>,
    children: Element,
) -> Element {
    use_context_provider(|| on_action);
    rsx! { {children} }
}

#[component]
pub fn StateNotice(status: PageStatus, action_href: String, action_label: String) -> Element {
    rsx! {
        div {
            class: "state-notice {status.tone()}",
            role: "status",
            h2 { "{status.label()}" }
            p { "{status.message()}" }
            div {
                class: "state-actions",
                a { class: "button button-secondary", href: "{action_href}", "{action_label}" }
            }
        }
    }
}

#[component]
pub fn SongList(songs: Vec<Song>, heading: String) -> Element {
    rsx! {
        section {
            class: "song-list",
            h2 { "{heading}" }
            if songs.is_empty() {
                StateNotice {
                    status: PageStatus::Empty,
                    action_href: "/search".to_owned(),
                    action_label: "去搜索歌曲".to_owned(),
                }
            } else {
                ol {
                    class: "song-list-items",
                    for (index, song) in songs.iter().enumerate() {
                        li {
                            key: "{song.id}-{index}",
                            SongRow {
                                song: song.clone(),
                                index: Some(index),
                                show_cover: true,
                                show_album: true,
                                show_platform: true,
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

/// A reusable song row. A page callback takes precedence over the route-level
/// player action context; without either handler the row stays visible but is
/// disabled rather than claiming playback started.
#[component]
pub fn SongRow(
    song: Song,
    #[props(default)] index: Option<usize>,
    #[props(default = true)] show_cover: bool,
    #[props(default = true)] show_album: bool,
    #[props(default = true)] show_platform: bool,
    #[props(default)] compact: bool,
    #[props(default)] is_playing: bool,
    #[props(default)] on_play: Option<EventHandler<Song>>,
) -> Element {
    let state = crate::ui::state::app_state();
    let song_for_click = song.clone();
    let title = song.name.clone();
    let artist = song.artist.clone();
    let album = song.album.clone();
    let platform = format!("{:?}", song.platform);
    let snapshot = state.read().player_state.clone();
    let is_current = snapshot
        .current_song
        .as_ref()
        .is_some_and(|current| current.id == song.id && current.platform == song.platform);
    let is_playing = is_playing || (is_current && snapshot.is_playing);
    let route_action = try_use_context::<Option<EventHandler<player::PlayerAction>>>().flatten();
    let can_play = on_play.is_some() || route_action.is_some();
    let row_class = match (is_current, can_play) {
        (true, true) => "song-row selected",
        (true, false) => "song-row selected song-row-unavailable",
        (false, true) => "song-row",
        (false, false) => "song-row song-row-unavailable",
    };
    let label = if is_playing { "暂停" } else { "播放" };
    let on_click = move |_| {
        if let Some(on_play) = on_play {
            on_play.call(song_for_click.clone());
            return;
        }
        if let Some(on_action) = route_action {
            on_action.call(player::PlayerAction::PlaySong(song_for_click.clone()));
        }
    };

    if compact {
        return rsx! {
            button {
                class: match can_play {
                    true => "song-row song-row-compact",
                    false => "song-row song-row-compact song-row-unavailable",
                },
                disabled: !can_play,
                aria_label: if can_play { "{label} {title}" } else { "播放不可用：{title}" },
                title: if can_play { "{label} {title}" } else { "播放服务尚未连接" },
                onclick: on_click,
                CoverImage { src: song.cover.clone(), alt: title.clone(), size: "small".to_owned() }
                div { class: "song-main",
                    strong { "{title}" }
                    span { "{artist}" }
                    if !can_play { span { class: "song-row-action-unavailable", "播放不可用" } }
                }
            }
        };
    }

    rsx! {
        button {
            class: row_class,
            disabled: !can_play,
            aria_label: if can_play { "{label} {title}" } else { "播放不可用：{title}" },
            title: if can_play { "{label} {title}" } else { "播放服务尚未连接" },
            onclick: on_click,
            span { class: "song-play-button", aria_hidden: "true", if !can_play { "不可用" } else if is_playing { "Ⅱ" } else { "▶" } }
            if let Some(index) = index { span { class: "song-index", "{index + 1}" } }
            if show_cover { CoverImage { src: song.cover.clone(), alt: title.clone(), size: "small".to_owned() } }
            div { class: "song-main",
                strong { "{title}" }
                span { "{artist}" }
            }
            if show_album { span { class: "song-album", "{album}" } }
            if show_platform { span { class: "song-platform", "{platform}" } }
        }
    }
}

/// Cover art with an explicit empty state.  URL resolution belongs to the
/// provider boundary; this component only renders the URL it receives.
#[component]
pub fn CoverImage(src: Option<String>, alt: String, #[props(default)] size: String) -> Element {
    let mut failed = use_signal(|| false);
    let class = if size == "small" {
        "cover-image cover-image-small"
    } else {
        "cover-image"
    };
    match src.filter(|value| !value.trim().is_empty()) {
        Some(src) if !failed() => rsx! { img {
            class: "{class}",
            src: "{src}",
            alt: "{alt}",
            loading: "lazy",
            onerror: move |_| failed.set(true),
        } },
        Some(_) | None => {
            rsx! { div { class: "{class} cover-image-empty", role: "img", aria_label: "{alt}", "♪" } }
        }
    }
}

/// Compact search input used by pages that own the query state.
#[component]
pub fn SearchControl(
    value: String,
    on_change: EventHandler<String>,
    #[props(default = "搜索…".to_owned())] placeholder: String,
) -> Element {
    let mut expanded = use_signal(|| !value.is_empty());
    let input_value = value.clone();
    let on_input = move |event: FormEvent| {
        expanded.set(true);
        on_change.call(event.value());
    };
    let clear = move |_| on_change.call(String::new());
    rsx! {
        div { class: if expanded() { "search-control expanded" } else { "search-control" },
            input {
                value: "{input_value}",
                placeholder: "{placeholder}",
                aria_label: "搜索",
                oninput: on_input,
                onfocus: move |_| expanded.set(true),
            }
            if !value.is_empty() {
                button { class: "button button-quiet", aria_label: "清除搜索", onclick: clear, "清除" }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ToastKind {
    Success,
    Error,
    Info,
    Warning,
}

impl ToastKind {
    fn class(self) -> &'static str {
        match self {
            Self::Success => "toast-success",
            Self::Error => "toast-error",
            Self::Info => "toast-info",
            Self::Warning => "toast-warning",
        }
    }
}

/// An accessible, dismissible notice.  Lifetime and persistence are owned by
/// the caller; this component does not hide messages on a timer.
#[component]
pub fn Toast(
    message: String,
    #[props(default = ToastKind::Info)] kind: ToastKind,
    #[props(default)] on_dismiss: EventHandler<()>,
) -> Element {
    rsx! {
        div { class: "toast {kind.class()}", role: "status", aria_live: "polite",
            span { "{message}" }
            button { class: "toast-dismiss", aria_label: "关闭提示", onclick: move |_| on_dismiss.call(()), "×" }
        }
    }
}

/// Native tooltip fallback that works on desktop and web without a provider.
#[component]
pub fn Tooltip(label: String, children: Element) -> Element {
    rsx! {
        span { class: "tooltip-wrapper", title: "{label}", {children} }
    }
}

/// Render the request state or, when data is ready, the typed song list.
#[component]
pub fn CollectionBody(
    status: PageStatus,
    songs: Vec<Song>,
    heading: String,
    action_href: String,
    action_label: String,
) -> Element {
    match status {
        PageStatus::Unavailable | PageStatus::Loading | PageStatus::Error => rsx! {
            StateNotice {
                status,
                action_href,
                action_label,
            }
        },
        PageStatus::Empty => rsx! {
            StateNotice {
                status,
                action_href,
                action_label,
            }
        },
        PageStatus::Ready => rsx! {
            SongList { songs, heading }
        },
    }
}

/// Bottom player controls bound to the shared [`crate::ui::state::AppState`].
#[component]
pub fn PlayerBar(
    #[props(default)] on_action: Option<EventHandler<player::PlayerAction>>,
) -> Element {
    rsx! { player::PlayerBar { on_action } }
}

/// Settings summary card rendered from the shared UI and feature state.
#[component]
pub fn SettingsSummary() -> Element {
    let state = crate::ui::state::app_state();
    let ui = state.read().ui.clone();
    let feature = state.read().feature.clone();
    rsx! {
        section { class: "settings-summary",
            h2 { "设置" }
            dl {
                dt { "主题" }
                dd { "{ui.theme}" }
                dt { "歌词模式" }
                dd { "{ui.lyrics_player_mode}" }
                dt { "屏蔽规则" }
                dd { "{feature.dislike_rules}" }
                dt { "搜索历史" }
                dd { "{feature.search_history.len()} 条" }
            }
        }
    }
}

/// Navigation sidebar reflecting the migrated sidebar links.
#[component]
pub fn Sidebar() -> Element {
    rsx! {
        aside { class: "sidebar", aria_label: "主导航",
            nav {
                a { href: "/", "首页" }
                a { href: "/search", "搜索" }
                a { href: "/local", "本地音乐" }
                a { href: "/library", "音乐库" }
                a { href: "/favorites", "收藏" }
                a { href: "/local-favorites", "本地收藏" }
                a { href: "/recent", "最近播放" }
                a { href: "/downloads", "下载" }
                a { href: "/playlist-explore", "歌单探索" }
                a { href: "/toplist", "排行榜" }
                a { href: "/netease-home", "网易云音乐" }
                a { href: "/personal-fm", "私人 FM" }
                a { href: "/daily-recommend", "每日推荐" }
                a { href: "/settings", "设置" }
            }
        }
    }
}
