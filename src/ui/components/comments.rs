//! Shared song-comment panel and service handoff.
//!
//! The UI consumes normalized pages from the platform provider facade, keeping
//! provider pagination and response mapping outside the component.

use dioxus::prelude::*;

use crate::error::AppResult;
use crate::model::lyrics_comments::{SongComment, SongCommentPage};
use crate::model::song::{LxSourcePlatform, Song, SongPlatform};

pub const DEFAULT_COMMENT_LIMIT: u64 = 20;
pub const HOT_COMMENT_LIMIT: u64 = 10;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommentSort {
    Latest,
    Hottest,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommentPageRequest {
    pub page: u64,
    pub limit: u64,
    pub hot: bool,
    pub cursor: Option<String>,
}

impl CommentPageRequest {
    pub fn new(page: u64, limit: u64, hot: bool) -> Self {
        Self {
            page: page.max(1),
            limit: limit.max(1),
            hot,
            cursor: None,
        }
    }

    fn with_cursor(mut self, cursor: Option<String>) -> Self {
        self.cursor = cursor;
        self
    }
}

/// Producer contract consumed by the panel owner.
pub trait CommentLoader {
    type Error;

    fn load(
        &self,
        song: &Song,
        request: CommentPageRequest,
    ) -> Result<SongCommentPage, Self::Error>;
}

/// Resolve a comment page through the published provider facade, preserving
/// provider errors for the panel's error state instead of converting them to
/// an empty page.
pub async fn resolve_comment_request(
    song: &Song,
    request: CommentPageRequest,
) -> AppResult<SongCommentPage> {
    let provider_request = crate::music_api::providers::ProviderCommentsRequest::new(
        song,
        request.page,
        request.limit,
        request.hot,
        request.cursor.as_deref(),
    )?;
    crate::music_api::providers::PlatformProvider
        .comments(&provider_request)
        .await
}

fn actionable_like_handler(
    liked: Option<bool>,
    on_like: Option<EventHandler<String>>,
) -> Option<(bool, EventHandler<String>)> {
    match (liked, on_like) {
        (Some(liked), Some(on_like)) => Some((liked, on_like)),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CommentCollection {
    pub comments: Vec<SongComment>,
    pub hot_comments: Vec<SongComment>,
    pub total: u64,
    pub page: u64,
    pub limit: u64,
    pub max_page: u64,
    pub sort: CommentSort,
    pub show_hot: bool,
}

impl Default for CommentCollection {
    fn default() -> Self {
        Self {
            comments: Vec::new(),
            hot_comments: Vec::new(),
            total: 0,
            page: 1,
            limit: DEFAULT_COMMENT_LIMIT,
            max_page: 0,
            sort: CommentSort::Latest,
            show_hot: true,
        }
    }
}

impl CommentCollection {
    pub fn from_page(page: SongCommentPage, hot_comments: Vec<SongComment>) -> Self {
        Self {
            comments: page.comments,
            hot_comments,
            total: page.total,
            page: page.page.max(1),
            limit: page.limit.max(1),
            max_page: page.max_page,
            ..Self::default()
        }
    }

    pub fn request(&self, hot: bool) -> CommentPageRequest {
        CommentPageRequest::new(
            if hot {
                1
            } else {
                self.page.saturating_add(1).max(1)
            },
            if hot { HOT_COMMENT_LIMIT } else { self.limit },
            hot,
        )
        .with_cursor(
            (!hot)
                .then(|| self.comments.last().map(|comment| comment.id.clone()))
                .flatten(),
        )
    }

    pub fn has_more(&self) -> bool {
        self.max_page > 0 && self.page < self.max_page
    }

    pub fn replace_page(&mut self, page: SongCommentPage) {
        self.comments = page.comments;
        self.total = page.total;
        self.page = page.page.max(1);
        self.limit = page.limit.max(1);
        self.max_page = page.max_page;
    }

    pub fn append_page(&mut self, page: SongCommentPage) {
        self.comments.extend(page.comments);
        self.total = page.total;
        self.page = page.page.max(1);
        self.limit = page.limit.max(1);
        self.max_page = page.max_page;
    }

    pub fn set_hot_comments(&mut self, page: SongCommentPage) {
        self.hot_comments = page.comments;
    }

    pub fn toggle_hot(&mut self) {
        self.show_hot = !self.show_hot;
    }

    pub fn toggle_like(&mut self, id: &str) -> bool {
        let mut changed = false;
        let mut update = |comment: &mut SongComment| {
            if comment.id != id {
                return;
            }
            let liked = comment.liked.unwrap_or(false);
            comment.liked = Some(!liked);
            let count = comment.liked_count.unwrap_or(0);
            comment.liked_count = Some(if liked {
                count.saturating_sub(1)
            } else {
                count.saturating_add(1)
            });
            changed = true;
        };
        for comment in &mut self.comments {
            update(comment);
        }
        for comment in &mut self.hot_comments {
            update(comment);
        }
        changed
    }

    pub fn visible_comments(&self) -> &[SongComment] {
        if self.show_hot && !self.hot_comments.is_empty() {
            &self.hot_comments
        } else {
            &self.comments
        }
    }

    pub fn source_supports_comments(source: LxSourcePlatform) -> bool {
        matches!(
            source,
            LxSourcePlatform::Wy
                | LxSourcePlatform::Tx
                | LxSourcePlatform::Kw
                | LxSourcePlatform::Kg
                | LxSourcePlatform::Mg
        )
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum CommentPanelState {
    Loading,
    LoadingMore(CommentCollection),
    Ready(CommentCollection),
    #[default]
    NoSong,
    Empty,
    Unavailable,
    Error {
        message: String,
    },
}

impl CommentPanelState {
    pub fn is_empty(&self) -> bool {
        match self {
            Self::NoSong | Self::Empty => true,
            Self::Ready(collection) | Self::LoadingMore(collection) => {
                collection.visible_comments().is_empty()
            }
            Self::Loading | Self::Unavailable | Self::Error { .. } => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CommentPanelModel {
    pub state: CommentPanelState,
    pub song: Option<Song>,
}

impl Default for CommentPanelModel {
    fn default() -> Self {
        Self {
            state: CommentPanelState::NoSong,
            song: None,
        }
    }
}

impl CommentPanelModel {
    pub fn for_song(song: Option<Song>) -> Self {
        let state = if song
            .as_ref()
            .is_some_and(|song| song.platform == SongPlatform::Local)
        {
            CommentPanelState::Unavailable
        } else if song.is_some() {
            CommentPanelState::Loading
        } else {
            CommentPanelState::NoSong
        };
        Self { song, state }
    }

    pub fn begin_loading(&mut self) {
        self.state = CommentPanelState::Loading;
    }

    pub fn set_page(&mut self, page: SongCommentPage, hot_comments: Vec<SongComment>) {
        self.state = if page.comments.is_empty() && hot_comments.is_empty() {
            CommentPanelState::Empty
        } else {
            CommentPanelState::Ready(CommentCollection::from_page(page, hot_comments))
        };
    }

    pub fn begin_loading_more(&mut self) {
        let CommentPanelState::Ready(collection) = &self.state else {
            return;
        };
        if collection.has_more() {
            self.state = CommentPanelState::LoadingMore(collection.clone());
        }
    }

    pub fn set_error(&mut self, message: impl Into<String>) {
        self.state = CommentPanelState::Error {
            message: message.into(),
        };
    }

    pub fn load_next_page(&mut self, page: SongCommentPage) {
        if let CommentPanelState::LoadingMore(collection) = &mut self.state {
            collection.append_page(page);
            let collection = collection.clone();
            self.state = CommentPanelState::Ready(collection);
            return;
        }
        if let CommentPanelState::Ready(collection) = &mut self.state {
            collection.append_page(page);
            return;
        }
        self.state = CommentPanelState::Ready(CommentCollection::from_page(page, Vec::new()));
    }
}

fn relative_time(timestamp_ms: Option<f64>) -> Option<String> {
    let timestamp_ms = timestamp_ms?;
    if !timestamp_ms.is_finite() || timestamp_ms <= 0.0 {
        return None;
    }
    let now = chrono::Utc::now().timestamp_millis() as f64;
    let age = ((now - timestamp_ms).max(0.0) / 1_000.0) as u64;
    if age < 60 {
        return Some("刚刚".to_owned());
    }
    if age < 3_600 {
        return Some(format!("{} 分钟前", age / 60));
    }
    if age < 86_400 {
        return Some(format!("{} 小时前", age / 3_600));
    }
    Some(format!("{} 天前", age / 86_400))
}

#[component]
fn CommentItem(
    comment: SongComment,
    #[props(default)] is_hot: bool,
    #[props(default)] on_like: Option<EventHandler<String>>,
) -> Element {
    let id = comment.id.clone();
    let relative = comment
        .time_str
        .clone()
        .or_else(|| relative_time(comment.time));
    let avatar = comment.user.avatar.clone();
    let liked_state = comment.liked;
    let actionable_like = actionable_like_handler(liked_state, on_like);
    rsx! {
        article { class: "comment-item", key: "comment-{id}",
            if let Some(avatar) = avatar {
                img { class: "comment-avatar", src: "{avatar}", alt: "{comment.user.name}" }
            } else {
                div { class: "comment-avatar comment-avatar-empty", aria_hidden: "true", "{comment.user.name.chars().next().unwrap_or('·')}" }
            }
            div { class: "comment-main",
                header { class: "comment-header",
                    strong { "{comment.user.name}" }
                    if is_hot { span { class: "comment-hot", "热评" } }
                    if let Some(relative) = relative { time { "{relative}" } }
                }
                p { class: "comment-text", "{comment.text}" }
                if let Some(reply) = comment.reply.as_ref().and_then(|replies| replies.first()) {
                    aside { class: "comment-reply",
                        strong { "{reply.user.name}" }
                        span { "：{reply.text}" }
                    }
                }
                footer { class: "comment-footer",
                    if let Some((liked, on_like)) = actionable_like {
                        button {
                            class: if liked { "comment-like liked" } else { "comment-like" },
                            aria_label: if liked { "取消点赞" } else { "点赞" },
                            aria_pressed: "{liked}",
                            onclick: move |_| on_like.call(id.clone()),
                            "♥ {comment.liked_count.unwrap_or(0)}"
                        }
                    } else if let Some(liked) = liked_state {
                        span {
                            class: if liked { "comment-like-state liked" } else { "comment-like-state" },
                            aria_label: if liked { "已点赞" } else { "未点赞" },
                            "♥ {comment.liked_count.unwrap_or(0)}"
                        }
                    } else {
                        span { class: "comment-like-count", "♥ {comment.liked_count.unwrap_or(0)}" }
                    }
                }
            }
        }
    }
}

#[component]
pub fn CommentsPanel(
    model: CommentPanelModel,
    #[props(default)] on_like: Option<EventHandler<String>>,
    #[props(default)] on_load_more: EventHandler<()>,
    #[props(default)] on_load_page: EventHandler<CommentPageRequest>,
    #[props(default)] on_load_hot: EventHandler<CommentPageRequest>,
    #[props(default)] on_toggle_hot: EventHandler<()>,
    #[props(default)] on_retry: EventHandler<()>,
) -> Element {
    let loading_more = matches!(&model.state, CommentPanelState::LoadingMore(_));
    let state = if model
        .song
        .as_ref()
        .is_some_and(|song| song.platform == SongPlatform::Local)
    {
        CommentPanelState::Unavailable
    } else {
        match model.state.clone() {
            CommentPanelState::LoadingMore(collection) => CommentPanelState::Ready(collection),
            state => state,
        }
    };
    match state {
        CommentPanelState::Loading => rsx! {
            style { {include_str!("lyrics/styles.css")} }
            section { class: "comments-panel comments-loading", role: "status", aria_live: "polite",
                p { "正在加载评论" }
            }
        },
        CommentPanelState::Error { message } => rsx! {
            style { {include_str!("lyrics/styles.css")} }
            section { class: "comments-panel comments-error", role: "alert",
                p { "{message}" }
                button {
                    class: "button button-secondary",
                    onclick: move |_| on_retry.call(()),
                    "重试"
                }
            }
        },
        CommentPanelState::NoSong => rsx! {
            style { {include_str!("lyrics/styles.css")} }
            section { class: "comments-panel comments-empty", role: "status",
                p { "播放歌曲后查看评论" }
            }
        },
        CommentPanelState::Empty => rsx! {
            style { {include_str!("lyrics/styles.css")} }
            section { class: "comments-panel comments-empty", role: "status",
                p { "暂无评论" }
            }
        },
        CommentPanelState::Unavailable => rsx! {
            style { {include_str!("lyrics/styles.css")} }
            section { class: "comments-panel comments-unavailable", role: "status",
                p { "本地歌曲暂不支持评论" }
            }
        },
        CommentPanelState::Ready(collection) | CommentPanelState::LoadingMore(collection) => {
            let visible = collection.visible_comments().to_vec();
            let showing_hot = collection.show_hot && !collection.hot_comments.is_empty();
            let has_more = collection.has_more() && !showing_hot;
            let page_request = collection.request(false);
            let hot_request = collection.request(true);
            let has_hot_comments = !collection.hot_comments.is_empty();
            rsx! {
                style { {include_str!("lyrics/styles.css")} }
                section { class: "comments-panel", aria_label: "歌曲评论",
                    header { class: "comments-header",
                        h2 { "评论" }
                        span { "{collection.total}" }
                        if has_hot_comments {
                            button {
                                class: if showing_hot { "comments-hot-toggle active" } else { "comments-hot-toggle" },
                                aria_pressed: "{showing_hot}",
                                onclick: move |_| on_toggle_hot.call(()),
                                if showing_hot { "查看全部评论" } else { "查看热评" }
                            }
                        } else {
                            button {
                                class: "comments-hot-toggle",
                                onclick: move |_| on_load_hot.call(hot_request.clone()),
                                "查看热评"
                            }
                        }
                    }
                    if visible.is_empty() {
                        p { class: "comments-empty", "暂无评论" }
                    } else {
                        div { class: "comments-list", role: "list",
                            for comment in visible {
                                CommentItem {
                                    comment,
                                    is_hot: showing_hot,
                                    on_like: on_like,
                                }
                            }
                        }
                    }
                    if has_more {
                        button {
                            class: "button button-secondary comments-load-more",
                            disabled: loading_more,
                            onclick: move |_| {
                                on_load_page.call(page_request.clone());
                                on_load_more.call(());
                            },
                            if loading_more { "正在加载" } else { "加载更多" }
                        }
                    }
                }
            }
        }
    }
}

/// Backwards-compatible singular name used by page owners when embedding the
/// shared panel beside the lyric player.
#[component]
pub fn CommentPanel(
    model: CommentPanelModel,
    #[props(default)] on_like: Option<EventHandler<String>>,
    #[props(default)] on_load_more: EventHandler<()>,
    #[props(default)] on_load_page: EventHandler<CommentPageRequest>,
    #[props(default)] on_load_hot: EventHandler<CommentPageRequest>,
    #[props(default)] on_toggle_hot: EventHandler<()>,
    #[props(default)] on_retry: EventHandler<()>,
) -> Element {
    rsx! {
        CommentsPanel {
            model,
            on_like,
            on_load_more,
            on_load_page,
            on_load_hot,
            on_toggle_hot,
            on_retry,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::lyrics_comments::SongCommentUser;

    fn comment(id: &str) -> SongComment {
        SongComment {
            id: id.to_owned(),
            root_id: None,
            text: format!("comment {id}"),
            time: None,
            time_str: None,
            location: None,
            images: None,
            liked_count: Some(1),
            liked: Some(false),
            reply_num: None,
            user: SongCommentUser {
                id: Some("u".to_owned()),
                name: "User".to_owned(),
                avatar: None,
            },
            reply: None,
        }
    }

    fn page(page: u64, max_page: u64, comments: Vec<SongComment>) -> SongCommentPage {
        SongCommentPage {
            source: LxSourcePlatform::Tx,
            comments,
            total: 3,
            page,
            limit: DEFAULT_COMMENT_LIMIT,
            max_page,
        }
    }

    #[test]
    fn page_request_clamps_invalid_pagination() {
        assert_eq!(
            CommentPageRequest::new(0, 0, false),
            CommentPageRequest {
                page: 1,
                limit: 1,
                hot: false,
                cursor: None,
            }
        );
    }

    #[test]
    fn append_pages_and_has_more_follow_backend_max_page() {
        let mut collection = CommentCollection::from_page(page(1, 2, vec![comment("1")]), vec![]);
        assert!(collection.has_more());
        assert_eq!(collection.request(false).page, 2);
        assert_eq!(collection.request(false).cursor.as_deref(), Some("1"));
        assert_eq!(collection.request(true).page, 1);
        assert_eq!(collection.request(true).limit, HOT_COMMENT_LIMIT);
        collection.append_page(page(2, 2, vec![comment("2")]));
        assert_eq!(collection.comments.len(), 2);
        assert!(!collection.has_more());
    }

    #[test]
    fn loading_more_keeps_comments_visible_until_the_next_page_arrives() {
        let mut model = CommentPanelModel::default();
        model.set_page(page(1, 2, vec![comment("1")]), Vec::new());
        model.begin_loading_more();
        let CommentPanelState::LoadingMore(collection) = &model.state else {
            panic!("pagination should retain the loaded page while loading");
        };
        assert_eq!(collection.visible_comments()[0].id, "1");
        model.load_next_page(page(2, 2, vec![comment("2")]));
        let CommentPanelState::Ready(collection) = &model.state else {
            panic!("the next page should restore the ready state");
        };
        assert_eq!(collection.comments.len(), 2);
        assert!(!collection.has_more());
    }

    #[test]
    fn hot_comments_toggle_and_like_update_both_lists() {
        let mut collection =
            CommentCollection::from_page(page(1, 1, vec![comment("normal")]), vec![comment("hot")]);
        assert_eq!(collection.visible_comments()[0].id, "hot");
        collection.toggle_hot();
        assert_eq!(collection.visible_comments()[0].id, "normal");
        assert!(collection.toggle_like("hot"));
        assert_eq!(collection.hot_comments[0].liked, Some(true));
        assert_eq!(collection.hot_comments[0].liked_count, Some(2));
    }

    #[test]
    fn no_comments_and_provider_errors_are_explicit() {
        let mut model = CommentPanelModel::for_song(None);
        assert_eq!(model.state, CommentPanelState::NoSong);
        model.begin_loading();
        assert_eq!(model.state, CommentPanelState::Loading);
        model.set_error("评论服务暂不可用");
        assert_eq!(
            model.state,
            CommentPanelState::Error {
                message: "评论服务暂不可用".to_owned()
            }
        );
    }

    #[test]
    fn local_song_comments_are_disabled() {
        let song = serde_json::from_value(serde_json::json!({
            "id": "local-1", "name": "Local", "artist": "Artist", "album": "Album",
            "duration": 120.0, "platform": "local"
        }))
        .unwrap();
        let model = CommentPanelModel::for_song(Some(song));
        assert_eq!(model.state, CommentPanelState::Unavailable);
        assert!(!model.state.is_empty());
    }

    #[test]
    fn empty_provider_page_is_distinct_from_no_song() {
        let mut model = CommentPanelModel::default();
        model.set_page(page(1, 1, Vec::new()), Vec::new());
        assert_eq!(model.state, CommentPanelState::Empty);
    }

    #[test]
    fn comment_like_state_never_implies_an_action_without_a_handler() {
        let liked = comment("liked");
        assert!(liked.liked.is_some());
        assert!(actionable_like_handler(liked.liked, None).is_none());
        assert!(actionable_like_handler(Some(false), None).is_none());
    }

    #[test]
    fn all_five_online_sources_support_comment_requests() {
        for source in [
            LxSourcePlatform::Wy,
            LxSourcePlatform::Tx,
            LxSourcePlatform::Kw,
            LxSourcePlatform::Kg,
            LxSourcePlatform::Mg,
        ] {
            assert!(CommentCollection::source_supports_comments(source));
        }
    }

    #[test]
    fn netease_comment_fixture_maps_to_ready_state() {
        let page: SongCommentPage = serde_json::from_str(include_str!(
            "../../../tests/fixtures/lyrics_comments/comments-page-netease.json"
        ))
        .unwrap();
        let mut model = CommentPanelModel::default();
        model.set_page(page, Vec::new());
        assert!(matches!(model.state, CommentPanelState::Ready(_)));
        assert!(CommentCollection::source_supports_comments(
            LxSourcePlatform::Wy
        ));
    }
}
