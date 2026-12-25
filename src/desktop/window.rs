//! Window state restoration and desktop command adapter.

use super::{
    CapabilityUnavailable, MiniModeState, PersistedWindowState, WindowBounds, WindowCommand,
    clamp_window_opacity,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WindowCommandOutcome {
    Applied,
    AppliedWithoutOpacity,
    Unsupported,
}

#[derive(Debug)]
pub enum WindowHostError {
    Native(String),
}

impl std::fmt::Display for WindowHostError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Native(error) => formatter.write_str(error),
        }
    }
}

impl std::error::Error for WindowHostError {}

#[derive(Default)]
pub struct WindowStateController {
    mini_mode: MiniModeState,
}

impl WindowStateController {
    pub fn mini_mode(&self) -> &MiniModeState {
        &self.mini_mode
    }

    #[cfg(all(feature = "desktop", not(target_arch = "wasm32")))]
    pub fn apply(
        &mut self,
        window: &dioxus::desktop::DesktopContext,
        command: &WindowCommand,
        opacity: f64,
    ) -> Result<WindowCommandOutcome, WindowHostError> {
        use dioxus::desktop::{LogicalPosition, LogicalSize};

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
            WindowCommand::SetAlwaysOnTop(enabled) => set_always_on_top(window, *enabled),
            WindowCommand::SetOpacity(_value) => {
                return Ok(WindowCommandOutcome::Unsupported);
            }
            WindowCommand::SetMiniMode(enabled) => {
                let current = current_bounds(window)?;
                let display_bounds = current_display_bounds(window)?;
                let transition = self.mini_mode.set_enabled(
                    *enabled,
                    current,
                    display_bounds,
                    window.is_maximized(),
                    opacity,
                );
                let Some(transition) = transition else {
                    return Ok(WindowCommandOutcome::Applied);
                };
                window.set_maximized(false);
                window.set_inner_size(LogicalSize::new(
                    transition.bounds.width,
                    transition.bounds.height,
                ));
                window.set_outer_position(LogicalPosition::new(
                    transition.bounds.x,
                    transition.bounds.y,
                ));
                window.set_resizable(transition.resizable);
                if transition.maximize_after {
                    window.set_maximized(true);
                }
                if transition.opacity < 1.0 {
                    return Ok(WindowCommandOutcome::AppliedWithoutOpacity);
                }
            }
            WindowCommand::SetFullscreen(fullscreen) => window.set_fullscreen(*fullscreen),
            WindowCommand::SetResizable(resizable) => window.set_resizable(*resizable),
            WindowCommand::SetSize(width, height) => {
                window.set_inner_size(LogicalSize::new(*width, *height))
            }
            WindowCommand::SetPosition(x, y) => {
                window.set_outer_position(LogicalPosition::new(*x, *y))
            }
            WindowCommand::SetTitle(title) => window.set_title(title),
            WindowCommand::HideToTray => return Ok(WindowCommandOutcome::Unsupported),
            WindowCommand::Quit => {
                window.close();
                return Ok(WindowCommandOutcome::Applied);
            }
        }
        Ok(WindowCommandOutcome::Applied)
    }

    #[cfg(all(feature = "desktop", not(target_arch = "wasm32")))]
    pub fn restore(
        &mut self,
        window: &dioxus::desktop::DesktopContext,
        state: PersistedWindowState,
    ) -> Result<WindowCommandOutcome, WindowHostError> {
        use dioxus::desktop::{LogicalPosition, LogicalSize};

        if let Some(bounds) = state.bounds {
            let bounds = bounds.clamp_to(current_display_bounds(window)?);
            window.set_inner_size(LogicalSize::new(bounds.width, bounds.height));
            window.set_outer_position(LogicalPosition::new(bounds.x, bounds.y));
        }
        self.mini_mode.mini_bounds = state.mini_bounds;
        set_always_on_top(window, state.main_window_always_on_top);
        window.set_maximized(state.is_maximized);
        if state.main_window_opacity < 1.0 {
            return Ok(WindowCommandOutcome::AppliedWithoutOpacity);
        }
        Ok(WindowCommandOutcome::Applied)
    }

    #[cfg(all(feature = "desktop", not(target_arch = "wasm32")))]
    pub fn capture(
        &mut self,
        window: &dioxus::desktop::DesktopContext,
        always_on_top: bool,
        opacity: f64,
    ) -> Result<PersistedWindowState, WindowHostError> {
        let bounds = current_bounds(window)?;
        if self.mini_mode.enabled {
            self.mini_mode.record_mini_bounds(bounds);
        }
        Ok(PersistedWindowState {
            bounds: if self.mini_mode.enabled {
                self.mini_mode.pre_mini_bounds.or(Some(bounds))
            } else {
                Some(bounds)
            },
            is_maximized: if self.mini_mode.enabled {
                self.mini_mode.pre_mini_was_maximized
            } else {
                window.is_maximized()
            },
            main_window_always_on_top: always_on_top,
            mini_bounds: self.mini_mode.mini_bounds,
            main_window_opacity: clamp_window_opacity(opacity),
        })
    }
}

