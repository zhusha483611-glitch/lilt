#![allow(unreachable_code)]

use dioxus::prelude::*;
use serde_json::Value;
use std::collections::BTreeMap;
use std::rc::Rc;

#[cfg(target_arch = "wasm32")]
use crate::services::hydration::{DocumentSource, DocumentSourceError};
use crate::services::hydration::{HydratedAppState, MemoryDocumentSource, hydrate_from};
use crate::services::startup::StartupAnalytics;
use crate::ui::pages;

#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;

/// Persist the currently hydrated state through one document transaction.
///
/// The transaction is the only application writeback entry point.  If a
/// commit fails, every attempted document is queued on the store's retry
/// queue, while the last successful files remain untouched.
#[cfg(not(target_arch = "wasm32"))]
pub fn persist_app_state(
    store: &crate::local_storage::JsonDocumentStore,
    state: &crate::ui::state::AppState,
) -> Result<(), crate::local_storage::StoreError> {
    let documents = app_documents(state);
    let mut transaction = store.transaction();
    for (name, value) in &documents {
        transaction.stage_write(name, value.clone())?;
    }
    let result = transaction.commit();
    if result.is_err() {
        // Queue the exact transaction payload so the next lifecycle change can
        // retry it through JsonDocumentStore::flush. The error remains visible
        // to the caller; staging a retry is not a durable success.
        for (name, value) in documents {
            let _ = store.write(&name, value);
        }
        return result;
    }
    result
}

#[cfg(not(target_arch = "wasm32"))]
fn persist_changed_app_state(
    store: &crate::local_storage::JsonDocumentStore,
    previous: &crate::ui::state::AppState,
    current: &crate::ui::state::AppState,
    pending: &mut std::collections::BTreeSet<String>,
) -> Result<(), crate::local_storage::StoreError> {
    let previous_documents = app_documents(previous);
    let current_documents = app_documents(current);
    let mut changed = current_documents
        .iter()
        .filter(|(name, value)| {
            name.as_str() != "user" && previous_documents.get(*name) != Some(*value)
        })
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect::<BTreeMap<_, _>>();
    for name in pending.iter() {
        if name != "user"
            && let Some(value) = current_documents.get(name)
        {
            changed.insert(name.clone(), value.clone());
        }
    }
    if changed.is_empty() {
        return Ok(());
    }

    let mut transaction = store.transaction();
    for (name, value) in &changed {
        transaction.stage_write(name, value.clone())?;
    }
    let result = transaction.commit();
    if result.is_err() {
        pending.extend(changed.keys().cloned());
        return result;
    }
    pending.clear();
    result
}

fn app_documents(state: &crate::ui::state::AppState) -> BTreeMap<String, Value> {
    let mut documents = state.persisted_documents.clone();
    documents.insert("ui".to_owned(), state.ui.to_persisted());
    documents.insert("feature".to_owned(), state.feature.to_persisted());
    documents.insert(
        "source-switch".to_owned(),
        state.source_switch.to_persisted(),
    );
    documents.insert("download".to_owned(), state.download.to_document());
    documents.insert("auth".to_owned(), state.auth.to_document());
    documents.insert(
        "player".to_owned(),
        state.player.to_persisted().to_document(),
    );
    documents.insert("user".to_owned(), state.library.to_document());
    documents.insert("local-music".to_owned(), state.local_music.to_document());
    documents.insert(
        "lx-source-config".to_owned(),
        state.lx_library.to_persisted(),
    );
    documents
}

fn acknowledge_restored_state(
    previous: &mut crate::ui::state::AppState,
    restored: crate::ui::state::AppState,
) {
    previous.library = restored.library;
    previous.auth = restored.auth;
    previous.lx_library = restored.lx_library;
}

