use dioxus::prelude::*;

#[derive(Props, Clone, PartialEq)]
pub struct PlaylistEditFormProps {
    pub open: bool,
    pub name: String,
    pub description: String,
    #[props(default)]
    pub busy: bool,
    pub on_name: EventHandler<String>,
    pub on_description: EventHandler<String>,
    pub on_submit: EventHandler<()>,
    pub on_cancel: EventHandler<()>,
}

#[component]
pub fn PlaylistEditForm(props: PlaylistEditFormProps) -> Element {
    if !props.open {
        return rsx! {};
    }
    let name = props.name.clone();
    let description = props.description.clone();
    rsx! {
        style { {include_str!("styles.css")} }
        div { class: "netease-modal-backdrop", role: "presentation", onclick: move |_| props.on_cancel.call(()),
            div {
                class: "netease-modal netease-playlist-editor",
                role: "dialog",
                aria_modal: "true",
                aria_label: "编辑歌单",
                onclick: move |event| event.stop_propagation(),
                header { class: "netease-modal-header",
                    h2 { "编辑歌单" }
                    button { class: "button button-quiet", onclick: move |_| props.on_cancel.call(()), "关闭" }
                }
                label { "歌单名称"
                    input {
                        r#type: "text",
                        value: name,
                        aria_label: "歌单名称",
                        oninput: move |event| props.on_name.call(event.value()),
                    }
                }
                label { "描述"
                    textarea {
                        value: description,
                        aria_label: "歌单描述",
                        oninput: move |event| props.on_description.call(event.value()),
                    }
                }
                div { class: "netease-modal-actions",
                    button { class: "button button-quiet", onclick: move |_| props.on_cancel.call(()), "取消" }
                    button {
                        class: "button button-primary",
                        disabled: props.busy || props.name.trim().is_empty(),
                        onclick: move |_| props.on_submit.call(()),
                        if props.busy { "保存中…" } else { "保存" }
                    }
                }
            }
        }
    }
}

/// A compact destructive/action toolbar used by playlist detail pages.
#[component]
pub fn PlaylistEditor(
    is_owner: bool,
    #[props(default)] busy: bool,
    on_edit: EventHandler<()>,
    on_delete: EventHandler<()>,
    on_public: EventHandler<()>,
) -> Element {
    if !is_owner {
        return rsx! {};
    }
    rsx! {
        style { {include_str!("styles.css")} }
        div { class: "netease-playlist-actions", role: "toolbar", aria_label: "歌单操作",
            button { class: "button button-secondary", disabled: busy, onclick: move |_| on_edit.call(()), "编辑" }
            button { class: "button button-secondary", disabled: busy, onclick: move |_| on_public.call(()), "设为公开" }
            button { class: "button button-quiet danger", disabled: busy, onclick: move |_| on_delete.call(()), "删除" }
        }
    }
}
