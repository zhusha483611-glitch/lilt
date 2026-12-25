//! Desktop/Web system capability contracts and native window helpers.
//!
//! The Electron main process provided window management, tray menus, global
//! shortcuts, directory pickers and window-state persistence.  This module
//! keeps those behavioural rules as pure, testable data first and supplies
//! thin native adapters (rfd pickers, tao window commands) on desktop targets
//! so the Dioxus shell and the Web build share one capability contract.

pub mod instance;
pub mod lyrics;
pub mod media;
pub mod shortcuts;
pub mod tray;
pub mod window;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const DEFAULT_WINDOW_WIDTH: f64 = 1400.0;
pub const DEFAULT_WINDOW_HEIGHT: f64 = 900.0;
pub const DEFAULT_MIN_WINDOW_WIDTH: f64 = 1000.0;
pub const DEFAULT_MIN_WINDOW_HEIGHT: f64 = 700.0;
pub const MINI_WINDOW_WIDTH: f64 = 360.0;
pub const MINI_WINDOW_HEIGHT: f64 = 118.0;
pub const MIN_WINDOW_OPACITY: f64 = 0.35;
pub const MAX_WINDOW_OPACITY: f64 = 1.0;
pub const WINDOW_STATE_DOCUMENT: &str = "window-state";
pub const GLOBAL_SHORTCUTS_DOCUMENT: &str = "global-shortcuts";

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DesktopPlatform {
    Windows,
    Macos,
    Linux,
}

impl DesktopPlatform {
    pub fn current() -> Self {
        #[cfg(target_os = "windows")]
        {
            Self::Windows
        }
        #[cfg(target_os = "macos")]
        {
            Self::Macos
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            Self::Linux
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Windows => "win32",
            Self::Macos => "darwin",
            Self::Linux => "linux",
        }
    }

    pub fn is_mac(self) -> bool {
        self == Self::Macos
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowBounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl WindowBounds {
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width: width.max(1.0),
            height: height.max(1.0),
        }
    }

    /// Center a `width`x`height` rectangle inside these bounds.
    pub fn centered_child(self, width: f64, height: f64) -> Self {
        Self::new(
            self.x + (self.width - width) / 2.0,
            self.y + (self.height - height) / 2.0,
            width,
            height,
        )
    }

    /// Clamp the rectangle inside a work area, keeping its size when it fits.
    pub fn clamp_to(self, work_area: WindowBounds) -> Self {
        let width = self.width.min(work_area.width.max(1.0));
        let height = self.height.min(work_area.height.max(1.0));
        let max_x = work_area.x + work_area.width - width;
        let max_y = work_area.y + work_area.height - height;
        Self::new(
            self.x.clamp(work_area.x, max_x.max(work_area.x)),
            self.y.clamp(work_area.y, max_y.max(work_area.y)),
            width,
            height,
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedWindowState {
    pub bounds: Option<WindowBounds>,
    #[serde(default)]
    pub is_maximized: bool,
    #[serde(default, rename = "alwaysOnTop", alias = "mainWindowAlwaysOnTop")]
    pub main_window_always_on_top: bool,
    #[serde(default)]
    pub mini_bounds: Option<WindowBounds>,
    #[serde(
        default = "default_window_opacity",
        rename = "opacity",
        alias = "mainWindowOpacity"
    )]
    pub main_window_opacity: f64,
}

fn default_window_opacity() -> f64 {
    MAX_WINDOW_OPACITY
}

impl Default for PersistedWindowState {
    fn default() -> Self {
        Self {
            bounds: None,
            is_maximized: false,
            main_window_always_on_top: false,
            mini_bounds: None,
            main_window_opacity: MAX_WINDOW_OPACITY,
        }
    }
}

impl PersistedWindowState {
    pub fn from_document(value: Option<&Value>) -> Self {
        let Some(value) = value else {
            return Self::default();
        };
        let value = value
            .get("data")
            .and_then(|data| data.get("data"))
            .unwrap_or(value);
        let bounds = value.get("bounds").and_then(parse_window_bounds);
        let mini_bounds = value.get("miniBounds").and_then(parse_window_bounds);
        Self {
            bounds,
            is_maximized: value
                .get("isMaximized")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            main_window_always_on_top: value
                .get("alwaysOnTop")
                .or_else(|| value.get("mainWindowAlwaysOnTop"))
                .and_then(Value::as_bool)
                .unwrap_or(false),
            mini_bounds,
            main_window_opacity: clamp_window_opacity(
                value
                    .get("opacity")
                    .or_else(|| value.get("mainWindowOpacity"))
                    .and_then(Value::as_f64)
                    .unwrap_or(MAX_WINDOW_OPACITY),
            ),
        }
    }