#[cfg(all(feature = "desktop", not(target_arch = "wasm32")))]
pub fn main_window_config(state: &PersistedWindowState) -> dioxus::desktop::Config {
    use super::{
        DEFAULT_MIN_WINDOW_HEIGHT, DEFAULT_MIN_WINDOW_WIDTH, DEFAULT_WINDOW_HEIGHT,
        DEFAULT_WINDOW_WIDTH,
    };
    use dioxus::desktop::{Config, LogicalPosition, LogicalSize, WindowBuilder};

    let bounds = state.bounds.unwrap_or(WindowBounds::new(
        0.0,
        0.0,
        DEFAULT_WINDOW_WIDTH,
        DEFAULT_WINDOW_HEIGHT,
    ));
    let mut builder = WindowBuilder::new()
        .with_title("Lilt")
        .with_inner_size(LogicalSize::new(bounds.width, bounds.height))
        .with_min_inner_size(LogicalSize::new(
            DEFAULT_MIN_WINDOW_WIDTH,
            DEFAULT_MIN_WINDOW_HEIGHT,
        ))
        .with_always_on_top(state.main_window_always_on_top)
        .with_maximized(state.is_maximized);
    if state.bounds.is_some() {
        builder = builder.with_position(LogicalPosition::new(bounds.x, bounds.y));
    }
    Config::new().with_window(builder)
}

#[cfg(all(feature = "desktop", not(target_arch = "wasm32")))]
fn current_bounds(
    window: &dioxus::desktop::DesktopContext,
) -> Result<WindowBounds, WindowHostError> {
    let position = window
        .outer_position()
        .map_err(|error| WindowHostError::Native(error.to_string()))?;
    let scale = window.scale_factor();
    let size = window.inner_size();
    Ok(WindowBounds::new(
        f64::from(position.x) / scale,
        f64::from(position.y) / scale,
        f64::from(size.width) / scale,
        f64::from(size.height) / scale,
    ))
}

#[cfg(all(feature = "desktop", not(target_arch = "wasm32")))]
fn current_display_bounds(
    window: &dioxus::desktop::DesktopContext,
) -> Result<WindowBounds, WindowHostError> {
    let monitor = window
        .current_monitor()
        .ok_or_else(|| WindowHostError::Native("当前窗口没有关联显示器".to_owned()))?;
    let position = monitor.position();
    let size = monitor.size();
    let scale = monitor.scale_factor();
    Ok(WindowBounds::new(
        f64::from(position.x) / scale,
        f64::from(position.y) / scale,
        f64::from(size.width) / scale,
        f64::from(size.height) / scale,
    ))
}

#[cfg(all(feature = "desktop", not(target_arch = "wasm32")))]
fn set_always_on_top(window: &dioxus::desktop::DesktopContext, enabled: bool) {
    window.set_always_on_top(enabled);
    #[cfg(target_os = "macos")]
    window.set_visible_on_all_workspaces(enabled);
}

#[derive(Clone, Copy, Debug, Default)]
pub struct UnsupportedWindowHost;

impl UnsupportedWindowHost {
    pub fn apply(
        &self,
        _command: &WindowCommand,
    ) -> Result<WindowCommandOutcome, CapabilityUnavailable> {
        Err(CapabilityUnavailable::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsupported_host_never_reports_window_command_success() {
        assert_eq!(
            UnsupportedWindowHost.apply(&WindowCommand::Minimize),
            Err(CapabilityUnavailable::Unsupported)
        );
    }

    #[test]
    fn mini_mode_restores_previous_normal_bounds_after_user_moves_the_mini_window() {
        let mut controller = WindowStateController::default();
        let original = WindowBounds::new(100.0, 80.0, 1300.0, 820.0);
        let display = WindowBounds::new(0.0, 0.0, 1920.0, 1080.0);
        let mini = controller
            .mini_mode
            .set_enabled(true, original, display, true, 0.9)
            .unwrap();
        assert_eq!(mini.bounds.width, super::super::MINI_WINDOW_WIDTH);
        assert_eq!(mini.bounds.height, super::super::MINI_WINDOW_HEIGHT);
        assert!(!mini.resizable);
        let restored = controller
            .mini_mode
            .set_enabled(false, mini.bounds, display, false, 0.9)
            .unwrap();
        assert_eq!(restored.bounds, original);
        assert!(restored.maximize_after);
        assert!(restored.resizable);
    }
}