#[allow(clippy::too_many_arguments)]
fn start_requested_song(
    mut state: crate::ui::state::AppStateSignal,
    services: crate::ui::services::UiServicesSignal,
    mut orchestrator: Signal<crate::playback::orchestrator::PlaybackOrchestrator>,
    mut effects: Signal<Vec<crate::playback::session::SessionEffect>>,
    mut effect_sequence: Signal<u64>,
    mut request_id: Signal<u64>,
    mut request_pending: Signal<bool>,
    mut source_switch: Signal<crate::playback::source_switch::SourceSwitchPopoverState>,
    song: crate::model::song::Song,
) {
    if request_pending() {
        return;
    }
    request_pending.set(true);

    spawn(async move {
        let mut session = state.read().player.clone();
        if !session
            .playlist
            .iter()
            .any(|queued| queued.id == song.id && queued.platform == song.platform)
        {
            session.set_queue(vec![song.clone()], Some(song.clone()), None, None);
        } else {
            session.current_song = Some(song.clone());
        }
        session.status = crate::playback::session::SessionStatus::Loading;
        session.is_loading = true;
        session.current_time = 0.0;
        session.duration = 0.0;
        state.write().player = session.clone();
        state.write().sync_player_snapshot();

        let rules =
            crate::domain::dislike_rules::parse_dislike_rules(&state.read().feature.dislike_rules);
        let mut library = state.read().library.clone();
        let playback_effects = {
            let mut orchestrator = orchestrator.write();
            let mut resolver = crate::playback::provider_resolver::ProviderPlaybackResolver::new(
                crate::music_api::providers::PlatformProvider,
            );
            session
                .play_song(
                    &mut orchestrator,
                    &mut resolver,
                    &mut library,
                    &rules,
                    &song,
                    now_ms().max(0.0) as u64,
                )
                .await
        };
        let played = playback_effects.iter().any(|effect| {
            matches!(
                effect,
                crate::playback::session::SessionEffect::SetResource { .. }
            )
        });
        if !played {
            let message = orchestrator
                .read()
                .runtime
                .state
                .last_error
                .clone()
                .unwrap_or_else(|| "没有可用的播放音源".to_owned());
            let mut app = state.write();
            app.player.status = crate::playback::session::SessionStatus::Idle;
            app.player.is_loading = false;
            app.sync_player_snapshot();
            app.set_error(message);
            request_pending.set(false);
            return;
        }

        let played_song = session
            .current_song
            .as_ref()
            .expect("a successful playback outcome sets the current song")
            .clone();
        let library_application = services.read().library_application.clone();
        let mut library_write_error = None;
        let persisted_library = match library_application {
            Some(application) => match application.borrow_mut().record_playback(played_song) {
                Ok(()) => Some(application.borrow().library().clone()),
                Err(error) => {
                    library_write_error = Some(format!("播放已开始，但播放记录未写入：{error}"));
                    None
                }
            },
            None => {
                library_write_error = Some("播放已开始，但曲库写入服务不可用".to_owned());
                None
            }
        };

        let (active_request_id, sticky_document) = {
            let orchestrator = orchestrator.read();
            (
                orchestrator.runtime.state.request_id,
                orchestrator.runtime.sticky_source_document(),
            )
        };
        {
            let mut app = state.write();
            app.player = session;
            app.sync_player_snapshot();
            if let Some(library) = persisted_library {
                app.library = library;
            }
            if let Some(document) = sticky_document {
                app.persisted_documents
                    .insert("toggle-source".to_owned(), document);
            }
            app.error = library_write_error;
        }

        if let Some((info, candidate)) = state.read().player.source_switch_info.clone().zip(
            orchestrator
                .read()
                .runtime
                .state
                .active_request
                .as_ref()
                .and_then(|request| request.candidate.clone()),
        ) {
            source_switch.write().show(
                song,
                candidate,
                info,
                state.read().player.source_switch_alternatives.clone(),
            );
        }
        request_id.set(active_request_id);
        let mut playback_effects = playback_effects;
        playback_effects.push(crate::playback::session::SessionEffect::SetVolume {
            volume: state.read().player.volume,
            muted: state.read().player.is_muted,
        });
        effects.set(playback_effects);
        effect_sequence.set(effect_sequence() + 1);
        request_pending.set(false);
    });
}

