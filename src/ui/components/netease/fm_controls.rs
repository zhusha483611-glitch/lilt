use dioxus::prelude::*;

/// Actions exposed by Personal FM.  Keeping the controls callback-driven keeps
/// Netease's cloud-like state distinct from app-level favorites.
#[component]
pub fn FmControls(
    liked: bool,
    #[props(default)] busy: bool,
    on_like: EventHandler<()>,
    on_trash: EventHandler<()>,
    on_next: EventHandler<()>,
) -> Element {
    rsx! {
        style { {include_str!("styles.css")} }
        div { class: "netease-fm-controls", role: "toolbar", aria_label: "私人 FM 操作",
            button {
                class: "button button-secondary",
                disabled: busy,
                onclick: move |_| on_trash.call(()),
                "不喜欢 · 下一首"
            }
            button {
                class: if liked { "button button-primary liked" } else { "button button-secondary" },
                disabled: busy,
                onclick: move |_| on_like.call(()),
                if liked { "已喜欢" } else { "喜欢" }
            }
            button {
                class: "button button-secondary",
                disabled: busy,
                onclick: move |_| on_next.call(()),
                "下一首"
            }
        }
    }
}