    pub fn to_document(&self) -> Value {
        json!({
            "bounds": self.bounds,
            "isMaximized": self.is_maximized,
            "alwaysOnTop": self.main_window_always_on_top,
            "miniBounds": self.mini_bounds,
            "opacity": self.main_window_opacity,
        })
    }
}

fn parse_window_bounds(value: &Value) -> Option<WindowBounds> {
    Some(WindowBounds::new(
        value.get("x")?.as_f64()?,
        value.get("y")?.as_f64()?,
        value.get("width")?.as_f64()?,
        value.get("height")?.as_f64()?,
    ))
}

pub fn clamp_window_opacity(opacity: f64) -> f64 {
    if !opacity.is_finite() {
        return MAX_WINDOW_OPACITY;
    }
    opacity.clamp(MIN_WINDOW_OPACITY, MAX_WINDOW_OPACITY)
}

/// Where a close request originated: the custom title bar button or the OS
/// window close button / keyboard shortcut.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CloseSource {
    TitleBar,
    Os,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CloseBehavior {
    Ask,
    Background,
    Quit,
}

impl CloseBehavior {
    pub fn parse(value: &str) -> Self {
        match value {
            "background" => Self::Background,
            "quit" => Self::Quit,
            _ => Self::Ask,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CloseDecision {
    ShowDialog,
    HideToBackground,
    Quit,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CloseDecisionOutcome {
    Applied,
    Unsupported,
}

/// Decide what a close request should do.
///
/// Legacy behaviour: the Windows native close button always quits; macOS
/// native close shows the renderer dialog; the custom title bar button obeys
/// the configured `closeBehavior` (ask dialog, hide to background or quit).
pub fn decide_close(
    platform: DesktopPlatform,
    behavior: CloseBehavior,
    source: CloseSource,
) -> CloseDecision {
    match source {
        CloseSource::Os if platform == DesktopPlatform::Windows => CloseDecision::Quit,
        CloseSource::Os if platform.is_mac() => CloseDecision::ShowDialog,
        CloseSource::Os => match behavior {
            CloseBehavior::Background => CloseDecision::HideToBackground,
            CloseBehavior::Quit => CloseDecision::Quit,
            CloseBehavior::Ask => CloseDecision::ShowDialog,
        },
        CloseSource::TitleBar => match behavior {
            CloseBehavior::Background => CloseDecision::HideToBackground,
            CloseBehavior::Quit => CloseDecision::Quit,
            CloseBehavior::Ask => CloseDecision::ShowDialog,
        },
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MiniModeState {
    pub enabled: bool,
    pub pre_mini_bounds: Option<WindowBounds>,
    pub pre_mini_was_maximized: bool,
    pub mini_bounds: Option<WindowBounds>,
}

/// Result of toggling mini mode, consumed by the native window adapter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MiniModeTransition {
    pub enabled: bool,
    pub bounds: WindowBounds,
    pub resizable: bool,
    pub opacity: f64,
    pub maximize_after: bool,
}

impl MiniModeState {
    pub fn set_enabled(
        &mut self,
        enabled: bool,
        current: WindowBounds,
        work_area: WindowBounds,
        is_maximized: bool,
        opacity: f64,
    ) -> Option<MiniModeTransition> {
        if self.enabled == enabled {
            return None;
        }
        if enabled {
            self.pre_mini_bounds = Some(current);
            self.pre_mini_was_maximized = is_maximized;
            let target = match self.mini_bounds {
                Some(previous) => WindowBounds::new(
                    previous.x,
                    previous.y,
                    MINI_WINDOW_WIDTH,
                    MINI_WINDOW_HEIGHT,
                ),
                None => current
                    .centered_child(MINI_WINDOW_WIDTH, MINI_WINDOW_HEIGHT)
                    .clamp_to(work_area),
            };
            self.mini_bounds = Some(target);
            self.enabled = true;
            Some(MiniModeTransition {
                enabled: true,
                bounds: target,
                resizable: false,
                opacity: clamp_window_opacity(opacity),
                maximize_after: false,
            })
        } else {
            let restore = self.pre_mini_bounds.unwrap_or(current).clamp_to(work_area);
            let was_maximized = self.pre_mini_was_maximized;
            self.enabled = false;
            self.pre_mini_bounds = None;
            self.pre_mini_was_maximized = false;
            Some(MiniModeTransition {
                enabled: false,
                bounds: restore,
                resizable: true,
                opacity: MAX_WINDOW_OPACITY,
                maximize_after: was_maximized,
            })
        }
    }

    pub fn record_mini_bounds(&mut self, bounds: WindowBounds) {
        if self.enabled {
            self.mini_bounds = Some(bounds);
        }
    }
}

/// Window actions that the shell can request; the native adapter maps them to
/// tao/wry calls and the Web adapter reports them as unsupported.
#[derive(Clone, Debug, PartialEq)]
pub enum WindowCommand {
    Minimize,
    ToggleMaximize,
    SetMaximized(bool),
    SetVisible(bool),
    SetAlwaysOnTop(bool),
    SetOpacity(f64),
    SetMiniMode(bool),
    SetFullscreen(bool),
    SetResizable(bool),
    SetSize(f64, f64),
    SetPosition(f64, f64),
    SetTitle(String),
    HideToTray,
    Quit,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SystemCapabilities {
    pub native_window: bool,
    pub tray: bool,
    pub global_shortcuts: bool,
    pub directory_picker: bool,
    pub local_music_scan: bool,
    pub song_download: bool,
    pub desktop_lyrics: bool,
    pub media_session: bool,
    pub native_store: bool,
}

impl SystemCapabilities {
    pub fn desktop() -> Self {
        Self {
            native_window: true,
            tray: false,
            global_shortcuts: false,
            directory_picker: true,
            local_music_scan: true,
            song_download: true,
            desktop_lyrics: true,
            media_session: false,
            native_store: true,
        }
    }

    pub fn web() -> Self {
        Self {
            native_window: false,
            tray: false,
            global_shortcuts: false,
            directory_picker: false,
            local_music_scan: false,
            song_download: false,
            desktop_lyrics: false,
            media_session: false,
            native_store: false,
        }
    }

    pub fn for_current_target() -> Self {
        #[cfg(target_arch = "wasm32")]
        {
            Self::web()
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if cfg!(feature = "desktop") {
                Self::desktop()
            } else {
                Self::web()
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum GlobalShortcutAction {
    PlayPause,
    Previous,
    Next,
}

impl GlobalShortcutAction {
    pub const ALL: [Self; 3] = [Self::PlayPause, Self::Previous, Self::Next];

    pub fn key(self) -> &'static str {
        match self {
            Self::PlayPause => "playPause",
            Self::Previous => "previous",
            Self::Next => "next",
        }
    }

    pub fn default_accelerator(self) -> &'static str {
        match self {
            Self::PlayPause => "MediaPlayPause",
            Self::Previous => "MediaPreviousTrack",
            Self::Next => "MediaNextTrack",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlobalShortcutConfig {
    pub play_pause: Option<String>,
    pub previous: Option<String>,
    pub next: Option<String>,
}

impl Default for GlobalShortcutConfig {
    fn default() -> Self {
        Self {
            play_pause: Some(
                GlobalShortcutAction::PlayPause
                    .default_accelerator()
                    .to_owned(),
            ),
            previous: Some(
                GlobalShortcutAction::Previous
                    .default_accelerator()
                    .to_owned(),
            ),
            next: Some(GlobalShortcutAction::Next.default_accelerator().to_owned()),
        }
    }
}

impl GlobalShortcutConfig {
    pub fn get(&self, action: GlobalShortcutAction) -> Option<&str> {
        match action {
            GlobalShortcutAction::PlayPause => self.play_pause.as_deref(),
            GlobalShortcutAction::Previous => self.previous.as_deref(),
            GlobalShortcutAction::Next => self.next.as_deref(),
        }
    }

    pub fn set(&mut self, action: GlobalShortcutAction, accelerator: Option<String>) {
        let value = accelerator
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        match action {
            GlobalShortcutAction::PlayPause => self.play_pause = value,
            GlobalShortcutAction::Previous => self.previous = value,
            GlobalShortcutAction::Next => self.next = value,
        }
    }

    /// Normalize a persisted document the way `normalizeGlobalShortcutConfig`
    /// does: missing keys keep the default, explicit `null`/blank disables the
    /// shortcut, and non-string values fall back to the default.
    pub fn from_document(value: Option<&Value>) -> Self {
        let Some(raw) = value else {
            return Self::default();
        };
        let raw = raw
            .get("data")
            .and_then(|data| data.get("data"))
            .unwrap_or(raw);
        let defaults = Self::default();
        let mut config = defaults.clone();
        for action in GlobalShortcutAction::ALL {
            let default = defaults.get(action).map(str::to_owned);
            let field = raw.get(action.key());
            let next = match field {
                None => default,
                Some(Value::Null) => None,
                Some(Value::String(text)) => {
                    let trimmed = text.trim();
                    (!trimmed.is_empty()).then(|| trimmed.to_owned())
                }
                Some(_) => default,
            };
            config.set(action, next);
        }
        config
    }

    pub fn to_document(&self) -> Value {
        json!({
            "playPause": self.play_pause,
            "previous": self.previous,
            "next": self.next,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlobalShortcutStatus {
    pub accelerator: Option<String>,
    pub registered: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlobalShortcutStateDocument {
    pub config: GlobalShortcutConfig,
    pub status: [GlobalShortcutStatus; 3],
}

impl GlobalShortcutStateDocument {
    pub fn empty(config: GlobalShortcutConfig) -> Self {
        Self {
            status: [
                GlobalShortcutStatus {
                    accelerator: config.play_pause.clone(),
                    registered: false,
                    error: None,
                },
                GlobalShortcutStatus {
                    accelerator: config.previous.clone(),
                    registered: false,
                    error: None,
                },
                GlobalShortcutStatus {
                    accelerator: config.next.clone(),
                    registered: false,
                    error: None,
                },
            ],
            config,
        }
    }
}

/// Format an Electron-style accelerator for display, matching
/// `formatGlobalShortcut` in `src/utils/globalShortcuts.ts`.
pub fn format_global_shortcut(accelerator: Option<&str>, platform: DesktopPlatform) -> String {
    let Some(accelerator) = accelerator else {
        return "未设置".to_owned();
    };
    match accelerator {
        "MediaPlayPause" => return "系统播放 / 暂停键".to_owned(),
        "MediaPreviousTrack" => return "系统上一曲键".to_owned(),
        "MediaNextTrack" => return "系统下一曲键".to_owned(),
        "MediaStop" => return "系统停止键".to_owned(),
        _ => {}
    }
    accelerator
        .split('+')
        .map(|token| format_shortcut_token(token, platform))
        .collect::<Vec<_>>()
        .join(" + ")
}

fn format_shortcut_token(token: &str, platform: DesktopPlatform) -> String {
    let token = token.trim();
    let is_mac = platform.is_mac();
    match token {
        "CommandOrControl" | "CmdOrCtrl" => {
            if is_mac {
                "Cmd".to_owned()
            } else {
                "Ctrl".to_owned()
            }
        }
        "Command" | "Cmd" => {
            if is_mac {
                "Cmd".to_owned()
            } else {
                "Command".to_owned()
            }
        }
        "Control" | "Ctrl" => {
            if is_mac {
                "Control".to_owned()
            } else {
                "Ctrl".to_owned()
            }
        }
        "Alt" | "Option" => {
            if is_mac {
                "Option".to_owned()
            } else {
                "Alt".to_owned()
            }
        }
        "Shift" => "Shift".to_owned(),
        "Super" | "Meta" => {
            if is_mac {
                "Cmd".to_owned()
            } else {
                "Win".to_owned()
            }
        }
        "Escape" | "Esc" => "Esc".to_owned(),
        "Enter" | "Return" => "Enter".to_owned(),
        "PageUp" => "PgUp".to_owned(),
        "PageDown" => "PgDn".to_owned(),
        other => {
            let lower = other.to_ascii_lowercase();
            if let Some(digit) = lower.strip_prefix("num") {
                if digit.len() == 1 && digit.chars().all(|ch| ch.is_ascii_digit()) {
                    return format!("Num {digit}");
                }
                let symbol = match digit {
                    "add" => Some("+"),
                    "sub" => Some("-"),
                    "mult" => Some("*"),
                    "div" => Some("/"),
                    "dec" => Some("."),
                    _ => None,
                };
                if let Some(symbol) = symbol {
                    return format!("Num {symbol}");
                }
            }
            if other.chars().count() == 1 {
                other.to_ascii_uppercase()
            } else {
                other.to_owned()
            }
        }
    }
}

/// Port of `keyboardEventToAccelerator` from the legacy global shortcuts util.
pub fn keyboard_event_to_accelerator(
    code: &str,
    key: &str,
    ctrl_or_meta: bool,
    alt: bool,
    shift: bool,
) -> Option<String> {
    let key_token = accelerator_key_from_event(code, key)?;
    let mut modifiers = Vec::new();
    if ctrl_or_meta {
        modifiers.push("CommandOrControl");
    }
    if alt {
        modifiers.push("Alt");
    }
    if shift {
        modifiers.push("Shift");
    }
    let requires_modifier = !is_function_key(&key_token)
        && !key_token.starts_with("Media")
        && !key_token.starts_with("Volume")
        && !key_token.to_ascii_lowercase().starts_with("num");
    if requires_modifier && modifiers.is_empty() {
        return None;
    }
    modifiers.push(&key_token);
    Some(modifiers.join("+"))
}

fn is_function_key(token: &str) -> bool {
    let Some(rest) = token.strip_prefix('F') else {
        return false;
    };
    !rest.is_empty() && rest.len() <= 2 && rest.chars().all(|ch| ch.is_ascii_digit())
}

fn accelerator_key_from_event(code: &str, key: &str) -> Option<String> {
    const MODIFIER_KEYS: [&str; 5] = ["Meta", "Shift", "Control", "Alt", "AltGraph"];
    if MODIFIER_KEYS.contains(&key) {
        return None;
    }
    if let Some(letter) = code.strip_prefix("Key")
        && letter.len() == 1
        && letter.chars().all(|ch| ch.is_ascii_uppercase())
    {
        return Some(letter.to_owned());
    }
    if let Some(digit) = code.strip_prefix("Digit")
        && digit.len() == 1
        && digit.chars().all(|ch| ch.is_ascii_digit())
    {
        return Some(digit.to_owned());
    }
    if is_function_key(code) {
        return Some(code.to_owned());
    }
    if let Some(digit) = code.strip_prefix("Numpad")
        && digit.len() == 1
        && digit.chars().all(|ch| ch.is_ascii_digit())
    {
        return Some(format!("num{digit}"));
    }
    let mapped = match code {
        "NumpadDecimal" => Some("numdec"),
        "NumpadAdd" => Some("numadd"),
        "NumpadSubtract" => Some("numsub"),
        "NumpadMultiply" => Some("nummult"),
        "NumpadDivide" => Some("numdiv"),
        _ => None,
    };
    if let Some(mapped) = mapped {
        return Some(mapped.to_owned());
    }
    let table = |value: &str| -> Option<&'static str> {
        match value {
            "Space" => Some("Space"),
            "Tab" => Some("Tab"),
            "Enter" => Some("Enter"),
            "NumpadEnter" => Some("Enter"),
            "Escape" => Some("Escape"),
            "Backspace" => Some("Backspace"),
            "Delete" => Some("Delete"),
            "Insert" => Some("Insert"),
            "Home" => Some("Home"),
            "End" => Some("End"),
            "PageUp" => Some("PageUp"),
            "PageDown" => Some("PageDown"),
            "ArrowUp" => Some("Up"),
            "ArrowDown" => Some("Down"),
            "ArrowLeft" => Some("Left"),
            "ArrowRight" => Some("Right"),
            "MediaPlayPause" => Some("MediaPlayPause"),
            "MediaTrackPrevious" => Some("MediaPreviousTrack"),
            "MediaTrackNext" => Some("MediaNextTrack"),
            "MediaStop" => Some("MediaStop"),
            "AudioVolumeUp" => Some("VolumeUp"),
            "AudioVolumeDown" => Some("VolumeDown"),
            "AudioVolumeMute" => Some("VolumeMute"),
            _ => None,
        }
    };
    table(code).or_else(|| table(key)).map(str::to_owned)
}

/// Map an Electron accelerator to a `global-hotkey` parser string, or `None`
/// when the accelerator uses a token the native hotkey parser cannot express.
pub fn electron_accelerator_to_hotkey(
    accelerator: &str,
    platform: DesktopPlatform,
) -> Option<String> {
    let trimmed = accelerator.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(media) = media_key_name(trimmed) {
        return Some(media.to_owned());
    }
    let mut modifiers = Vec::new();
    let mut key = None;
    for token in trimmed.split('+').map(str::trim) {
        if token.is_empty() {
            return None;
        }
        match token {
            "CommandOrControl" | "CmdOrCtrl" => modifiers.push(if platform.is_mac() {
                "super".to_owned()
            } else {
                "control".to_owned()
            }),
            "Command" | "Cmd" => modifiers.push("super".to_owned()),
            "Control" | "Ctrl" => modifiers.push("control".to_owned()),
            "Alt" | "Option" => modifiers.push("alt".to_owned()),
            "Shift" => modifiers.push("shift".to_owned()),
            "Super" | "Meta" => modifiers.push("super".to_owned()),
            other => {
                if key.is_some() {
                    return None;
                }
                key = Some(hotkey_code_name(other)?);
            }
        }
    }
    let key = key?;
    let mut parts = modifiers;
    parts.push(key);
    Some(parts.join("+"))
}

fn media_key_name(accelerator: &str) -> Option<&'static str> {
    match accelerator {
        "MediaPlayPause" => Some("MediaPlayPause"),
        "MediaPreviousTrack" => Some("MediaTrackPrevious"),
        "MediaNextTrack" => Some("MediaTrackNext"),
        "MediaStop" => Some("MediaStop"),
        _ => None,
    }
}

fn hotkey_code_name(key: &str) -> Option<String> {
    if key.len() == 1 && key.chars().all(|ch| ch.is_ascii_alphanumeric()) {
        let upper = key.to_ascii_uppercase();
        return Some(if upper.chars().next()?.is_ascii_digit() {
            format!("Digit{upper}")
        } else {
            format!("Key{upper}")
        });
    }
    if is_function_key(key) {
        return Some(key.to_owned());
    }
    let mapped = match key {
        "Space" => "Space",
        "Tab" => "Tab",
        "Enter" | "Return" => "Enter",
        "Escape" | "Esc" => "Escape",
        "Backspace" => "Backspace",
        "Delete" => "Delete",
        "Insert" => "Insert",
        "Home" => "Home",
        "End" => "End",
        "PageUp" => "PageUp",
        "PageDown" => "PageDown",
        "Up" | "ArrowUp" => "ArrowUp",
        "Down" | "ArrowDown" => "ArrowDown",
        "Left" | "ArrowLeft" => "ArrowLeft",
        "Right" | "ArrowRight" => "ArrowRight",
        "VolumeUp" | "AudioVolumeUp" => "AudioVolumeUp",
        "VolumeDown" | "AudioVolumeDown" => "AudioVolumeDown",
        "VolumeMute" | "AudioVolumeMute" => "AudioVolumeMute",
        _ => {
            let lower = key.to_ascii_lowercase();
            let numpad_digit = lower
                .strip_prefix("num")
                .filter(|digit| digit.len() == 1 && digit.chars().all(|ch| ch.is_ascii_digit()))
                .map(|digit| format!("Numpad{digit}"));
            if numpad_digit.is_some() {
                return numpad_digit;
            }
            return match lower.as_str() {
                "numadd" => Some("NumpadAdd".to_owned()),
                "numsub" => Some("NumpadSubtract".to_owned()),
                "nummult" => Some("NumpadMultiply".to_owned()),
                "numdiv" => Some("NumpadDivide".to_owned()),
                "numdec" => Some("NumpadDecimal".to_owned()),
                _ => None,
            };
        }
    };
    Some(mapped.to_owned())
}

/// Tray menu identifiers used by the Dioxus shell.
pub const TRAY_ID_SHOW: &str = "sollin.tray.show";
pub const TRAY_ID_PLAY_PAUSE: &str = "sollin.tray.play-pause";
pub const TRAY_ID_PREVIOUS: &str = "sollin.tray.previous";
pub const TRAY_ID_NEXT: &str = "sollin.tray.next";
pub const TRAY_ID_QUIT: &str = "sollin.tray.quit";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TrayMenuItem {
    pub id: &'static str,
    pub label: &'static str,
}

pub fn tray_menu_items(is_playing: bool, _has_song: bool) -> Vec<TrayMenuItem> {
    vec![
        TrayMenuItem {
            id: TRAY_ID_PLAY_PAUSE,
            label: if is_playing { "暂停" } else { "播放" },
        },
        TrayMenuItem {
            id: TRAY_ID_PREVIOUS,
            label: "上一首",
        },
        TrayMenuItem {
            id: TRAY_ID_NEXT,
            label: "下一首",
        },
        TrayMenuItem {
            id: TRAY_ID_SHOW,
            label: "显示主窗口",
        },
        TrayMenuItem {
            id: TRAY_ID_QUIT,
            label: "退出",
        },
    ]
}

/// A capability that is unavailable on the current host.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CapabilityUnavailable {
    Unsupported,
    Cancelled,
}

impl std::fmt::Display for CapabilityUnavailable {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported => formatter.write_str("当前环境不支持该桌面能力"),
            Self::Cancelled => formatter.write_str("操作已取消"),
        }
    }
}

/// Cross-platform directory picker used by local music and download
/// preferences.  Returns `Ok(None)` when the user cancels.
pub trait DirectoryPicker {
    fn pick_directories(
        &self,
        initial_directory: Option<&str>,
    ) -> Result<Option<Vec<String>>, CapabilityUnavailable>;
    fn pick_directory(
        &self,
        initial_directory: Option<&str>,
    ) -> Result<Option<String>, CapabilityUnavailable>;
    fn pick_file(
        &self,
        initial_directory: Option<&str>,
        filter_name: Option<&str>,
        extensions: &[&str],
    ) -> Result<Option<String>, CapabilityUnavailable>;
    fn save_file(
        &self,
        initial_directory: Option<&str>,
        default_name: Option<&str>,
    ) -> Result<Option<String>, CapabilityUnavailable>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct UnsupportedDirectoryPicker;

impl DirectoryPicker for UnsupportedDirectoryPicker {
    fn pick_directories(
        &self,
        _initial_directory: Option<&str>,
    ) -> Result<Option<Vec<String>>, CapabilityUnavailable> {
        Err(CapabilityUnavailable::Unsupported)
    }

    fn pick_directory(
        &self,
        _initial_directory: Option<&str>,
    ) -> Result<Option<String>, CapabilityUnavailable> {
        Err(CapabilityUnavailable::Unsupported)
    }

    fn pick_file(
        &self,
        _initial_directory: Option<&str>,
        _filter_name: Option<&str>,
        _extensions: &[&str],
    ) -> Result<Option<String>, CapabilityUnavailable> {
        Err(CapabilityUnavailable::Unsupported)
    }

    fn save_file(
        &self,
        _initial_directory: Option<&str>,
        _default_name: Option<&str>,
    ) -> Result<Option<String>, CapabilityUnavailable> {
        Err(CapabilityUnavailable::Unsupported)
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeDirectoryPicker;

#[cfg(not(target_arch = "wasm32"))]
impl DirectoryPicker for NativeDirectoryPicker {
    fn pick_directories(
        &self,
        initial_directory: Option<&str>,
    ) -> Result<Option<Vec<String>>, CapabilityUnavailable> {
        let mut dialog = rfd::FileDialog::new();
        if let Some(directory) = initial_directory {
            dialog = dialog.set_directory(directory);
        }
        Ok(dialog.pick_folders().map(|folders| {
            folders
                .into_iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect()
        }))
    }

    fn pick_directory(
        &self,
        initial_directory: Option<&str>,
    ) -> Result<Option<String>, CapabilityUnavailable> {
        let mut dialog = rfd::FileDialog::new();
        if let Some(directory) = initial_directory {
            dialog = dialog.set_directory(directory);
        }
        Ok(dialog
            .pick_folder()
            .map(|path| path.to_string_lossy().into_owned()))
    }

    fn pick_file(
        &self,
        initial_directory: Option<&str>,
        filter_name: Option<&str>,
        extensions: &[&str],
    ) -> Result<Option<String>, CapabilityUnavailable> {
        let mut dialog = rfd::FileDialog::new();
        if let Some(directory) = initial_directory {
            dialog = dialog.set_directory(directory);
        }
        if !extensions.is_empty() {
            dialog = dialog.add_filter(filter_name.unwrap_or("文件"), extensions);
        }
        Ok(dialog
            .pick_file()
            .map(|path| path.to_string_lossy().into_owned()))
    }

    fn save_file(
        &self,
        initial_directory: Option<&str>,
        default_name: Option<&str>,
    ) -> Result<Option<String>, CapabilityUnavailable> {
        let mut dialog = rfd::FileDialog::new();
        if let Some(directory) = initial_directory {
            dialog = dialog.set_directory(directory);
        }
        if let Some(name) = default_name {
            dialog = dialog.set_file_name(name);
        }
        Ok(dialog
            .save_file()
            .map(|path| path.to_string_lossy().into_owned()))
    }
}

/// Native adapter for `WindowCommand`.  This is compiled only with the desktop
/// feature and is driven from the Dioxus shell; the logic above stays
/// independent so the web build and unit tests do not need a window.
#[cfg(all(feature = "desktop", not(target_arch = "wasm32")))]
pub mod native {
    use dioxus::desktop::{DesktopContext, WindowCloseBehaviour};

    use super::{CloseDecision, DesktopPlatform, WindowCommand, clamp_window_opacity};

    /// Apply a window command through the Dioxus desktop handle.  Returns
    /// `false` when the underlying window toolkit cannot honour the command
    /// (for example opacity on platforms without window opacity support).
    pub fn apply_window_command(window: &DesktopContext, command: &WindowCommand) -> bool {
        match command {
            WindowCommand::Minimize => window.set_minimized(true),
            WindowCommand::ToggleMaximize => window.toggle_maximized(),
            WindowCommand::SetMaximized(maximized) => window.set_maximized(*maximized),
            WindowCommand::SetVisible(visible) => {
                window.set_visible(*visible);
                if *visible {
                    window.set_focus();
                }
            }
            WindowCommand::SetAlwaysOnTop(enabled) => window.set_always_on_top(*enabled),
            WindowCommand::SetOpacity(opacity) => {
                // tao has no portable set_opacity; validate and report unsupported.
                let _ = clamp_window_opacity(*opacity);
                return false;
            }
            WindowCommand::SetMiniMode(_) | WindowCommand::HideToTray => return false,
            WindowCommand::SetFullscreen(fullscreen) => window.set_fullscreen(*fullscreen),
            WindowCommand::SetResizable(resizable) => window.set_resizable(*resizable),
            WindowCommand::SetSize(width, height) => {
                window.set_inner_size(dioxus::desktop::LogicalSize::new(*width, *height))
            }
            WindowCommand::SetPosition(x, y) => {
                window.set_outer_position(dioxus::desktop::LogicalPosition::new(*x, *y))
            }
            WindowCommand::SetTitle(title) => window.set_title(title),
            WindowCommand::Quit => {
                window.close();
                return true;
            }
        }
        true
    }

    pub fn apply_close_decision(
        window: &DesktopContext,
        decision: CloseDecision,
    ) -> super::CloseDecisionOutcome {
        match decision {
            CloseDecision::HideToBackground => {
                window.set_close_behavior(WindowCloseBehaviour::WindowHides);
                window.set_visible(false);
                super::CloseDecisionOutcome::Applied
            }
            CloseDecision::ShowDialog => super::CloseDecisionOutcome::Unsupported,
            CloseDecision::Quit => {
                window.set_close_behavior(WindowCloseBehaviour::WindowCloses);
                window.close();
                super::CloseDecisionOutcome::Applied
            }
        }
    }

    pub fn platform() -> DesktopPlatform {
        DesktopPlatform::current()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_state_round_trips_and_clamps_opacity() {
        let state = PersistedWindowState {
            bounds: Some(WindowBounds::new(10.0, 20.0, 1400.0, 900.0)),
            is_maximized: true,
            main_window_always_on_top: true,
            mini_bounds: Some(WindowBounds::new(
                30.0,
                40.0,
                MINI_WINDOW_WIDTH,
                MINI_WINDOW_HEIGHT,
            )),
            main_window_opacity: 5.0,
        };
        let document = state.to_document();
        let restored = PersistedWindowState::from_document(Some(&document));
        assert_eq!(restored.bounds, state.bounds);
        assert!(restored.is_maximized);
        assert!(restored.main_window_always_on_top);
        assert_eq!(restored.mini_bounds, state.mini_bounds);
        assert_eq!(restored.main_window_opacity, 1.0);
        assert_eq!(clamp_window_opacity(0.1), MIN_WINDOW_OPACITY);
        assert_eq!(clamp_window_opacity(f64::NAN), 1.0);

        let legacy_envelope = json!({"data": {"data": {"bounds": {"x": 1, "y": 2, "width": 800, "height": 600}, "mainWindowAlwaysOnTop": true, "mainWindowOpacity": 0.5}}});
        let restored = PersistedWindowState::from_document(Some(&legacy_envelope));
        assert_eq!(
            restored.bounds,
            Some(WindowBounds::new(1.0, 2.0, 800.0, 600.0))
        );
        assert!(restored.main_window_always_on_top);
        assert_eq!(restored.main_window_opacity, 0.5);

        let electron_document = json!({
            "bounds": {"x": 4.0, "y": 8.0, "width": 1400.0, "height": 900.0},
            "isMaximized": true,
            "alwaysOnTop": true,
            "miniBounds": {"x": 120.0, "y": 210.0, "width": 360.0, "height": 118.0},
            "opacity": 0.7
        });
        let restored = PersistedWindowState::from_document(Some(&electron_document));
        assert!(restored.main_window_always_on_top);
        assert_eq!(restored.main_window_opacity, 0.7);
        assert_eq!(
            restored.mini_bounds,
            Some(WindowBounds::new(120.0, 210.0, 360.0, 118.0))
        );
        assert_eq!(restored.to_document(), electron_document);
    }

    #[test]
    fn close_decisions_follow_legacy_platform_rules() {
        assert_eq!(
            decide_close(
                DesktopPlatform::Windows,
                CloseBehavior::Ask,
                CloseSource::Os
            ),
            CloseDecision::Quit
        );
        assert_eq!(
            decide_close(
                DesktopPlatform::Macos,
                CloseBehavior::Background,
                CloseSource::Os
            ),
            CloseDecision::ShowDialog
        );
        assert_eq!(
            decide_close(
                DesktopPlatform::Linux,
                CloseBehavior::Background,
                CloseSource::Os
            ),
            CloseDecision::HideToBackground
        );
        for platform in [
            DesktopPlatform::Windows,
            DesktopPlatform::Macos,
            DesktopPlatform::Linux,
        ] {
            assert_eq!(
                decide_close(platform, CloseBehavior::Ask, CloseSource::TitleBar),
                CloseDecision::ShowDialog
            );
            assert_eq!(
                decide_close(platform, CloseBehavior::Background, CloseSource::TitleBar),
                CloseDecision::HideToBackground
            );
            assert_eq!(
                decide_close(platform, CloseBehavior::Quit, CloseSource::TitleBar),
                CloseDecision::Quit
            );
        }
    }

    #[test]
    fn mini_mode_centers_and_restores_previous_bounds_and_maximized() {
        let mut state = MiniModeState::default();
        let current = WindowBounds::new(100.0, 100.0, 1200.0, 800.0);
        let work_area = WindowBounds::new(0.0, 0.0, 1920.0, 1080.0);
        let transition = state
            .set_enabled(true, current, work_area, true, 0.9)
            .unwrap();
        assert!(transition.enabled);
        assert_eq!(
            transition.bounds,
            WindowBounds::new(
                100.0 + (1200.0 - 360.0) / 2.0,
                100.0 + (800.0 - 118.0) / 2.0,
                360.0,
                118.0
            )
        );
        assert!(!transition.resizable);
        assert_eq!(transition.opacity, 0.9);
        assert!(
            state
                .set_enabled(true, current, work_area, true, 0.9)
                .is_none()
        );

        let moved = WindowBounds::new(20.0, 30.0, 360.0, 118.0);
        state.record_mini_bounds(moved);
        state
            .set_enabled(false, moved, work_area, false, 0.9)
            .unwrap();
        let second = state
            .set_enabled(true, current, work_area, true, 1.0)
            .unwrap();
        assert_eq!(second.bounds, moved);

        let restore = state
            .set_enabled(false, moved, work_area, true, 1.0)
            .unwrap();
        assert_eq!(restore.bounds, current);
        assert!(restore.resizable);
        assert_eq!(restore.opacity, 1.0);
        assert!(restore.maximize_after);
    }

    #[test]
    fn bounds_clamp_inside_work_area() {
        let work_area = WindowBounds::new(0.0, 0.0, 1920.0, 1080.0);
        let clamped = WindowBounds::new(-100.0, 2000.0, 200.0, 100.0).clamp_to(work_area);
        assert_eq!(clamped.x, 0.0);
        assert_eq!(clamped.y, 980.0);
    }

    #[test]
    fn global_shortcut_config_normalizes_like_legacy() {
        let defaults = GlobalShortcutConfig::default();
        assert_eq!(defaults.play_pause.as_deref(), Some("MediaPlayPause"));
        let restored = GlobalShortcutConfig::from_document(Some(&json!({
            "playPause": "  CommandOrControl+Shift+P ",
            "previous": null,
            "next": 42
        })));
        assert_eq!(
            restored.play_pause.as_deref(),
            Some("CommandOrControl+Shift+P")
        );
        assert_eq!(restored.previous, None);
        assert_eq!(restored.next.as_deref(), Some("MediaNextTrack"));
        let blank = GlobalShortcutConfig::from_document(Some(&json!({"playPause": "  "})));
        assert_eq!(blank.play_pause, None);
    }

    #[test]
    fn global_shortcut_display_and_keyboard_mapping_match_legacy() {
        assert_eq!(
            format_global_shortcut(None, DesktopPlatform::Linux),
            "未设置"
        );
        assert_eq!(
            format_global_shortcut(Some("MediaPlayPause"), DesktopPlatform::Linux),
            "系统播放 / 暂停键"
        );
        assert_eq!(
            format_global_shortcut(Some("CommandOrControl+Shift+P"), DesktopPlatform::Macos),
            "Cmd + Shift + P"
        );
        assert_eq!(
            format_global_shortcut(Some("CommandOrControl+Alt+numadd"), DesktopPlatform::Linux),
            "Ctrl + Alt + Num +"
        );
        assert_eq!(
            keyboard_event_to_accelerator("KeyP", "p", true, false, true),
            Some("CommandOrControl+Shift+P".to_owned())
        );
        assert_eq!(
            keyboard_event_to_accelerator("KeyP", "p", false, false, false),
            None
        );
        assert_eq!(
            keyboard_event_to_accelerator("MediaPlayPause", "MediaPlayPause", false, false, false),
            Some("MediaPlayPause".to_owned())
        );
        assert_eq!(
            keyboard_event_to_accelerator("Shift", "Shift", false, false, false),
            None
        );
    }

    #[test]
    fn electron_accelerators_map_to_native_hotkey_strings() {
        assert_eq!(
            electron_accelerator_to_hotkey("MediaPlayPause", DesktopPlatform::Linux),
            Some("MediaPlayPause".to_owned())
        );
        assert_eq!(
            electron_accelerator_to_hotkey("MediaPreviousTrack", DesktopPlatform::Linux),
            Some("MediaTrackPrevious".to_owned())
        );
        assert_eq!(
            electron_accelerator_to_hotkey("CommandOrControl+Shift+P", DesktopPlatform::Linux),
            Some("control+shift+KeyP".to_owned())
        );
        assert_eq!(
            electron_accelerator_to_hotkey("CommandOrControl+Shift+P", DesktopPlatform::Macos),
            Some("super+shift+KeyP".to_owned())
        );
        assert_eq!(
            electron_accelerator_to_hotkey("Alt+F5", DesktopPlatform::Windows),
            Some("alt+F5".to_owned())
        );
        assert_eq!(
            electron_accelerator_to_hotkey("Command+P", DesktopPlatform::Windows),
            Some("super+KeyP".to_owned())
        );
        assert_eq!(
            electron_accelerator_to_hotkey("CommandOrControl+P", DesktopPlatform::Windows),
            Some("control+KeyP".to_owned())
        );
        assert_eq!(
            electron_accelerator_to_hotkey("CommandOrControl+P", DesktopPlatform::Macos),
            Some("super+KeyP".to_owned())
        );
        assert_eq!(
            electron_accelerator_to_hotkey("Ctrl+numadd", DesktopPlatform::Linux),
            Some("control+NumpadAdd".to_owned())
        );
        assert_eq!(
            electron_accelerator_to_hotkey("Unknown+Bogus", DesktopPlatform::Linux),
            None
        );
        assert_eq!(
            electron_accelerator_to_hotkey("", DesktopPlatform::Linux),
            None
        );
    }

    #[test]
    fn tray_menu_reflects_playback_state() {
        let paused = tray_menu_items(false, true);
        let play_pause = paused
            .iter()
            .find(|item| item.id == TRAY_ID_PLAY_PAUSE)
            .unwrap();
        assert_eq!(play_pause.label, "播放");
        let playing = tray_menu_items(true, true);
        assert_eq!(
            playing
                .iter()
                .find(|item| item.id == TRAY_ID_PLAY_PAUSE)
                .unwrap()
                .label,
            "暂停"
        );
        assert!(playing.iter().any(|item| item.id == TRAY_ID_QUIT));
    }

    #[test]
    fn capability_sets_distinguish_desktop_and_web() {
        let desktop = SystemCapabilities::desktop();
        assert!(!desktop.tray && !desktop.global_shortcuts && desktop.local_music_scan);
        assert!(desktop.desktop_lyrics);
        let web = SystemCapabilities::web();
        assert!(!web.tray && !web.global_shortcuts && !web.local_music_scan);
        assert!(!web.media_session);
        assert_eq!(
            UnsupportedDirectoryPicker.pick_directory(None),
            Err(CapabilityUnavailable::Unsupported)
        );
        assert_eq!(
            CapabilityUnavailable::Unsupported.to_string(),
            "当前环境不支持该桌面能力"
        );
    }
}
