//! Tray menu contract and adapter using Dioxus's existing Tao event loop.

use super::{
    TRAY_ID_NEXT, TRAY_ID_PLAY_PAUSE, TRAY_ID_PREVIOUS, TRAY_ID_QUIT, TRAY_ID_SHOW, TrayMenuItem,
    tray_menu_items,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TrayAction {
    Show,
    PlayPause,
    Previous,
    Next,
    Quit,
}

pub fn action_for_id(id: &str) -> Option<TrayAction> {
    match id {
        TRAY_ID_SHOW => Some(TrayAction::Show),
        TRAY_ID_PLAY_PAUSE => Some(TrayAction::PlayPause),
        TRAY_ID_PREVIOUS => Some(TrayAction::Previous),
        TRAY_ID_NEXT => Some(TrayAction::Next),
        TRAY_ID_QUIT => Some(TrayAction::Quit),
        _ => None,
    }
}

pub fn menu_items(is_playing: bool) -> Vec<TrayMenuItem> {
    tray_menu_items(is_playing, true)
}

#[cfg(all(
    feature = "desktop",
    any(target_os = "linux", target_os = "macos", target_os = "windows")
))]
pub mod native {
    use dioxus::desktop::trayicon::menu::{Menu, MenuItem};
    use dioxus::desktop::trayicon::{Icon, TrayIcon, TrayIconBuilder};

    use super::menu_items;

    pub fn build_menu(is_playing: bool) -> Result<(Menu, MenuItem), Box<dyn std::error::Error>> {
        let play_pause = MenuItem::with_id(
            super::super::TRAY_ID_PLAY_PAUSE,
            if is_playing { "暂停" } else { "播放" },
            true,
            None,
        );
        let other_items = menu_items(is_playing)
            .into_iter()
            .filter(|item| item.id != super::super::TRAY_ID_PLAY_PAUSE)
            .map(|item| MenuItem::with_id(item.id, item.label, true, None))
            .collect::<Vec<_>>();
        let items = std::iter::once(&play_pause as &dyn dioxus::desktop::muda::IsMenuItem)
            .chain(
                other_items
                    .iter()
                    .map(|item| item as &dyn dioxus::desktop::muda::IsMenuItem),
            )
            .collect::<Vec<_>>();

        #[cfg(target_os = "macos")]
        let menu = {
            use dioxus::desktop::trayicon::menu::Submenu;
            let submenu = Submenu::with_id_and_items("sollin.tray.controls", "Lilt", true, &items)?;
            let menu = Menu::new();
            menu.append(&submenu)?;
            menu
        };

        #[cfg(not(target_os = "macos"))]
        let menu = Menu::with_items(&items)?;
        Ok((menu, play_pause))
    }

    pub fn build_tray(
        icon: Icon,
        is_playing: bool,
    ) -> Result<NativeTray, Box<dyn std::error::Error>> {
        let (menu, play_pause) = build_menu(is_playing)?;
        let tray = TrayIconBuilder::new()
            .with_icon(icon)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()?;
        Ok(NativeTray { tray, play_pause })
    }

    pub struct NativeTray {
        pub tray: TrayIcon,
        play_pause: MenuItem,
    }

    impl NativeTray {
        pub fn set_playing(&self, is_playing: bool) {
            self.play_pause
                .set_text(if is_playing { "暂停" } else { "播放" });
        }
    }

    pub fn action_for_event(
        event: &dioxus::desktop::trayicon::menu::MenuEvent,
    ) -> Option<super::TrayAction> {
        super::action_for_id(event.id.as_ref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_action_ids_cover_playback_and_window_actions() {
        let items = menu_items(false);
        assert_eq!(items.len(), 5);
        assert_eq!(action_for_id(TRAY_ID_SHOW), Some(TrayAction::Show));
        assert_eq!(
            action_for_id(TRAY_ID_PLAY_PAUSE),
            Some(TrayAction::PlayPause)
        );
        assert_eq!(action_for_id(TRAY_ID_PREVIOUS), Some(TrayAction::Previous));
        assert_eq!(action_for_id(TRAY_ID_NEXT), Some(TrayAction::Next));
        assert_eq!(action_for_id(TRAY_ID_QUIT), Some(TrayAction::Quit));
        assert_eq!(action_for_id("unknown"), None);
        assert_eq!(items[0].label, "播放");
        assert_eq!(menu_items(true)[0].label, "暂停");
    }
}
