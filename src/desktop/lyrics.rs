//! Desktop lyrics state and backend contract. Desktop rendering uses a second
//! Dioxus webview on the already-running application event loop.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::WindowBounds;

pub const DEFAULT_LYRICS_WIDTH: f64 = 760.0;
pub const DEFAULT_LYRICS_HEIGHT: f64 = 220.0;
pub const LYRICS_STATE_DOCUMENT: &str = "desktop-lyrics";

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LyricsBackendStatus {
    Available,
    Unsupported,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopLyricsState {
    pub bounds: Option<WindowBounds>,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub menu_bar_enabled: bool,
    #[serde(default = "default_always_on_top")]
    pub always_on_top: bool,
    #[serde(default)]
    pub locked: bool,
}

fn default_always_on_top() -> bool {
    true
}

impl Default for DesktopLyricsState {
    fn default() -> Self {
        Self {
            bounds: None,
            enabled: false,
            menu_bar_enabled: false,
            always_on_top: true,
            locked: false,
        }
    }
}

impl DesktopLyricsState {
    pub fn from_document(value: Option<&Value>) -> Result<Self, serde_json::Error> {
        let Some(value) = value else {
            return Ok(Self::default());
        };
        let value = value
            .get("data")
            .and_then(|data| data.get("data"))
            .unwrap_or(value);
        serde_json::from_value(value.clone())
    }

    pub fn to_document(&self) -> Result<Value, serde_json::Error> {
        serde_json::to_value(self)
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopLyricsPayload {
    pub song: Option<DesktopLyricsSong>,
    pub lyric_data: Option<DesktopLyricData>,
    pub lyrics: Option<String>,
    pub current_time: f64,
    pub is_playing: bool,
}

impl Default for DesktopLyricsPayload {
    fn default() -> Self {
        Self {
            song: None,
            lyric_data: None,
            lyrics: None,
            current_time: 0.0,
            is_playing: false,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopLyricsSong {
    pub id: String,
    pub name: String,
    pub artist: String,
    pub album: Option<String>,
    pub platform: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopLyricData {
    pub lyric: String,
    pub tlyric: Option<String>,
    pub rlyric: Option<String>,
    pub lxlyric: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LyricsWindowCommand {
    Toggle,
    SetVisible(bool),
    SetLocked(bool),
    SetInteractive(bool),
    SetIgnoreMouse(bool),
    SetAlwaysOnTop(bool),
    SetMenuBarEnabled(bool),
    SetHasShadow(bool),
    SetPosition(f64, f64),
    SetSize(f64, f64),
}

pub trait DesktopLyricsBackend {
    fn status(&self) -> LyricsBackendStatus;
    fn state(&self) -> &DesktopLyricsState;
    fn apply(&mut self, command: LyricsWindowCommand) -> Result<(), LyricsBackendError>;
    fn update(&mut self, payload: DesktopLyricsPayload) -> Result<(), LyricsBackendError>;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LyricsBackendError {
    Unsupported,
    WindowUnavailable,
    Native(String),
}

impl std::fmt::Display for LyricsBackendError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported => formatter.write_str("当前环境不支持桌面歌词"),
            Self::WindowUnavailable => formatter.write_str("桌面歌词窗口尚未创建"),
            Self::Native(error) => formatter.write_str(error),
        }
    }
}

impl std::error::Error for LyricsBackendError {}

#[derive(Clone, Copy, Debug, Default)]
pub struct UnsupportedLyricsBackend;

impl DesktopLyricsBackend for UnsupportedLyricsBackend {
    fn status(&self) -> LyricsBackendStatus {
        LyricsBackendStatus::Unsupported
    }

    fn state(&self) -> &DesktopLyricsState {
        static STATE: DesktopLyricsState = DesktopLyricsState {
            bounds: None,
            enabled: false,
            menu_bar_enabled: false,
            always_on_top: true,
            locked: false,
        };
        &STATE
    }

    fn apply(&mut self, _command: LyricsWindowCommand) -> Result<(), LyricsBackendError> {
        Err(LyricsBackendError::Unsupported)
    }

    fn update(&mut self, _payload: DesktopLyricsPayload) -> Result<(), LyricsBackendError> {
        Err(LyricsBackendError::Unsupported)
    }
}

#[cfg(all(feature = "desktop", not(target_arch = "wasm32")))]
pub mod native {
    use super::{
        DEFAULT_LYRICS_HEIGHT, DEFAULT_LYRICS_WIDTH, DesktopLyricsBackend, DesktopLyricsPayload,
        DesktopLyricsState, LyricsBackendError, LyricsBackendStatus, LyricsWindowCommand,
    };
    use dioxus::desktop::{Config, DesktopContext, WindowBuilder};

    pub struct NativeLyricsBackend {
        window: DesktopContext,
        state: DesktopLyricsState,
    }

    impl NativeLyricsBackend {
        pub fn new(window: DesktopContext, state: DesktopLyricsState) -> Self {
            Self { window, state }
        }

        pub fn window(&self) -> &DesktopContext {
            &self.window
        }
    }

    impl Drop for NativeLyricsBackend {
        fn drop(&mut self) {
            self.window.close();
        }
    }

    impl DesktopLyricsBackend for NativeLyricsBackend {
        fn status(&self) -> LyricsBackendStatus {
            LyricsBackendStatus::Available
        }

        fn state(&self) -> &DesktopLyricsState {
            &self.state
        }

        fn apply(&mut self, command: LyricsWindowCommand) -> Result<(), LyricsBackendError> {
            apply_window_command(&self.window, command)?;
            match command {
                LyricsWindowCommand::Toggle => self.state.enabled = self.window.is_visible(),
                LyricsWindowCommand::SetVisible(visible) => self.state.enabled = visible,
                LyricsWindowCommand::SetLocked(locked) => self.state.locked = locked,
                LyricsWindowCommand::SetAlwaysOnTop(enabled) => {
                    self.state.always_on_top = enabled;
                }
                LyricsWindowCommand::SetMenuBarEnabled(_enabled) => {
                    return Err(LyricsBackendError::Unsupported);
                }
                LyricsWindowCommand::SetPosition(x, y) => {
                    let bounds = self.state.bounds.unwrap_or_else(|| {
                        super::super::WindowBounds::new(
                            x,
                            y,
                            DEFAULT_LYRICS_WIDTH,
                            DEFAULT_LYRICS_HEIGHT,
                        )
                    });
                    self.state.bounds = Some(super::super::WindowBounds::new(
                        x,
                        y,
                        bounds.width,
                        bounds.height,
                    ));
                }
                LyricsWindowCommand::SetSize(width, height) => {
                    let bounds = self.state.bounds.unwrap_or_else(|| {
                        super::super::WindowBounds::new(
                            0.0,
                            0.0,
                            DEFAULT_LYRICS_WIDTH,
                            DEFAULT_LYRICS_HEIGHT,
                        )
                    });
                    self.state.bounds = Some(super::super::WindowBounds::new(
                        bounds.x, bounds.y, width, height,
                    ));
                }
                LyricsWindowCommand::SetInteractive(_)
                | LyricsWindowCommand::SetIgnoreMouse(_)
                | LyricsWindowCommand::SetHasShadow(_) => {}
            }
            Ok(())
        }

        fn update(&mut self, payload: DesktopLyricsPayload) -> Result<(), LyricsBackendError> {
            let payload = serde_json::to_string(&payload)
                .and_then(|payload| serde_json::to_string(&payload))
                .map_err(|error| LyricsBackendError::Native(error.to_string()))?;
            self.window
                .webview
                .evaluate_script(&format!(
                    "window.__sollinDesktopLyricsPayload = JSON.parse({payload}); window.dispatchEvent(new CustomEvent('sollin-desktop-lyrics-state', {{ detail: window.__sollinDesktopLyricsPayload }}));"
                ))
                .map_err(|error| LyricsBackendError::Native(error.to_string()))
        }
    }

    pub fn lyrics_window_config() -> Config {
        Config::new()
            .with_window(
                WindowBuilder::new()
                    .with_title("Lilt Desktop Lyrics")
                    .with_inner_size(dioxus::desktop::LogicalSize::new(
                        DEFAULT_LYRICS_WIDTH,
                        DEFAULT_LYRICS_HEIGHT,
                    ))
                    .with_resizable(true)
                    .with_decorations(false)
                    .with_transparent(true)
                    .with_always_on_top(true)
                    .with_focusable(false)
                    .with_visible_on_all_workspaces(true)
                    .with_visible(false),
            )
            .with_background_color((0, 0, 0, 0))
            .with_exits_when_last_window_closes(false)
    }

    pub fn create_lyrics_window(
        parent: &DesktopContext,
        dom: dioxus::prelude::VirtualDom,
    ) -> dioxus::desktop::PendingDesktopContext {
        parent.new_window(dom, lyrics_window_config())
    }

    pub fn apply_window_command(
        window: &DesktopContext,
        command: super::LyricsWindowCommand,
    ) -> Result<(), super::LyricsBackendError> {
        use dioxus::desktop::LogicalPosition;
        match command {
            super::LyricsWindowCommand::Toggle => window.set_visible(!window.is_visible()),
            super::LyricsWindowCommand::SetVisible(visible) => window.set_visible(visible),
            super::LyricsWindowCommand::SetLocked(locked) => {
                window.set_focusable(!locked);
                window
                    .set_ignore_cursor_events(locked)
                    .map_err(|error| super::LyricsBackendError::Native(error.to_string()))?;
            }
            super::LyricsWindowCommand::SetInteractive(interactive) => {
                window.set_focusable(interactive);
                window
                    .set_ignore_cursor_events(false)
                    .map_err(|error| super::LyricsBackendError::Native(error.to_string()))?;
                window.set_visible(true);
            }
            super::LyricsWindowCommand::SetIgnoreMouse(ignore) => {
                window.set_focusable(!ignore);
                window
                    .set_ignore_cursor_events(ignore)
                    .map_err(|error| super::LyricsBackendError::Native(error.to_string()))?;
            }
            super::LyricsWindowCommand::SetAlwaysOnTop(enabled) => {
                window.set_always_on_top(enabled);
                window.set_visible_on_all_workspaces(enabled);
            }
            super::LyricsWindowCommand::SetMenuBarEnabled(_enabled) => {
                return Err(super::LyricsBackendError::Unsupported);
            }
            super::LyricsWindowCommand::SetHasShadow(_enabled) => {
                // Tao has no portable runtime shadow toggle.
                return Err(super::LyricsBackendError::Unsupported);
            }
            super::LyricsWindowCommand::SetPosition(x, y) => {
                window.set_outer_position(LogicalPosition::new(x, y));
            }
            super::LyricsWindowCommand::SetSize(width, height) => {
                window.set_inner_size(dioxus::desktop::LogicalSize::new(width, height));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn lyrics_state_round_trips_and_defaults_like_legacy() {
        let state = DesktopLyricsState {
            bounds: Some(WindowBounds::new(10.0, 20.0, 760.0, 220.0)),
            enabled: true,
            menu_bar_enabled: true,
            always_on_top: false,
            locked: true,
        };
        let encoded = serde_json::to_value(&state).unwrap();
        assert_eq!(
            DesktopLyricsState::from_document(Some(&encoded)).unwrap(),
            state
        );
        assert_eq!(
            DesktopLyricsState::from_document(Some(&json!({"enabled": true}))).unwrap(),
            DesktopLyricsState {
                enabled: true,
                ..DesktopLyricsState::default()
            }
        );
    }

    #[test]
    fn web_backend_never_reports_native_success() {
        let mut backend = UnsupportedLyricsBackend;
        assert_eq!(backend.status(), LyricsBackendStatus::Unsupported);
        assert_eq!(
            backend.apply(LyricsWindowCommand::Toggle),
            Err(LyricsBackendError::Unsupported)
        );
        assert_eq!(
            backend.update(DesktopLyricsPayload::default()),
            Err(LyricsBackendError::Unsupported)
        );
    }
}
