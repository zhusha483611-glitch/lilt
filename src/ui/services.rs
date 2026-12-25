//! Runtime service handles shared by the Dioxus shell.
//!
//! These are non-reactive helpers (API cache and, on desktop, the download
//! executor) that pages use while the visible state lives in
//! [`crate::ui::state::AppState`].

use std::cell::RefCell;
use std::rc::Rc;

use serde_json::Value;

use crate::audio_cache::AudioCache;
use crate::cache_service::CacheRuntime;
use crate::cache_service::CacheService;
use crate::download::state::DownloadState;
use crate::library::UserLibraryState;
use crate::local_music::service::LocalMusicService;
use crate::services::library_application::{LibraryApplication, LibraryDocumentStore};

#[cfg(not(target_arch = "wasm32"))]
pub struct NativeLibraryDocumentStore {
    pub store: Rc<crate::local_storage::JsonDocumentStore>,
}

#[cfg(not(target_arch = "wasm32"))]
impl std::fmt::Debug for NativeLibraryDocumentStore {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("NativeLibraryDocumentStore")
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl LibraryDocumentStore for NativeLibraryDocumentStore {
    fn write_document(&mut self, name: &str, value: &Value) -> Result<(), String> {
        self.store
            .write(name, value.clone())
            .and_then(|()| self.store.flush_document(name))
            .map_err(|error| error.to_string())
    }
}

#[cfg(target_arch = "wasm32")]
pub struct WebLibraryDocumentStore {
    pub storage: Rc<RefCell<crate::local_storage_web::WebStorage>>,
}

#[cfg(target_arch = "wasm32")]
impl std::fmt::Debug for WebLibraryDocumentStore {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("WebLibraryDocumentStore")
    }
}

