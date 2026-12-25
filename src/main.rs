#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use lilt::ui::App;

#[cfg(all(feature = "desktop", not(target_arch = "wasm32")))]
fn main() {
    use std::path::PathBuf;

    use lilt::desktop::PersistedWindowState;
    use lilt::desktop::instance::{InstanceLockError, InstanceLockResult, acquire};
    use lilt::desktop::window::main_window_config;
    use lilt::local_storage::sollin_home;
    use lilt::services::hydration::{NativeDocumentSource, hydrate_from};

    let home_directory = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    let (instance_lock, window_state) = match home_directory {
        Some(home_directory) => {
            let app_home = sollin_home(home_directory);
            if let Err(error) = std::fs::create_dir_all(&app_home) {
                eprintln!(
                    "Lilt cannot access app home {}: {error}",
                    app_home.display()
                );
                return;
            }

            let instance_lock = match acquire(app_home.join("instance.lock")) {
                Ok(InstanceLockResult::Acquired(lock)) => Some(lock),
                Ok(InstanceLockResult::AlreadyRunning) => {
                    eprintln!("Lilt is already running");
                    return;
                }
                Err(InstanceLockError::Unsupported) => {
                    eprintln!(
                        "Lilt single-instance lock is unsupported on this platform; continuing without it"
                    );
                    None
                }
                Err(error) => {
                    eprintln!("Lilt could not acquire its instance lock: {error}");
                    return;
                }
            };

            let mut source = NativeDocumentSource::at_root(app_home);
            let hydrated = hydrate_from(&mut source);
            (instance_lock, hydrated.window)
        }
        None => {
            eprintln!(
                "Lilt single-instance lock skipped: HOME and USERPROFILE are not set; launching with default window state and in-memory storage"
            );
            (None, PersistedWindowState::default())
        }
    };
    let window_config = main_window_config(&window_state);
    let _instance_lock = instance_lock;

    dioxus::LaunchBuilder::desktop()
        .with_cfg(window_config)
        .launch(App);
}

#[cfg(all(feature = "web", not(feature = "desktop")))]
fn main() {
    dioxus::launch(App);
}
