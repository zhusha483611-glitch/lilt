use dioxus::prelude::*;

/// The user visible state of QR login.  The numeric Netease codes are kept in
/// [`QrLoginState::apply_code`] so transport code does not leak into markup.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum QrLoginPhase {
    Idle,
    Loading,
    Waiting,
    Scanned,
    Success,
    Expired,
    Error,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QrScannedUser {
    pub nickname: String,
    pub avatar_url: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QrLoginState {
    pub phase: QrLoginPhase,
    pub key: Option<String>,
    pub qr_image: Option<String>,
    pub scanned_user: Option<QrScannedUser>,
    pub message: Option<String>,
}

impl Default for QrLoginState {
    fn default() -> Self {
        Self {
            phase: QrLoginPhase::Idle,
            key: None,
            qr_image: None,
            scanned_user: None,
            message: None,
        }
    }
}

impl QrLoginState {
    pub fn loading() -> Self {
        Self {
            phase: QrLoginPhase::Loading,
            ..Self::default()
        }
    }

    pub fn waiting(key: impl Into<String>) -> Self {
        Self {
            phase: QrLoginPhase::Waiting,
            key: Some(key.into()),
            ..Self::default()
        }
    }

    pub fn with_image(mut self, image: Option<String>) -> Self {
        self.qr_image = image;
        self
    }

    /// Apply a Netease QR status code (800/801/802/803).
    pub fn apply_code(mut self, code: i32, user: Option<QrScannedUser>) -> Self {
        self.scanned_user = user;
        self.message = None;
        self.phase = match code {
            800 => QrLoginPhase::Expired,
            801 => QrLoginPhase::Waiting,
            802 => QrLoginPhase::Scanned,
            803 => QrLoginPhase::Success,
            _ => {
                self.message = Some(format!("二维码状态异常（{code}）"));
                QrLoginPhase::Error
            }
        };
        self
    }

    pub fn error(mut self, message: impl Into<String>) -> Self {
        self.phase = QrLoginPhase::Error;
        self.message = Some(message.into());
        self
    }

    pub fn is_polling(&self) -> bool {
        matches!(self.phase, QrLoginPhase::Waiting | QrLoginPhase::Scanned)
    }
}

fn phase_message(state: &QrLoginState) -> String {
    if let Some(message) = state.message.as_deref() {
        return message.to_owned();
    }
    match state.phase {
        QrLoginPhase::Idle => "准备二维码登录".to_owned(),
        QrLoginPhase::Loading => "正在生成二维码…".to_owned(),
        QrLoginPhase::Waiting => "请使用网易云音乐 App 扫码".to_owned(),
        QrLoginPhase::Scanned => "已扫码，请在手机上确认".to_owned(),
        QrLoginPhase::Success => "登录成功".to_owned(),
        QrLoginPhase::Expired => "二维码已过期，请刷新".to_owned(),
        QrLoginPhase::Error => "登录失败，请重试".to_owned(),
    }
}

/// A login barrier used by all Netease-only routes.
#[component]
pub fn LoginGate(authenticated: bool, on_login: EventHandler<()>) -> Element {
    if authenticated {
        return rsx! {};
    }
    rsx! {
        style { {include_str!("styles.css")} }
        section { class: "netease-login-gate", role: "status",
            h2 { "登录后继续" }
            p { "网易云歌单、每日推荐和私人 FM 需要有效的网易云账号。" }
            button {
                class: "button button-primary",
                onclick: move |_| on_login.call(()),
                "打开登录"
            }
        }
    }
}

#[derive(Props, Clone, PartialEq)]
pub struct LoginModalProps {
    pub open: bool,
    pub qr: QrLoginState,
    #[props(default)]
    pub cookie_input: String,
    #[props(default)]
    pub cookie_error: Option<String>,
    #[props(default)]
    pub busy: bool,
    pub on_close: EventHandler<()>,
    pub on_refresh_qr: EventHandler<()>,
    pub on_cookie_input: EventHandler<String>,
    pub on_cookie_submit: EventHandler<()>,
}

/// QR/Cookie login modal. The auth owner handles polling and session storage;
/// this component renders the QR and Cookie states it receives.
#[component]
pub fn LoginModal(props: LoginModalProps) -> Element {
    if !props.open {
        return rsx! {};
    }
    let qr_url = props
        .qr
        .key
        .as_deref()
        .map(|key| format!("https://music.163.com/login?codekey={key}"));
    let qr_image = props.qr.qr_image.clone();
    let is_expired = props.qr.phase == QrLoginPhase::Expired;
    let is_success = props.qr.phase == QrLoginPhase::Success;
    let input_value = props.cookie_input.clone();
    let error = props.cookie_error.clone();
    rsx! {
        style { {include_str!("styles.css")} }
        div { class: "netease-modal-backdrop", role: "presentation", onclick: move |_| props.on_close.call(()),
            div {
                class: "netease-modal",
                role: "dialog",
                aria_modal: "true",
                aria_label: "网易云登录",
                onclick: move |event| event.stop_propagation(),
                header { class: "netease-modal-header",
                    div {
                        h2 { "登录网易云音乐" }
                        p { "登录后可访问你的歌单和个性化内容。" }
                    }
                    button { class: "button button-quiet", aria_label: "关闭", onclick: move |_| props.on_close.call(()), "关闭" }
                }
                div { class: "netease-login-grid",
                    section { class: "netease-qr-panel",
                        h3 { "扫码登录" }
                        div { class: "netease-qr-box",
                            if let Some(image) = qr_image {
                                if is_success {
                                    div { class: "netease-qr-success", role: "status", "登录成功" }
                                } else {
                                    img { src: "{qr_image_src(&image)}", alt: "网易云登录二维码" }
                                }
                            } else if let Some(url) = qr_url {
                                a { href: "{url}", target: "_blank", rel: "noreferrer", "在浏览器中打开扫码登录" }
                            } else {
                                span { "二维码尚未生成" }
                            }
                        }
                        p { class: "netease-login-status", "{phase_message(&props.qr)}" }
                        if let Some(user) = props.qr.scanned_user.as_ref() {
                            p { class: "netease-login-user", "已识别：{user.nickname}" }
                        }
                        div { class: "netease-modal-actions",
                            button {
                                class: "button button-secondary",
                                disabled: props.busy,
                                onclick: move |_| props.on_refresh_qr.call(()),
                                if is_expired { "重新生成" } else { "刷新二维码" }
                            }
                        }
                    }
                    section { class: "netease-cookie-panel",
                        h3 { "Cookie 登录" }
                        p { "粘贴网易云 Cookie；验证成功后会保存为当前登录会话。" }
                        textarea {
                            rows: "4",
                            value: input_value,
                            placeholder: "粘贴完整的网易云 Cookie",
                            aria_label: "网易云 Cookie",
                            oninput: move |event| props.on_cookie_input.call(event.value()),
                        }
                        if let Some(message) = error {
                            p { class: "netease-form-error", role: "alert", "{message}" }
                        }
                        button {
                            class: "button button-primary",
                            disabled: props.busy,
                            onclick: move |_| props.on_cookie_submit.call(()),
                            "验证并登录"
                        }
                    }
                }
            }
        }
    }
}

fn qr_image_src(image: &str) -> String {
    if image.starts_with("data:") {
        return image.to_owned();
    }
    format!("data:image/png;base64,{image}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qr_codes_follow_the_netease_login_contract() {
        let state = QrLoginState::waiting("key").apply_code(
            802,
            Some(QrScannedUser {
                nickname: "小芸".to_owned(),
                avatar_url: None,
            }),
        );
        assert_eq!(state.phase, QrLoginPhase::Scanned);
        assert!(state.is_polling());
        assert_eq!(state.scanned_user.as_ref().unwrap().nickname, "小芸");

        let expired = state.apply_code(800, None);
        assert_eq!(expired.phase, QrLoginPhase::Expired);
        assert!(!expired.is_polling());
        assert_eq!(expired.apply_code(803, None).phase, QrLoginPhase::Success);
    }

    #[test]
    fn unknown_qr_code_is_an_explicit_error() {
        let state = QrLoginState::default().apply_code(500, None);
        assert_eq!(state.phase, QrLoginPhase::Error);
        assert!(state.message.unwrap().contains("500"));
    }

    #[test]
    fn qr_image_accepts_data_urls_and_raw_base64() {
        assert_eq!(
            qr_image_src("data:image/png;base64,encoded"),
            "data:image/png;base64,encoded"
        );
        assert_eq!(qr_image_src("encoded"), "data:image/png;base64,encoded");
    }
}