#[cfg(target_arch = "wasm32")]
impl LibraryDocumentStore for WebLibraryDocumentStore {
    fn write_document(&mut self, name: &str, value: &Value) -> Result<(), String> {
        let mut storage = self.storage.borrow_mut();
        if let Some(object) = value.as_object()
            && let (Some(state), Some(version)) = (
                object.get("state"),
                object.get("version").and_then(Value::as_u64),
            )
        {
            return storage
                .set_item(name, state, version)
                .map_err(|error| error.to_string());
        }
        storage
            .write_document(name, value)
            .map_err(|error| error.to_string())
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub type UiLibraryApplication = LibraryApplication<NativeLibraryDocumentStore>;
#[cfg(target_arch = "wasm32")]
pub type UiLibraryApplication = LibraryApplication<WebLibraryDocumentStore>;

#[derive(Clone)]
pub struct UiServices {
    pub cache: Rc<RefCell<CacheService>>,
    /// Audio-byte cache selected by the application host.  Desktop uses the
    /// native file adapter; Web uses the browser adapter when one is
    /// available.  Pages may inspect this handle, but persistence policy
    /// remains owned by the runtime cache.
    pub audio_cache: Rc<RefCell<AudioCache>>,
    /// Shared local-library application service, seeded from hydrated state.
    /// Directory selection is a separate host capability below.
    pub local_music: Rc<RefCell<LocalMusicService>>,
    pub directory_picker: Rc<dyn crate::desktop::DirectoryPicker>,
    pub download_state: Rc<RefCell<DownloadState>>,
    /// Documents that a service has just committed atomically and whose
    /// AppState projection must be accepted as the lifecycle baseline.
    pub persisted_restore_state: Rc<RefCell<Option<crate::ui::state::AppState>>>,
    /// The single application-facing writer for the persisted `user` library
    /// document. App's generic lifecycle writer deliberately excludes `user`.
    pub library_application: Option<Rc<RefCell<UiLibraryApplication>>>,
    #[cfg(not(target_arch = "wasm32"))]
    pub downloads: Rc<RefCell<crate::download::service::DownloadService>>,
    /// Native durable document store shared by App writeback, library writes,
    /// and backup restore. Web has no native store; its storage-backed library
    /// adapter remains the applicable writer there.
    #[cfg(not(target_arch = "wasm32"))]
    pub document_store: Option<Rc<crate::local_storage::JsonDocumentStore>>,
}

impl Default for UiServices {
    fn default() -> Self {
        Self::new()
    }
}

impl UiServices {
    pub fn new() -> Self {
        Self::from_documents(None, DownloadState::default())
    }

    /// Build services seeded from persisted settings documents.
    pub fn from_documents(cache_settings: Option<&Value>, download_state: DownloadState) -> Self {
        let runtime = CacheRuntime::from_documents(cache_settings, None);
        Self::from_runtime(runtime, download_state)
    }

    /// Build service handles from the host-selected cache runtime and a
    /// hydrated download document.  Keeping this constructor explicit lets
    /// `App` inject native/Web storage without making pages guess the
    /// platform boundary.
    pub fn from_runtime(runtime: CacheRuntime, download_state: DownloadState) -> Self {
        Self {
            cache: Rc::new(RefCell::new(runtime.api)),
            audio_cache: Rc::new(RefCell::new(runtime.audio)),
            local_music: Rc::new(RefCell::new(LocalMusicService::new(
                crate::local_music::state::LocalMusicState::default(),
            ))),
            #[cfg(not(target_arch = "wasm32"))]
            directory_picker: Rc::new(crate::desktop::NativeDirectoryPicker),
            #[cfg(target_arch = "wasm32")]
            directory_picker: Rc::new(crate::desktop::UnsupportedDirectoryPicker),
            download_state: Rc::new(RefCell::new(download_state.clone())),
            persisted_restore_state: Rc::new(RefCell::new(None)),
            library_application: None,
            #[cfg(not(target_arch = "wasm32"))]
            downloads: Rc::new(RefCell::new(
                crate::download::service::DownloadService::new(download_state),
            )),
            #[cfg(not(target_arch = "wasm32"))]
            document_store: None,
        }
    }

    pub fn with_local_music_state(
        mut self,
        local_music: crate::local_music::state::LocalMusicState,
    ) -> Self {
        self.local_music = Rc::new(RefCell::new(LocalMusicService::new(local_music)));
        self
    }

    /// Tell App that a backup restore already committed these app-owned
    /// documents transactionally. App updates its comparison baseline instead
    /// of issuing a second typed write that could discard preserved fields.
    pub fn acknowledge_restored_documents(&self, state: &crate::ui::state::AppState) {
        *self.persisted_restore_state.borrow_mut() = Some(state.clone());
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn with_document_store(
        mut self,
        store: Rc<crate::local_storage::JsonDocumentStore>,
    ) -> Self {
        self.document_store = Some(store);
        self
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn with_library_application(
        mut self,
        library: UserLibraryState,
        store: Rc<crate::local_storage::JsonDocumentStore>,
    ) -> Self {
        self.library_application = Some(Rc::new(RefCell::new(LibraryApplication::new(
            library,
            NativeLibraryDocumentStore { store },
        ))));
        self
    }

    #[cfg(target_arch = "wasm32")]
    pub fn with_library_application(
        mut self,
        library: UserLibraryState,
        storage: Rc<RefCell<crate::local_storage_web::WebStorage>>,
    ) -> Self {
        self.library_application = Some(Rc::new(RefCell::new(LibraryApplication::new(
            library,
            WebLibraryDocumentStore { storage },
        ))));
        self
    }
}

pub type UiServicesSignal = dioxus::prelude::Signal<UiServices>;

/// Provide the shared service handles.
pub fn provide_ui_services() -> UiServicesSignal {
    dioxus::prelude::use_context_provider(|| dioxus::prelude::Signal::new(UiServices::new()))
}

/// Provide service handles seeded from hydrated documents and a host-selected
/// cache runtime.  The zero-argument provider remains available for isolated
/// page tests; the application shell uses this storage-aware entry point.
pub fn provide_ui_services_with(
    runtime: CacheRuntime,
    download_state: DownloadState,
) -> UiServicesSignal {
    provide_ui_services_instance(UiServices::from_runtime(runtime, download_state))
}

/// Provide prebuilt service handles. The App shell uses this after one-time
/// platform hydration so render reruns cannot replace or reconstruct runtime
/// services.
pub fn provide_ui_services_instance(services: UiServices) -> UiServicesSignal {
    dioxus::prelude::use_context_provider(|| dioxus::prelude::Signal::new(services))
}

/// Read the shared service handles, falling back to a local instance when a
/// page is rendered without the shell provider.
pub fn ui_services() -> UiServicesSignal {
    dioxus::prelude::try_use_context::<UiServicesSignal>()
        .unwrap_or_else(|| dioxus::prelude::Signal::new(UiServices::new()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn services_seed_cache_and_download_state_from_documents() {
        let state = DownloadState::from_document(Some(&json!({
            "state": {"downloadDirectory": "/data", "tasks": []}
        })));
        let services = UiServices::from_documents(
            Some(&json!({"enabled": false, "maxSizeMB": 12.0})),
            state.clone(),
        );
        assert!(!services.cache.borrow().is_enabled());
        assert_eq!(services.cache.borrow().get_settings().max_size_mb, 12.0);
        assert_eq!(
            services.audio_cache.borrow().config().max_size_bytes,
            crate::audio_cache::DEFAULT_MAX_SIZE_MB * 1024 * 1024
        );
        assert_eq!(services.download_state.borrow().download_directory, "/data");
        #[cfg(not(target_arch = "wasm32"))]
        assert_eq!(
            services.downloads.borrow().state().download_directory,
            "/data"
        );
    }
}