#[cfg(target_arch = "wasm32")]
fn persist_web_app_state(
    storage: &mut crate::local_storage_web::WebStorage,
    state: &crate::ui::state::AppState,
    previous: &crate::ui::state::AppState,
    pending: &mut std::collections::BTreeSet<String>,
) -> Result<(), crate::local_storage_web::WebStorageError> {
    let previous_documents = app_documents(previous);
    let current_documents = app_documents(state);
    let mut changed = current_documents
        .iter()
        .filter(|(name, value)| {
            name.as_str() != "user" && previous_documents.get(*name) != Some(*value)
        })
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect::<BTreeMap<_, _>>();
    for name in pending.iter() {
        if name != "user"
            && let Some(value) = current_documents.get(name)
        {
            changed.insert(name.clone(), value.clone());
        }
    }
    if changed.is_empty() {
        return Ok(());
    }
    pending.extend(changed.keys().cloned());
    for (name, value) in changed {
        if let Some(object) = value.as_object()
            && let (Some(document_state), Some(version)) = (
                object.get("state"),
                object.get("version").and_then(Value::as_u64),
            )
        {
            storage.set_item(&name, document_state, version)?;
            pending.remove(&name);
            continue;
        }
        storage.write_document(&name, &value)?;
        pending.remove(&name);
    }
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
fn native_home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

#[cfg(not(target_arch = "wasm32"))]
struct NativeAnalyticsDocumentStore {
    store: Rc<crate::local_storage::JsonDocumentStore>,
    errors: Rc<std::cell::RefCell<Vec<String>>>,
}

#[cfg(not(target_arch = "wasm32"))]
impl crate::services::startup::AnalyticsDocumentStore for NativeAnalyticsDocumentStore {
    fn read_document(&mut self, key: &str) -> Option<Value> {
        match self.store.read(key) {
            Ok(value) => value,
            Err(error) => {
                self.errors.borrow_mut().push(format!("{key}: {error}"));
                None
            }
        }
    }

    fn write_document(&mut self, key: &str, value: &Value) -> Result<(), String> {
        match self.store.write_immediate(key, value.clone()) {
            Ok(()) => Ok(()),
            Err(error) => {
                let message = format!("{key}: {error}");
                self.errors.borrow_mut().push(message.clone());
                Err(message)
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
struct WebAnalyticsDocumentStore {
    storage: Rc<std::cell::RefCell<crate::local_storage_web::WebStorage>>,
    errors: Rc<std::cell::RefCell<Vec<String>>>,
}

#[cfg(target_arch = "wasm32")]
struct AppWebDocumentSource {
    storage: Rc<std::cell::RefCell<crate::local_storage_web::WebStorage>>,
    diagnostics: Vec<String>,
}

#[cfg(target_arch = "wasm32")]
impl DocumentSource for AppWebDocumentSource {
    fn read_document(&mut self, name: &str) -> Result<Option<Value>, DocumentSourceError> {
        let read = self
            .storage
            .borrow_mut()
            .get_item_with_diagnostic(name)
            .map_err(DocumentSourceError::from)?;
        if let Some(diagnostic) = read.migration_diagnostic {
            self.diagnostics.push(diagnostic.to_string());
        }
        Ok(read.value)
    }

    fn take_diagnostics(&mut self) -> Vec<String> {
        std::mem::take(&mut self.diagnostics)
    }
}

#[cfg(target_arch = "wasm32")]
impl crate::services::startup::AnalyticsDocumentStore for WebAnalyticsDocumentStore {
    fn read_document(&mut self, key: &str) -> Option<Value> {
        match self.storage.borrow_mut().get_document(key) {
            Ok(value) => value,
            Err(error) => {
                self.errors.borrow_mut().push(format!("{key}: {error}"));
                None
            }
        }
    }

    fn write_document(&mut self, key: &str, value: &Value) -> Result<(), String> {
        match self.storage.borrow_mut().write_document(key, value) {
            Ok(()) => Ok(()),
            Err(error) => {
                let message = format!("{key}: {error}");
                self.errors.borrow_mut().push(message.clone());
                Err(message)
            }
        }
    }
}

fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |duration| duration.as_secs_f64() * 1_000.0)
}

#[cfg(not(target_arch = "wasm32"))]
fn start_native_analytics(store: Rc<crate::local_storage::JsonDocumentStore>) -> Vec<String> {
    let key = crate::services::analytics::ANALYTICS_STORAGE_KEY;
    if let Err(error) = store.read(key) {
        return vec![format!("{key}: {error}")];
    }
    let errors = Rc::new(std::cell::RefCell::new(Vec::new()));
    let _analytics = StartupAnalytics::load_started(
        NativeAnalyticsDocumentStore {
            store,
            errors: errors.clone(),
        },
        std::env::consts::OS,
        now_ms(),
    );
    errors.borrow().clone()
}

#[cfg(target_arch = "wasm32")]
fn start_web_analytics(
    storage: Rc<std::cell::RefCell<crate::local_storage_web::WebStorage>>,
) -> Vec<String> {
    let key = crate::services::analytics::ANALYTICS_STORAGE_KEY;
    if let Err(error) = storage.borrow_mut().get_document(key) {
        return vec![format!("{key}: {error}")];
    }
    let errors = Rc::new(std::cell::RefCell::new(Vec::new()));
    let _analytics = StartupAnalytics::load_started(
        WebAnalyticsDocumentStore {
            storage,
            errors: errors.clone(),
        },
        "web",
        now_ms(),
    );
    errors.borrow().clone()
}

#[cfg(all(feature = "desktop", not(target_arch = "wasm32")))]
fn desktop_lyrics_payload(
    state: &crate::ui::state::AppState,
) -> crate::desktop::lyrics::DesktopLyricsPayload {
    let song = state.player.current_song.as_ref();
    crate::desktop::lyrics::DesktopLyricsPayload {
        song: song.map(|song| crate::desktop::lyrics::DesktopLyricsSong {
            id: song.id.clone(),
            name: song.name.clone(),
            artist: song.artist.clone(),
            album: Some(song.album.clone()),
            platform: match &song.platform {
                crate::model::song::SongPlatform::Netease => "netease",
                crate::model::song::SongPlatform::Kuwo => "kuwo",
                crate::model::song::SongPlatform::Qq => "qq",
                crate::model::song::SongPlatform::Kugou => "kugou",
                crate::model::song::SongPlatform::Migu => "migu",
                crate::model::song::SongPlatform::Local => "local",
            }
            .to_owned(),
        }),
        lyric_data: song.and_then(|song| {
            song.lrc
                .as_ref()
                .map(|lyric| crate::desktop::lyrics::DesktopLyricData {
                    lyric: lyric.clone(),
                    tlyric: None,
                    rlyric: None,
                    lxlyric: None,
                })
        }),
        lyrics: song.and_then(|song| song.lrc.clone()),
        current_time: state.player.current_time,
        is_playing: state.player.status == crate::playback::session::SessionStatus::Playing,
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn bootstrap_native() -> (
    HydratedAppState,
    crate::ui::services::UiServices,
    Option<Rc<crate::local_storage::JsonDocumentStore>>,
) {
    let Some(home) = native_home() else {
        let mut source = MemoryDocumentSource::new();
        let mut hydrated = hydrate_from(&mut source);
        hydrated
            .document_errors
            .push("native storage unavailable: HOME/USERPROFILE is not set".to_owned());
        return (
            hydrated,
            crate::ui::services::UiServices::from_runtime(
                crate::cache_service::CacheRuntime::from_documents(None, None),
                crate::download::state::DownloadState::default(),
            ),
            None,
        );
    };

    let root = crate::local_storage::sollin_home(home);
    let mut source = crate::services::hydration::NativeDocumentSource::at_root(root.clone());
    let mut hydrated = hydrate_from(&mut source);
    match source
        .store()
        .read(crate::desktop::lyrics::LYRICS_STATE_DOCUMENT)
    {
        Ok(Some(value)) => {
            hydrated.documents.insert(
                crate::desktop::lyrics::LYRICS_STATE_DOCUMENT.to_owned(),
                value,
            );
        }
        Ok(None) => {}
        Err(error) => hydrated.document_errors.push(format!(
            "{}: {error}",
            crate::desktop::lyrics::LYRICS_STATE_DOCUMENT
        )),
    }
    // The old Electron WebView profile has no provider in this host. Keep the
    // local source untouched and make the incomplete legacy import visible in
    // startup diagnostics rather than treating it as complete.
    match source
        .store()
        .read_successful(crate::local_storage::LEGACY_MIGRATION_MARKER)
    {
        Ok(Some(value)) if value.as_bool() == Some(true) => {}
        Ok(_) => hydrated.document_errors.push(
            "legacy WebView data was not imported: no profile bridge or export is available"
                .to_owned(),
        ),
        Err(error) => hydrated
            .document_errors
            .push(format!("legacy migration marker: {error}")),
    }
    let runtime = crate::cache_service::CacheRuntime::native(
        hydrated.document("cache-settings"),
        hydrated.document("audio-cache-settings"),
        root.join("audio-cache"),
    );
    let services =
        crate::ui::services::UiServices::from_runtime(runtime, hydrated.download.clone())
            .with_local_music_state(hydrated.local_music.clone());
    let store = Rc::new(crate::local_storage::JsonDocumentStore::new(root));
    hydrated
        .document_errors
        .extend(start_native_analytics(store.clone()));
    let services = services
        .with_library_application(hydrated.library.clone(), store.clone())
        .with_document_store(store.clone());
    (hydrated, services, Some(store))
}

#[cfg(target_arch = "wasm32")]
fn bootstrap_web() -> (
    HydratedAppState,
    crate::ui::services::UiServices,
    Option<Rc<std::cell::RefCell<crate::local_storage_web::WebStorage>>>,
) {
    let document_storage = crate::local_storage_web::WebStorage::browser()
        .map(|storage| Rc::new(std::cell::RefCell::new(storage)));
    let Some(storage) = document_storage.as_ref() else {
        let mut source = MemoryDocumentSource::new();
        let mut hydrated = hydrate_from(&mut source);
        hydrated
            .document_errors
            .push("browser storage unavailable; using an in-memory session".to_owned());
        hydrated.document_errors.push(
            "Web app state writeback is unavailable: browser localStorage is unavailable"
                .to_owned(),
        );
        let runtime = crate::cache_service::CacheRuntime::from_documents(None, None);
        let services =
            crate::ui::services::UiServices::from_runtime(runtime, hydrated.download.clone())
                .with_local_music_state(hydrated.local_music.clone());
        return (hydrated, services, None);
    };

    let mut source = AppWebDocumentSource {
        storage: storage.clone(),
        diagnostics: Vec::new(),
    };
    let mut hydrated = hydrate_from(&mut source);
    match storage
        .borrow_mut()
        .get_item_with_diagnostic(crate::services::announcements::GITHUB_ANNOUNCEMENT_STORAGE_KEY)
    {
        Ok(read) => {
            if let Some(diagnostic) = read.migration_diagnostic {
                hydrated.document_errors.push(format!(
                    "{}: {diagnostic}",
                    crate::services::announcements::GITHUB_ANNOUNCEMENT_STORAGE_KEY
                ));
            }
            if let Some(value) = read.value {
                hydrated.documents.insert(
                    crate::services::announcements::GITHUB_ANNOUNCEMENT_STORAGE_KEY.to_owned(),
                    value,
                );
            }
        }
        Err(error) => hydrated.document_errors.push(format!(
            "{}: {error}",
            crate::services::announcements::GITHUB_ANNOUNCEMENT_STORAGE_KEY
        )),
    }
    let runtime = match crate::local_storage_web::WebStorage::browser() {
        Some(audio_storage) => crate::cache_service::CacheRuntime::web(
            hydrated.document("cache-settings"),
            hydrated.document("audio-cache-settings"),
            audio_storage,
        ),
        None => {
            hydrated
                .document_errors
                .push("audio cache storage is unavailable; using the in-memory cache".to_owned());
            crate::cache_service::CacheRuntime::from_documents(
                hydrated.document("cache-settings"),
                hydrated.document("audio-cache-settings"),
            )
        }
    };
    let services =
        crate::ui::services::UiServices::from_runtime(runtime, hydrated.download.clone())
            .with_local_music_state(hydrated.local_music.clone());
    hydrated
        .document_errors
        .extend(start_web_analytics(storage.clone()));
    let services = services.with_library_application(hydrated.library.clone(), storage.clone());
    (hydrated, services, document_storage)
}

#[allow(unreachable_code)]
#[derive(Routable, Clone, PartialEq)]
#[rustfmt::skip]
enum Route {
    #[layout(Shell)]
        #[route("/")]
        Home {},
        #[route("/search")]
        Search {},
        #[route("/local")]
        LocalMusic {},
        #[route("/library")]
        Library {},
        #[route("/favorites")]
        Favorites {},
        #[route("/local-favorites")]
        LocalFavorites {},
        #[route("/recent")]
        Recent {},
        #[route("/downloads")]
        Downloads {},
        #[route("/playlist/:id")]
        PlaylistDetail { id: String },
        #[route("/netease-playlist/:id")]
        NeteasePlaylistDetail { id: String },
        #[route("/online-playlist/:platform/:id")]
        OnlinePlaylistDetail { platform: String, id: String },
        #[route("/online-album/:platform/:id")]
        OnlineAlbumDetail { platform: String, id: String },
        #[route("/my-online-playlist/:id")]
        MyOnlinePlaylistDetail { id: String },
        #[route("/netease-home")]
        NeteaseHome {},
        #[route("/personal-fm")]
        PersonalFm {},
        #[route("/toplist")]
        Toplist {},
        #[route("/toplist-detail/:platform/:id")]
        ToplistDetail { platform: String, id: String },
        #[route("/artist/:id")]
        ArtistDetail { id: String },
        #[route("/album/:id")]
        AlbumDetail { id: String },
        #[route("/playlist-explore")]
        PlaylistExplore {},
        #[route("/daily-recommend")]
        DailyRecommend {},
        #[route("/settings")]
        Settings {},
}

#[component]
pub fn App() -> Element {
    #[cfg(not(target_arch = "wasm32"))]
    let (hydrated, services, store) = use_hook(bootstrap_native);
    #[cfg(target_arch = "wasm32")]
    let (hydrated, services, web_storage) = use_hook(bootstrap_web);

    let mut state = crate::ui::state::provide_app_state_with(hydrated.clone());
    let services = crate::ui::services::provide_ui_services_instance(services);

    #[cfg(all(feature = "desktop", not(target_arch = "wasm32")))]
    {
        use crate::desktop::lyrics::{DesktopLyricsBackend, LyricsWindowCommand};
        use dioxus::desktop::WindowEvent;
        use dioxus::desktop::tao::event::Event;
        use std::cell::RefCell;

        let native_window = dioxus::desktop::use_window();
        let window_state = hydrated.window;
        let window_controller = use_hook(|| {
            let mut controller = crate::desktop::window::WindowStateController::default();
            match controller.restore(&native_window, window_state) {
                Ok(crate::desktop::window::WindowCommandOutcome::Applied) => {}
                Ok(crate::desktop::window::WindowCommandOutcome::AppliedWithoutOpacity) => {
                    state.write().document_errors.push(
                        "window opacity could not be restored by this desktop host".to_owned(),
                    );
                }
                Ok(crate::desktop::window::WindowCommandOutcome::Unsupported) => {}
                Err(error) => state
                    .write()
                    .document_errors
                    .push(format!("window restore: {error}")),
            }
            Rc::new(RefCell::new(controller))
        });
        let window_store = store.clone();
        let window_close_controller = window_controller.clone();
        let main_window = native_window.clone();
        dioxus::desktop::use_wry_event_handler(move |event, _| {
            let Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                window_id,
                ..
            } = event
            else {
                return;
            };
            if *window_id != main_window.window.id() {
                return;
            }
            let Some(store) = window_store.as_ref() else {
                return;
            };
            let snapshot = match window_close_controller.borrow_mut().capture(
                &main_window,
                window_state.main_window_always_on_top,
                window_state.main_window_opacity,
            ) {
                Ok(snapshot) => snapshot,
                Err(error) => {
                    state
                        .write()
                        .document_errors
                        .push(format!("window state capture: {error}"));
                    return;
                }
            };
            match serde_json::to_value(snapshot)
                .map_err(crate::local_storage::StoreError::from)
                .and_then(|value| {
                    store.write_immediate(crate::desktop::WINDOW_STATE_DOCUMENT, value)
                }) {
                Ok(()) => {}
                Err(error) => state
                    .write()
                    .document_errors
                    .push(format!("window state writeback: {error}")),
            }
        });

        let lyrics_backend = use_hook(|| {
            Rc::new(RefCell::new(
                None::<crate::desktop::lyrics::native::NativeLyricsBackend>,
            ))
        });
        let lyrics_document = hydrated
            .document(crate::desktop::lyrics::LYRICS_STATE_DOCUMENT)
            .cloned();
        use_future({
            let state = state;
            let lyrics_backend = lyrics_backend.clone();
            move || {
                let mut state = state;
                let lyrics_backend = lyrics_backend.clone();
                let native_window = native_window.clone();
                let lyrics_document = lyrics_document.clone();
                async move {
                    let lyrics_state =
                        match crate::desktop::lyrics::DesktopLyricsState::from_document(
                            lyrics_document.as_ref(),
                        ) {
                            Ok(lyrics_state) => lyrics_state,
                            Err(error) => {
                                state.write().document_errors.push(format!(
                                    "{}: {error}",
                                    crate::desktop::lyrics::LYRICS_STATE_DOCUMENT
                                ));
                                crate::desktop::lyrics::DesktopLyricsState::default()
                            }
                        };
                    let pending = crate::desktop::lyrics::native::create_lyrics_window(
                        &native_window,
                        VirtualDom::new(
                            crate::ui::components::lyrics::desktop_adapter::DesktopLyricsWindow,
                        ),
                    );
                    let child = match pending.try_resolve().await {
                        Ok(child) => child,
                        Err(error) => {
                            state
                                .write()
                                .document_errors
                                .push(format!("desktop lyrics window: {error}"));
                            return;
                        }
                    };
                    let mut backend = crate::desktop::lyrics::native::NativeLyricsBackend::new(
                        child,
                        lyrics_state.clone(),
                    );
                    if let Some(bounds) = lyrics_state.bounds {
                        if let Err(error) =
                            backend.apply(LyricsWindowCommand::SetPosition(bounds.x, bounds.y))
                        {
                            state
                                .write()
                                .document_errors
                                .push(format!("desktop lyrics position: {error}"));
                        }
                        if let Err(error) =
                            backend.apply(LyricsWindowCommand::SetSize(bounds.width, bounds.height))
                        {
                            state
                                .write()
                                .document_errors
                                .push(format!("desktop lyrics size: {error}"));
                        }
                    }
                    for (label, command) in [
                        (
                            "always-on-top",
                            LyricsWindowCommand::SetAlwaysOnTop(lyrics_state.always_on_top),
                        ),
                        ("lock", LyricsWindowCommand::SetLocked(lyrics_state.locked)),
                        (
                            "visibility",
                            LyricsWindowCommand::SetVisible(lyrics_state.enabled),
                        ),
                    ] {
                        if let Err(error) = backend.apply(command) {
                            state
                                .write()
                                .document_errors
                                .push(format!("desktop lyrics {label}: {error}"));
                        }
                    }
                    let snapshot = state.read().clone();
                    if let Err(error) = backend.update(desktop_lyrics_payload(&snapshot)) {
                        state
                            .write()
                            .document_errors
                            .push(format!("desktop lyrics update: {error}"));
                    }
                    *lyrics_backend.borrow_mut() = Some(backend);
                }
            }
        });
        use_effect({
            let mut state = state;
            let lyrics_backend = lyrics_backend.clone();
            move || {
                let snapshot = state.read().clone();
                let mut backend_state = lyrics_backend.borrow_mut();
                let Some(backend) = backend_state.as_mut() else {
                    return;
                };
                if let Err(error) = backend.update(desktop_lyrics_payload(&snapshot)) {
                    state
                        .write()
                        .document_errors
                        .push(format!("desktop lyrics update: {error}"));
                }
            }
        });
    }

    let dismissed = hydrated
        .document(crate::services::announcements::GITHUB_ANNOUNCEMENT_STORAGE_KEY)
        .and_then(|value| value.get("state").unwrap_or(value).as_str())
        .map(|raw| crate::services::announcements::parse_dismissed_fingerprints(Some(raw)))
        .unwrap_or_default();
    use_future({
        let state = state;
        move || {
            let dismissed = dismissed.clone();
            async move {
                let results = crate::services::startup::run_startup_network_checks(
                    crate::services::APP_VERSION,
                    if cfg!(target_arch = "wasm32") {
                        "web"
                    } else {
                        std::env::consts::OS
                    },
                    &dismissed,
                )
                .await;
                let mut state = state;
                let mut guard = state.write();
                if let Some(error) = results.update.error() {
                    guard.document_errors.push(format!("update check: {error}"));
                }
                if let Some(error) = results.announcement.error() {
                    guard
                        .document_errors
                        .push(format!("announcement check: {error}"));
                }
            }
        }
    });

    #[cfg(not(target_arch = "wasm32"))]
    {
        let last_state = use_hook(|| {
            Rc::new(std::cell::RefCell::new(
                crate::ui::state::AppState::from_hydrated(hydrated.clone()),
            ))
        });
        let pending =
            use_hook(|| Rc::new(std::cell::RefCell::new(std::collections::BTreeSet::new())));
        let restored_state = services.read().persisted_restore_state.clone();
        use_effect({
            let mut state = state;
            let last_state = last_state.clone();
            let pending = pending.clone();
            let store = store.clone();
            let restored_state = restored_state.clone();
            move || {
                let current = state.read().clone();
                if let Some(restored) = restored_state.borrow_mut().take() {
                    acknowledge_restored_state(&mut last_state.borrow_mut(), restored);
                }
                let Some(store) = store.as_ref() else {
                    return;
                };
                let persist_result = {
                    let previous = last_state.borrow();
                    let mut pending = pending.borrow_mut();
                    persist_changed_app_state(store, &previous, &current, &mut pending)
                };
                match persist_result {
                    Ok(()) => {
                        let had_writeback_error = current
                            .document_errors
                            .iter()
                            .any(|error| error.starts_with("app state writeback failed:"));
                        *last_state.borrow_mut() = current;
                        if had_writeback_error {
                            state
                                .write()
                                .document_errors
                                .retain(|error| !error.starts_with("app state writeback failed:"));
                        }
                    }
                    Err(error) => {
                        let message = format!(
                            "app state writeback failed; latest values remain pending: {error}"
                        );
                        if !current.document_errors.contains(&message) {
                            state.write().document_errors.push(message);
                            *last_state.borrow_mut() = current;
                        }
                    }
                }
            }
        });
    }

    #[cfg(target_arch = "wasm32")]
    {
        let last_state = use_hook(|| {
            Rc::new(std::cell::RefCell::new(
                crate::ui::state::AppState::from_hydrated(hydrated.clone()),
            ))
        });
        let pending =
            use_hook(|| Rc::new(std::cell::RefCell::new(std::collections::BTreeSet::new())));
        let restored_state = services.read().persisted_restore_state.clone();
        use_effect({
            let mut state = state;
            let last_state = last_state.clone();
            let pending = pending.clone();
            let web_storage = web_storage.clone();
            let restored_state = restored_state.clone();
            move || {
                let current = state.read().clone();
                if let Some(restored) = restored_state.borrow_mut().take() {
                    acknowledge_restored_state(&mut last_state.borrow_mut(), restored);
                }
                let Some(storage) = web_storage.as_ref() else {
                    return;
                };
                let persist_result = {
                    let previous = last_state.borrow();
                    let mut storage = storage.borrow_mut();
                    let mut pending = pending.borrow_mut();
                    persist_web_app_state(&mut storage, &current, &previous, &mut pending)
                };
                match persist_result {
                    Ok(()) => {
                        let had_writeback_error = current
                            .document_errors
                            .iter()
                            .any(|error| error.starts_with("app state writeback failed:"));
                        *last_state.borrow_mut() = current;
                        if had_writeback_error {
                            state
                                .write()
                                .document_errors
                                .retain(|error| !error.starts_with("app state writeback failed:"));
                        }
                    }
                    Err(error) => {
                        let message = format!(
                            "app state writeback failed; latest values remain pending: {error}"
                        );
                        if !current.document_errors.contains(&message) {
                            state.write().document_errors.push(message);
                        }
                    }
                }
            }
        });
    }

    rsx! {
        style { {include_str!("../../assets/app.css")} }
        Router::<Route> {}
    }
}

#[component]
fn Shell() -> Element {
    use crate::playback::session::{MediaCommand, SessionEffect};
    use crate::playback::source_switch::SourceSwitchResolution;
    use crate::ui::components::player::PlayerAction;

    let mut state = crate::ui::state::app_state();
    let services = crate::ui::services::ui_services();
    let sticky_document = state.read().persisted_document("toggle-source").cloned();
    let mut orchestrator =
        use_signal(
            move || crate::playback::orchestrator::PlaybackOrchestrator {
                runtime: crate::playback::runtime::PlaybackRuntime::new(
                    crate::playback::runtime::PlaybackRuntimeConfig::default(),
                )
                .with_persistent_sticky_sources(sticky_document.as_ref()),
            },
        );
    let mut effects = use_signal(Vec::<SessionEffect>::new);
    let mut effect_sequence = use_signal(|| 0_u64);
    let request_id = use_signal(|| orchestrator.read().runtime.state.request_id);
    let request_pending = use_signal(|| false);
    let mut source_switch =
        use_signal(crate::playback::source_switch::SourceSwitchPopoverState::default);

    let on_action: EventHandler<PlayerAction> =
        EventHandler::new(move |action: PlayerAction| match action {
            PlayerAction::PlaySong(song) => start_requested_song(
                state,
                services,
                orchestrator,
                effects,
                effect_sequence,
                request_id,
                request_pending,
                source_switch,
                song,
            ),
            PlayerAction::MediaCommand(MediaCommand::Next) => {
                let rules = crate::domain::dislike_rules::parse_dislike_rules(
                    &state.read().feature.dislike_rules,
                );
                let song = {
                    let mut player = state.read().player.clone();
                    player.next_song(&rules)
                };
                if let Some(song) = song {
                    start_requested_song(
                        state,
                        services,
                        orchestrator,
                        effects,
                        effect_sequence,
                        request_id,
                        request_pending,
                        source_switch,
                        song,
                    );
                }
            }
            PlayerAction::MediaCommand(MediaCommand::Previous) => {
                let rules = crate::domain::dislike_rules::parse_dislike_rules(
                    &state.read().feature.dislike_rules,
                );
                let song = {
                    let mut player = state.read().player.clone();
                    player.previous_song(&rules)
                };
                if let Some(song) = song {
                    start_requested_song(
                        state,
                        services,
                        orchestrator,
                        effects,
                        effect_sequence,
                        request_id,
                        request_pending,
                        source_switch,
                        song,
                    );
                }
            }
            PlayerAction::MediaCommand(command) => {
                let next_effects = {
                    let mut app = state.write();
                    let next_effects =
                        crate::playback::session::apply_media_command(&mut app.player, command);
                    app.sync_player_snapshot();
                    next_effects
                };
                if !next_effects.is_empty() {
                    effects.set(next_effects);
                    effect_sequence.set(effect_sequence() + 1);
                }
            }
            PlayerAction::Seek(time) => {
                let next_effect = state.write().player.seek(time);
                if let Some(next_effect) = next_effect {
                    state.write().sync_player_snapshot();
                    effects.set(vec![next_effect]);
                    effect_sequence.set(effect_sequence() + 1);
                }
            }
            PlayerAction::SetVolume(volume) => {
                let next_effect = {
                    let mut app = state.write();
                    let next_effect = app.player.set_volume(volume);
                    app.sync_player_snapshot();
                    next_effect
                };
                effects.set(vec![next_effect]);
                effect_sequence.set(effect_sequence() + 1);
            }
            PlayerAction::ToggleMute => {
                let next_effect = {
                    let mut app = state.write();
                    let next_effect = app.player.toggle_mute();
                    app.sync_player_snapshot();
                    next_effect
                };
                effects.set(vec![next_effect]);
                effect_sequence.set(effect_sequence() + 1);
            }
            PlayerAction::SetQuality(quality) => {
                let mut app = state.write();
                app.player.set_quality(quality);
                app.sync_player_snapshot();
            }
            PlayerAction::SourceSwitchChoice(choice) => {
                let origin = source_switch.read().origin_song.clone();
                let resolution = source_switch.write().apply_choice(choice);
                let next_song = match resolution {
                    SourceSwitchResolution::UseSticky(candidate) => {
                        let Some(origin) = origin else {
                            return;
                        };
                        let sticky_document = {
                            let mut orchestrator = orchestrator.write();
                            orchestrator
                                .runtime
                                .remember_sticky_source(&origin, *candidate);
                            orchestrator.runtime.sticky_source_document()
                        };
                        if let Some(document) = sticky_document {
                            state
                                .write()
                                .persisted_documents
                                .insert("toggle-source".to_owned(), document);
                        }
                        origin
                    }
                    SourceSwitchResolution::ClearSticky { origin_song, .. } => {
                        let origin = *origin_song;
                        let sticky_document = {
                            let mut orchestrator = orchestrator.write();
                            orchestrator.runtime.clear_sticky_source(&origin);
                            orchestrator.runtime.sticky_source_document()
                        };
                        if let Some(document) = sticky_document {
                            state
                                .write()
                                .persisted_documents
                                .insert("toggle-source".to_owned(), document);
                        }
                        origin
                    }
                    SourceSwitchResolution::Dismissed => return,
                };
                start_requested_song(
                    state,
                    services,
                    orchestrator,
                    effects,
                    effect_sequence,
                    request_id,
                    request_pending,
                    source_switch,
                    next_song,
                );
            }
        });

    let on_audio_event =
        move |event: crate::ui::components::player::audio_element_bridge::AudioElementEvent| {
            let event_kind = event.event.clone();
            let accepted = {
                let mut app = state.write();
                let mut orchestrator = orchestrator.write();
                let accepted = app.player.handle_engine_event(
                    &mut orchestrator,
                    event.request_id,
                    event.event,
                );
                if accepted {
                    app.sync_player_snapshot();
                    match &event_kind {
                        crate::playback::engine::PlaybackEngineEvent::Error { message, .. } => {
                            app.set_error(message.clone());
                        }
                        crate::playback::engine::PlaybackEngineEvent::Playing { .. } => {
                            app.clear_messages();
                        }
                        _ => {}
                    }
                }
                accepted
            };
            if accepted
                && matches!(
                    event_kind,
                    crate::playback::engine::PlaybackEngineEvent::Ended { .. }
                )
            {
                let rules = crate::domain::dislike_rules::parse_dislike_rules(
                    &state.read().feature.dislike_rules,
                );
                let song = {
                    let mut player = state.read().player.clone();
                    player.next_song(&rules)
                };
                if let Some(song) = song {
                    start_requested_song(
                        state,
                        services,
                        orchestrator,
                        effects,
                        effect_sequence,
                        request_id,
                        request_pending,
                        source_switch,
                        song,
                    );
                }
            }
        };

    rsx! {
        main {
            class: "sollin-shell",
            div { class: "shell-layout",
                crate::ui::components::shared::Sidebar {}
                div { class: "shell-main",
                    crate::ui::components::shared::PlayerActionScope {
                        on_action: Some(on_action),
                        Outlet::<Route> {}
                    }
                }
            }
            crate::ui::components::player::PlayerBar {
                on_action: Some(on_action),
                source_switch_state: Some(source_switch()),
            }
            crate::ui::components::player::AudioElement {
                request_id: request_id(),
                effect_sequence: effect_sequence(),
                effects: effects(),
                on_event: on_audio_event,
            }
        }
    }
}

#[component]
fn Home() -> Element {
    rsx! { pages::discovery::Home {} }
}

#[component]
fn Search() -> Element {
    rsx! { pages::discovery::Search {} }
}

#[component]
fn LocalMusic() -> Element {
    rsx! { pages::library::LocalMusicPage {} }
}

#[component]
fn Library() -> Element {
    rsx! { pages::library::LibraryPage {} }
}

#[component]
fn Favorites() -> Element {
    rsx! { pages::library::FavoritesPage {} }
}

#[component]
fn LocalFavorites() -> Element {
    rsx! { pages::library::LocalFavoritesPage {} }
}

#[component]
fn Recent() -> Element {
    rsx! { pages::recent::RecentPage {} }
}

#[component]
fn Downloads() -> Element {
    rsx! { pages::downloads::DownloadsPage {} }
}

#[component]
fn PlaylistDetail(id: String) -> Element {
    rsx! { pages::playlists::PlaylistDetailPage { id: id } }
}

#[component]
fn NeteasePlaylistDetail(id: String) -> Element {
    rsx! { pages::netease::NeteasePlaylistDetailPage { id: id } }
}

#[component]
fn OnlinePlaylistDetail(platform: String, id: String) -> Element {
    rsx! { pages::discovery::OnlinePlaylistDetail { platform: platform, id: id } }
}

#[component]
fn OnlineAlbumDetail(platform: String, id: String) -> Element {
    rsx! { pages::discovery::OnlineAlbumDetail { platform: platform, id: id } }
}

#[component]
fn MyOnlinePlaylistDetail(id: String) -> Element {
    rsx! { pages::playlists::MyOnlinePlaylistDetailPage { id: id } }
}

#[component]
fn NeteaseHome() -> Element {
    rsx! { pages::netease::NeteaseHomePage {} }
}

#[component]
fn PersonalFm() -> Element {
    rsx! { pages::netease::PersonalFmPage {} }
}

#[component]
fn Toplist() -> Element {
    rsx! { pages::discovery::Toplist {} }
}

#[component]
fn ToplistDetail(platform: String, id: String) -> Element {
    rsx! { pages::discovery::ToplistDetail { platform: platform, id: id } }
}

#[component]
fn ArtistDetail(id: String) -> Element {
    rsx! { pages::discovery::ArtistDetail { id: id } }
}

#[component]
fn AlbumDetail(id: String) -> Element {
    rsx! { pages::discovery::AlbumDetail { id: id } }
}

#[component]
fn PlaylistExplore() -> Element {
    rsx! { pages::discovery::PlaylistExplore {} }
}

#[component]
fn DailyRecommend() -> Element {
    rsx! { pages::netease::DailyRecommendPage {} }
}

#[component]
fn Settings() -> Element {
    rsx! { pages::Settings {} }
}
