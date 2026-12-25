use dioxus::prelude::*;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum MvPlaybackState {
    Loading,
    Ready { url: String },
    Empty,
    Error(String),
}

impl MvPlaybackState {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Loading => "正在获取 MV…",
            Self::Ready { .. } => "MV 已就绪",
            Self::Empty => "暂无可用的 MV 播放地址",
            Self::Error(_) => "MV 加载失败",
        }
    }
}

#[derive(Props, Clone, PartialEq)]
pub struct MvModalProps {
    pub open: bool,
    pub title: String,
    #[props(default)]
    pub artist: Option<String>,
    pub state: MvPlaybackState,
    pub on_close: EventHandler<()>,
    pub on_retry: EventHandler<()>,
}

/// MV playback surface with explicit loading, success, empty and failure
/// states.  The route resolves the URL through the Netease domain contract;
/// this component only owns media presentation and closing/retry actions.
#[component]
pub fn MvModal(props: MvModalProps) -> Element {
    let mut media_error = use_signal(|| false);
    if !props.open {
        return rsx! {};
    }
    let title = props.title.clone();
    let artist = props.artist.clone();
    let error = match &props.state {
        MvPlaybackState::Error(message) => Some(message.clone()),
        _ => None,
    };
    let error_message = error.unwrap_or_else(|| "MV 加载失败".to_owned());
    let on_retry = props.on_retry;
    rsx! {
        style { {include_str!("styles.css")} }
        div { class: "netease-mv-backdrop", role: "presentation", onclick: move |_| props.on_close.call(()),
            div {
                class: "netease-mv-modal",
                role: "dialog",
                aria_modal: "true",
                aria_label: "网易云 MV",
                onclick: move |event| event.stop_propagation(),
                header { class: "netease-modal-header",
                    div {
                        h2 { "{title}" }
                        if let Some(artist) = artist { p { class: "page-subtitle", "{artist}" } }
                    }
                    button { class: "button button-quiet", onclick: move |_| props.on_close.call(()), "关闭" }
                }
                div { class: "netease-mv-stage",
                    match &props.state {
                        MvPlaybackState::Loading => rsx! { p { role: "status", "{props.state.label()}" } },
                        MvPlaybackState::Ready { url } => rsx! {
                            video {
                                controls: true,
                                autoplay: true,
                                src: "{url}",
                                aria_label: "{title} MV",
                                onerror: move |_| media_error.set(true),
                            }
                        },
                        MvPlaybackState::Empty => rsx! { p { role: "status", "{props.state.label()}" } },
                        MvPlaybackState::Error(_) => rsx! {
                            p { role: "alert", "{error_message}" }
                            button { class: "button button-secondary", onclick: move |_| props.on_retry.call(()), "重试" }
                        },
                    }
                }
                if let MvPlaybackState::Error(message) = &props.state {
                    if message.contains("CORS") || message.contains("cors") {
                        p { class: "netease-form-error", role: "note", "浏览器播放需要网易云 MV 接口允许跨域请求；此端点尚未完成浏览器验收。" }
                    }
                }
                if media_error() {
                    p { class: "netease-form-error", role: "alert", "浏览器无法播放这个 MV。" }
                    button {
                        class: "button button-secondary",
                        onclick: move |_| {
                            media_error.set(false);
                            on_retry.call(());
                        },
                        "重试"
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mv_state_keeps_empty_and_failure_distinct() {
        assert_eq!(MvPlaybackState::Empty.label(), "暂无可用的 MV 播放地址");
        assert_eq!(
            MvPlaybackState::Error("offline".to_owned()).label(),
            "MV 加载失败"
        );
        assert_eq!(
            MvPlaybackState::Ready {
                url: "https://video.test/mv.mp4".to_owned()
            }
            .label(),
            "MV 已就绪"
        );
    }
}
