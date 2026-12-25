//! Global playback shortcuts on the Dioxus-managed desktop event loop.

use super::{
    DesktopPlatform, GlobalShortcutAction, GlobalShortcutConfig, GlobalShortcutStateDocument,
    electron_accelerator_to_hotkey,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ShortcutPlanEntry {
    Disabled,
    Unsupported(String),
    Register { accelerator: String, parser: String },
}

pub fn registration_plan(
    config: &GlobalShortcutConfig,
    platform: DesktopPlatform,
) -> [ShortcutPlanEntry; 3] {
    GlobalShortcutAction::ALL.map(|action| match config.get(action) {
        None => ShortcutPlanEntry::Disabled,
        Some(accelerator) => match electron_accelerator_to_hotkey(accelerator, platform) {
            Some(parser) => ShortcutPlanEntry::Register {
                accelerator: accelerator.to_owned(),
                parser,
            },
            None => ShortcutPlanEntry::Unsupported(accelerator.to_owned()),
        },
    })
}

#[cfg(all(feature = "desktop", not(target_arch = "wasm32")))]
pub mod native {
    use dioxus::desktop::{DesktopContext, HotKeyState, ShortcutHandle};
    use global_hotkey::hotkey::HotKey;
    use std::{cell::RefCell, rc::Rc};

    use super::{
        DesktopPlatform, GlobalShortcutAction, GlobalShortcutConfig, GlobalShortcutStateDocument,
        ShortcutPlanEntry, registration_plan,
    };

    #[derive(Default)]
    pub struct ShortcutRegistration {
        handles: Vec<ShortcutHandle>,
    }

    impl ShortcutRegistration {
        pub fn unregister_all(&mut self, window: &DesktopContext) {
            for handle in self.handles.drain(..) {
                window.remove_shortcut(handle);
            }
        }

        pub fn register(
            &mut self,
            window: &DesktopContext,
            config: GlobalShortcutConfig,
            platform: DesktopPlatform,
            on_action: impl FnMut(GlobalShortcutAction) + 'static,
        ) -> GlobalShortcutStateDocument {
            self.unregister_all(window);
            let plan = registration_plan(&config, platform);
            let mut state = GlobalShortcutStateDocument::empty(config);
            let on_action = Rc::new(RefCell::new(on_action));

            for (index, action) in GlobalShortcutAction::ALL.into_iter().enumerate() {
                match &plan[index] {
                    ShortcutPlanEntry::Disabled => {}
                    ShortcutPlanEntry::Unsupported(accelerator) => {
                        state.status[index].error =
                            Some(format!("无法注册快捷键：不支持的按键格式 {accelerator}"));
                    }
                    ShortcutPlanEntry::Register {
                        accelerator,
                        parser,
                    } => {
                        let hotkey = match HotKey::try_from(parser.as_str()) {
                            Ok(hotkey) => hotkey,
                            Err(error) => {
                                state.status[index].error = Some(error.to_string());
                                continue;
                            }
                        };
                        let on_action = Rc::clone(&on_action);
                        match window.create_shortcut(hotkey, move |event| {
                            if event == HotKeyState::Pressed {
                                on_action.borrow_mut()(action);
                            }
                        }) {
                            Ok(handle) => {
                                self.handles.push(handle);
                                state.status[index].registered = true;
                                state.status[index].accelerator = Some(accelerator.clone());
                            }
                            Err(error) => {
                                state.status[index].error =
                                    Some(format!("快捷键注册失败：{error:?}"));
                            }
                        }
                    }
                }
            }
            state
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registration_plan_distinguishes_disabled_supported_and_unsupported() {
        let config = GlobalShortcutConfig {
            play_pause: Some("CommandOrControl+Shift+P".to_owned()),
            previous: None,
            next: Some("MediaNextTrack".to_owned()),
        };
        let plan = registration_plan(&config, DesktopPlatform::Linux);
        assert_eq!(
            plan[0],
            ShortcutPlanEntry::Register {
                accelerator: "CommandOrControl+Shift+P".to_owned(),
                parser: "control+shift+KeyP".to_owned(),
            }
        );
        assert_eq!(plan[1], ShortcutPlanEntry::Disabled);
        assert_eq!(
            plan[2],
            ShortcutPlanEntry::Register {
                accelerator: "MediaNextTrack".to_owned(),
                parser: "MediaTrackNext".to_owned(),
            }
        );

        let unsupported = GlobalShortcutConfig {
            play_pause: Some("Ctrl+?".to_owned()),
            previous: None,
            next: None,
        };
        assert_eq!(
            registration_plan(&unsupported, DesktopPlatform::Linux)[0],
            ShortcutPlanEntry::Unsupported("Ctrl+?".to_owned())
        );
    }
}
