//! Media surface contract. Tray actions and global shortcuts are distinct
//! from the WebView Media Session and OS-specific Dock or thumbnail buttons.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum MediaSurface {
    TrayMenu,
    GlobalShortcuts,
    WebviewMediaSession,
    WindowsThumbnailButtons,
    MacosDockMenu,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum MediaSurfaceStatus {
    Available,
    Unsupported,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaCapabilities {
    pub tray_menu: MediaSurfaceStatus,
    pub global_shortcuts: MediaSurfaceStatus,
    pub webview_media_session: MediaSurfaceStatus,
    pub windows_thumbnail_buttons: MediaSurfaceStatus,
    pub macos_dock_menu: MediaSurfaceStatus,
}

impl MediaCapabilities {
    pub fn desktop() -> Self {
        Self {
            tray_menu: MediaSurfaceStatus::Available,
            global_shortcuts: MediaSurfaceStatus::Available,
            webview_media_session: MediaSurfaceStatus::Unsupported,
            windows_thumbnail_buttons: MediaSurfaceStatus::Unsupported,
            macos_dock_menu: MediaSurfaceStatus::Unsupported,
        }
    }

    pub fn web() -> Self {
        Self {
            tray_menu: MediaSurfaceStatus::Unsupported,
            global_shortcuts: MediaSurfaceStatus::Unsupported,
            webview_media_session: MediaSurfaceStatus::Unsupported,
            windows_thumbnail_buttons: MediaSurfaceStatus::Unsupported,
            macos_dock_menu: MediaSurfaceStatus::Unsupported,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_capabilities_do_not_claim_unimplemented_system_surfaces() {
        let desktop = MediaCapabilities::desktop();
        assert_eq!(desktop.tray_menu, MediaSurfaceStatus::Available);
        assert_eq!(desktop.global_shortcuts, MediaSurfaceStatus::Available);
        assert_eq!(
            desktop.webview_media_session,
            MediaSurfaceStatus::Unsupported
        );
        assert_eq!(
            desktop.windows_thumbnail_buttons,
            MediaSurfaceStatus::Unsupported
        );
        assert_eq!(desktop.macos_dock_menu, MediaSurfaceStatus::Unsupported);
        assert_eq!(
            MediaCapabilities::web().tray_menu,
            MediaSurfaceStatus::Unsupported
        );
        assert_eq!(
            MediaCapabilities::web().webview_media_session,
            MediaSurfaceStatus::Unsupported
        );
    }
}
