//! Reactive application state shared by the Dioxus shell and pages.
//!
//! Pages consume a single [`AppState`] provider so data loaded by services is
//! rendered instead of placeholders.  The state is deliberately plain data;
//! services own the business rules and pages trigger them.

use dioxus::prelude::*;
use std::collections::BTreeMap;

use crate::download::state::DownloadState;
use crate::library::UserLibraryState;
use crate::local_music::state::LocalMusicState;
use crate::lx_source::library::LxSourceLibrary;
use crate::model::netease_auth::NeteaseAuthDocumentState;
use crate::model::player::PlayerState;
use crate::model::song::Song;
use crate::playback::session::PlaybackSession;
use crate::services::hydration::HydratedAppState;
use crate::settings::feature_store::{FeatureState, UiSettingsState};
use crate::settings::source_switch::SourceSwitchSettings;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppState {
    pub feature: FeatureState,
    pub ui: UiSettingsState,
    pub source_switch: SourceSwitchSettings,
    pub library: UserLibraryState,
    pub local_music: LocalMusicState,
    pub download: DownloadState,
    pub auth: NeteaseAuthDocumentState,
    pub lx_library: LxSourceLibrary,
    pub player: PlaybackSession,
    /// Last playback-facing snapshot, kept in sync with `player`.
    pub player_state: PlayerStateSnapshot,
    /// Active page-level notice / error.
    pub notice: Option<String>,
    pub error: Option<String>,
    /// Whether the settings modal is open.
    pub show_settings: bool,
    /// Whether the close confirmation dialog is open.
    pub show_close_dialog: bool,
    /// Hydration failures retained for diagnostics.
    pub document_errors: Vec<String>,
    /// Persisted documents that do not yet have a typed field on [`AppState`].
    /// Keeping the raw JSON here lets services consume their own settings
    /// without making startup skip a successfully read document.
    pub persisted_documents: BTreeMap<String, serde_json::Value>,
}

/// Plain snapshot of the player fields pages render.  Dioxus `PartialEq`
/// derives need owned values; this mirrors `PlayerState` without duplicating
/// the runtime session.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayerStateSnapshot {
    pub current_song: Option<Song>,
    pub playlist: Vec<Song>,
    pub is_playing: bool,
    pub is_loading: bool,
    pub current_time: f64,
    pub duration: f64,
    pub volume: f64,
    pub is_muted: bool,
    pub play_mode: crate::model::player::PlayMode,
    pub queue_len: usize,
}

impl PlayerStateSnapshot {
    pub fn from_session(session: &PlaybackSession) -> Self {
        let state: PlayerState = session.to_player_state();
        Self {
            current_song: state.current_song,
            playlist: state.playlist,
            is_playing: state.is_playing,
            is_loading: state.is_loading,
            current_time: state.current_time,
            duration: state.duration,
            volume: state.volume,
            is_muted: state.is_muted,
            play_mode: state.play_mode,
            queue_len: session.playlist.len(),
        }
    }
}

impl AppState {
    /// Build the shell state from a hydrated document set.
    pub fn from_hydrated(hydrated: HydratedAppState) -> Self {
        let player = PlaybackSession::from_persisted(&hydrated.player);
        let player_state = PlayerStateSnapshot::from_session(&player);
        Self {
            feature: hydrated.feature,
            ui: hydrated.ui,
            source_switch: hydrated.source_switch,
            library: hydrated.library,
            local_music: hydrated.local_music,
            download: hydrated.download,
            auth: hydrated.auth,
            lx_library: hydrated.lx_library,
            player,
            player_state,
            persisted_documents: hydrated.documents,
            document_errors: hydrated.document_errors,
            ..Self::default()
        }
    }

    pub fn persisted_document(&self, name: &str) -> Option<&serde_json::Value> {
        self.persisted_documents.get(name)
    }

    /// Refresh the plain player snapshot after a session mutation.
    pub fn sync_player_snapshot(&mut self) {
        self.player_state = PlayerStateSnapshot::from_session(&self.player);
    }

    pub fn set_notice(&mut self, message: impl Into<String>) {
        self.notice = Some(message.into());
        self.error = None;
    }

    pub fn set_error(&mut self, message: impl Into<String>) {
        self.error = Some(message.into());
    }

    pub fn clear_messages(&mut self) {
        self.notice = None;
        self.error = None;
    }
}

pub type AppStateSignal = Signal<AppState>;

/// Provide the shared [`AppState`] in the current scope.
pub fn provide_app_state() -> AppStateSignal {
    use_context_provider(|| Signal::new(AppState::default()))
}

/// Provide the shared state from hydrated documents.
pub fn provide_app_state_with(hydrated: HydratedAppState) -> AppStateSignal {
    use_context_provider(|| Signal::new(AppState::from_hydrated(hydrated)))
}

/// Read the shared state; returns a local signal when the provider is absent
/// (for example a page rendered in isolation in a test).
pub fn app_state() -> AppStateSignal {
    try_use_context::<AppStateSignal>().unwrap_or_else(|| Signal::new(AppState::default()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::hydration::HydratedAppState;

    #[test]
    fn app_state_from_hydrated_carries_player_and_document_errors() {
        let mut hydrated = HydratedAppState::default();
        hydrated.player.volume = 0.3;
        hydrated.player.playlist = vec![
            serde_json::from_value(serde_json::json!({
                "id": "s1", "name": "Song", "artist": "A", "album": "AL",
                "duration": 1.0, "platform": "netease"
            }))
            .unwrap(),
        ];
        hydrated.document_errors = vec!["ui".to_owned()];
        let state = AppState::from_hydrated(hydrated);
        assert_eq!(state.player.volume, 0.3);
        assert_eq!(state.player_state.queue_len, 1);
        assert_eq!(state.document_errors, vec!["ui".to_owned()]);
    }

    #[test]
    fn app_state_keeps_untyped_hydrated_documents_for_services() {
        let mut hydrated = HydratedAppState::default();
        hydrated.documents.insert(
            "cache-settings".to_owned(),
            serde_json::json!({"maxSize": 42}),
        );

        let state = AppState::from_hydrated(hydrated);
        assert_eq!(
            state.persisted_document("cache-settings").unwrap()["maxSize"],
            42
        );
    }

    #[test]
    fn sync_player_snapshot_reflects_session_changes() {
        let mut state = AppState::default();
        state.player.current_song = Some(
            serde_json::from_value(serde_json::json!({
                "id": "s1", "name": "Song", "artist": "A", "album": "AL",
                "duration": 100.0, "platform": "qq"
            }))
            .unwrap(),
        );
        state.player.status = crate::playback::session::SessionStatus::Playing;
        state.sync_player_snapshot();
        assert!(state.player_state.is_playing);
        assert_eq!(state.player_state.current_song.as_ref().unwrap().id, "s1");
        state.set_error("boom");
        assert_eq!(state.error.as_deref(), Some("boom"));
        state.set_notice("ok");
        assert_eq!(state.notice.as_deref(), Some("ok"));
        assert!(state.error.is_none());
        state.clear_messages();
        assert!(state.notice.is_none());
    }
}
