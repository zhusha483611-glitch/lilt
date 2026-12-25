mod app;
pub mod components;
pub mod legacy_storage;
pub mod pages;
pub mod services;
pub mod state;

pub use app::App;
#[cfg(not(target_arch = "wasm32"))]
pub use app::persist_app_state;
