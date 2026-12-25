//! Application-facing user-library operations.
//!
//! [`crate::library::UserLibraryState`] contains deterministic rules.  This
//! module is the caller boundary used after hydration: it owns persistence,
//! reports failed writes without claiming success, and is the only place where
//! an online-playlist provider is invoked for import/refresh.

use std::fmt::{Display, Formatter};

use serde_json::Value;

use crate::library::{PlaylistUpdate, UserLibraryState};
use crate::model::catalog::{OnlinePlaylist, Playlist};
use crate::model::song::{Platform, Song, SongPlatform};
use crate::services::online_playlist_contract::OnlinePlaylistRefresh;
use crate::services::online_playlist_refresh::refresh_due_online_playlists;
use crate::services::online_playlists::{AutoUpdateSummary, ImportOptions, UpsertAction};

pub const USER_DOCUMENT_NAME: &str = "user";

/// Persistence boundary for the hydrated user document.
///
/// Implementations should make the value visible to the app only after it has
/// been accepted by the host storage facade. A failed write is returned so the
/// caller can surface the failure and retry; the host facade keeps the new
/// value queued while exposing the previous durable document to readers.
pub trait LibraryDocumentStore {
    fn write_document(&mut self, name: &str, value: &Value) -> Result<(), String>;
}

/// Adapter for the native JSON document store.  It queues and flushes the
/// canonical `user` envelope through the existing storage boundary; it does
/// not introduce a second persistence format.
#[cfg(not(target_arch = "wasm32"))]
pub struct JsonLibraryDocumentStore<'a> {
    pub store: &'a crate::local_storage::JsonDocumentStore,
}

#[cfg(not(target_arch = "wasm32"))]
impl LibraryDocumentStore for JsonLibraryDocumentStore<'_> {
    fn write_document(&mut self, name: &str, value: &Value) -> Result<(), String> {
        self.store
            .write(name, value.clone())
            .and_then(|_| self.store.flush_document(name))
            .map_err(|error| error.to_string())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LibraryApplicationError {
    Persistence(String),
    Provider(String),
}

impl Display for LibraryApplicationError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Persistence(message) => {
                write!(formatter, "library persistence failed: {message}")
            }
            Self::Provider(message) => {
                write!(formatter, "online playlist provider failed: {message}")
            }
        }
    }
}

impl std::error::Error for LibraryApplicationError {}

/// Hydrated user-library application service.
#[derive(Debug)]
pub struct LibraryApplication<S> {
    library: UserLibraryState,
    store: S,
}

impl<S: LibraryDocumentStore> LibraryApplication<S> {
    pub fn new(library: UserLibraryState, store: S) -> Self {
        Self { library, store }
    }

    pub fn from_document(document: Option<&Value>, store: S) -> Self {
        Self::new(UserLibraryState::from_document(document), store)
    }

    pub fn library(&self) -> &UserLibraryState {
        &self.library
    }

    /// Adopt a library that an owning transaction has already persisted.
    ///
    /// The caller must have successfully committed the restored user document
    /// to the same durable store used by this application (for example, as
    /// part of a `BackupRestoreTransaction`). This updates the in-memory view
    /// without issuing another write.
    pub fn adopt_persisted_library(&mut self, library: UserLibraryState) {
        self.library = library;
    }

    pub fn is_favorite(&self, song_id: &str, platform: &SongPlatform) -> bool {
        self.library.is_favorite(song_id, platform)
    }

    pub fn into_parts(self) -> (UserLibraryState, S) {
        (self.library, self.store)
    }

    pub fn persist(&mut self) -> Result<(), LibraryApplicationError> {
        Self::persist_library(&mut self.store, &self.library)
    }

    fn persist_library(
        store: &mut S,
        library: &UserLibraryState,
    ) -> Result<(), LibraryApplicationError> {
        store
            .write_document(USER_DOCUMENT_NAME, &library.to_document())
            .map_err(LibraryApplicationError::Persistence)
    }

    fn apply<R>(
        &mut self,
        operation: impl FnOnce(&mut UserLibraryState) -> R,
    ) -> Result<R, LibraryApplicationError> {
        let mut candidate = self.library.clone();
        let result = operation(&mut candidate);
        if candidate == self.library {
            return Ok(result);
        }
        Self::persist_library(&mut self.store, &candidate)?;
        self.library = candidate;
        Ok(result)
    }

    pub fn add_to_favorites(&mut self, song: Song) -> Result<(), LibraryApplicationError> {
        self.apply(|library| library.add_to_favorites(song))
    }

    pub fn remove_from_favorites(
        &mut self,
        song_id: &str,
        platform: &SongPlatform,
    ) -> Result<(), LibraryApplicationError> {
        self.apply(|library| library.remove_from_favorites(song_id, platform))
    }

    pub fn add_to_recently_played(&mut self, song: Song) -> Result<(), LibraryApplicationError> {
        self.apply(|library| library.add_to_recently_played(song))
    }

    pub fn add_to_play_history(&mut self, song: Song) -> Result<(), LibraryApplicationError> {
        self.apply(|library| library.add_to_play_history(song))
    }

    /// Record a successful playback in both lists with one durable write.
    pub fn record_playback(&mut self, song: Song) -> Result<(), LibraryApplicationError> {
        self.apply(|library| {
            library.add_to_recently_played(song.clone());
            library.add_to_play_history(song);
        })
    }

    /// Replace every matching library reference with its refreshed song data.
    /// Existing cover, stream URL and LX metadata remain when the incoming
    /// record omits them, matching the legacy cover-refresh merge behavior.
    pub fn replace_song(&mut self, song: &Song) -> Result<(), LibraryApplicationError> {
        self.apply(|library| {
            let replace_in_list = |songs: &mut [Song]| {
                let mut changed = false;
                for existing in songs {
                    if existing.id != song.id || existing.platform != song.platform {
                        continue;
                    }
                    let mut replacement = song.clone();
                    if replacement.cover.as_deref().unwrap_or_default().is_empty() {
                        replacement.cover = existing.cover.clone();
                    }
                    if replacement.url.as_deref().unwrap_or_default().is_empty() {
                        replacement.url = existing.url.clone();
                    }
                    if replacement.lx.is_none() {
                        replacement.lx = existing.lx.clone();
                    }
                    if replacement != *existing {
                        *existing = replacement;
                        changed = true;
                    }
                }
                changed
            };

            replace_in_list(&mut library.favorites);
            replace_in_list(&mut library.local_favorites);
            replace_in_list(&mut library.recently_played);
            replace_in_list(&mut library.play_history);
            for playlist in library
                .playlists
                .iter_mut()
                .chain(library.local_playlists.iter_mut())
            {
                if !replace_in_list(&mut playlist.songs) {
                    continue;
                }
                playlist.song_count = playlist.songs.len() as u64;
                if playlist.cover.as_deref().unwrap_or_default().is_empty() {
                    playlist.cover = Some(
                        playlist
                            .songs
                            .first()
                            .and_then(|item| item.cover.clone())
                            .unwrap_or_default(),
                    );
                }
            }
        })
    }

    pub fn create_playlist(
        &mut self,
        id: impl Into<String>,
        name: impl Into<String>,
        description: Option<&str>,
        now: impl Into<String>,
    ) -> Result<Playlist, LibraryApplicationError> {
        let id = id.into();
        let name = name.into();
        let now = now.into();
        self.apply(|library| library.create_playlist(id, name, description, now))
    }

    pub fn create_local_playlist(
        &mut self,
        id: impl Into<String>,
        name: impl Into<String>,
        description: Option<&str>,
        now: impl Into<String>,
    ) -> Result<Playlist, LibraryApplicationError> {
        let id = id.into();
        let name = name.into();
        let now = now.into();
        self.apply(|library| library.create_local_playlist(id, name, description, now))
    }

    pub fn update_playlist(
        &mut self,
        playlist_id: &str,
        updates: PlaylistUpdate,
        now: &str,
    ) -> Result<bool, LibraryApplicationError> {
        self.apply(|library| library.update_playlist(playlist_id, updates, now))
    }

    pub fn update_local_playlist(
        &mut self,
        playlist_id: &str,
        updates: PlaylistUpdate,
        now: &str,
    ) -> Result<bool, LibraryApplicationError> {
        self.apply(|library| library.update_local_playlist(playlist_id, updates, now))
    }

    pub fn delete_playlist(&mut self, playlist_id: &str) -> Result<(), LibraryApplicationError> {
        self.apply(|library| library.delete_playlist(playlist_id))
    }

    pub fn delete_local_playlist(
        &mut self,
        playlist_id: &str,
    ) -> Result<(), LibraryApplicationError> {
        self.apply(|library| library.delete_local_playlist(playlist_id))
    }

    pub fn add_to_playlist(
        &mut self,
        playlist_id: &str,
        song: Song,
        now: &str,
    ) -> Result<(), LibraryApplicationError> {
        self.apply(|library| library.add_to_playlist(playlist_id, song, now))
    }

    pub fn add_to_local_playlist(
        &mut self,
        playlist_id: &str,
        song: Song,
        now: &str,
    ) -> Result<(), LibraryApplicationError> {
        self.apply(|library| library.add_to_local_playlist(playlist_id, song, now))
    }

    pub fn remove_from_playlist(
        &mut self,
        playlist_id: &str,
        song_id: &str,
        platform: &SongPlatform,
        now: &str,
    ) -> Result<(), LibraryApplicationError> {
        self.apply(|library| library.remove_from_playlist(playlist_id, song_id, platform, now))
    }

    pub fn remove_from_local_playlist(
        &mut self,
        playlist_id: &str,
        song_id: &str,
        platform: &SongPlatform,
        now: &str,
    ) -> Result<(), LibraryApplicationError> {
        self.apply(|library| {
            library.remove_from_local_playlist(playlist_id, song_id, platform, now)
        })
    }

    pub fn reorder_playlists(
        &mut self,
        from_index: usize,
        to_index: usize,
    ) -> Result<(), LibraryApplicationError> {
        self.apply(|library| library.reorder_playlists(from_index, to_index))
    }

    pub fn reorder_local_playlists(
        &mut self,
        from_index: usize,
        to_index: usize,
    ) -> Result<(), LibraryApplicationError> {
        self.apply(|library| library.reorder_local_playlists(from_index, to_index))
    }

    pub fn reorder_online_playlists(
        &mut self,
        from_index: usize,
        to_index: usize,
    ) -> Result<(), LibraryApplicationError> {
        self.apply(|library| library.reorder_online_playlists(from_index, to_index))
    }

    pub fn move_playlist_between_sections(
        &mut self,
        from_section: &str,
        from_id: &str,
        to_section: &str,
        to_id: &str,
    ) -> Result<bool, LibraryApplicationError> {
        self.apply(|library| {
            library.move_playlist_between_sections(from_section, from_id, to_section, to_id)
        })
    }

    pub fn reorder_playlist_sections(
        &mut self,
        from_index: usize,
        to_index: usize,
    ) -> Result<(), LibraryApplicationError> {
        self.apply(|library| library.reorder_sections(from_index, to_index))
    }

    pub fn upsert_online_playlist(
        &mut self,
        playlist: OnlinePlaylist,
    ) -> Result<UpsertAction, LibraryApplicationError> {
        self.apply(|library| library.upsert_online_playlist(playlist))
    }

    pub fn remove_online_playlist(
        &mut self,
        playlist_id: &str,
    ) -> Result<bool, LibraryApplicationError> {
        self.apply(|library| library.remove_online_playlist(playlist_id))
    }

    pub fn set_online_playlist_auto_update(
        &mut self,
        playlist_id: &str,
        enabled: bool,
    ) -> Result<(), LibraryApplicationError> {
        self.apply(|library| library.set_online_playlist_auto_update(playlist_id, enabled))
    }

    pub fn mark_online_playlist_sync_status(
        &mut self,
        playlist_id: &str,
        ok: bool,
        now_iso: &str,
        error: Option<&str>,
    ) -> Result<(), LibraryApplicationError> {
        self.apply(|library| {
            library.mark_online_playlist_sync_status(playlist_id, ok, now_iso, error)
        })
    }

    pub fn convert_online_playlist_to_local(
        &mut self,
        online_playlist_id: &str,
        songs: &[Song],
        new_playlist_id: &str,
        now: &str,
    ) -> Result<Option<Playlist>, LibraryApplicationError> {
        self.apply(|library| {
            library.convert_online_playlist_to_local(
                online_playlist_id,
                songs,
                new_playlist_id,
                now,
            )
        })
    }

    /// Import one online playlist through the shared S1 refresh contract.
    /// Empty source IDs and missing provider details mirror the legacy `null`
    /// result and do not write a new library document.
    pub async fn import_online_playlist<F: OnlinePlaylistRefresh>(
        &mut self,
        fetcher: &mut F,
        platform: Platform,
        raw_source_id: &str,
        external_type: Option<&str>,
        now_iso: &str,
    ) -> Result<Option<OnlinePlaylist>, LibraryApplicationError> {
        let source_id = raw_source_id.trim();
        if source_id.is_empty() {
            return Ok(None);
        }
        let imported = crate::services::online_playlist_refresh::fetch_imported_online_playlist(
            fetcher,
            platform,
            source_id,
            &ImportOptions {
                external_type: external_type.map(str::to_owned),
                ..ImportOptions::default()
            },
            now_iso,
        )
        .await
        .map_err(LibraryApplicationError::Provider)?;
        let Some(imported) = imported else {
            return Ok(None);
        };
        let stored = imported.playlist;
        self.apply(|library| library.upsert_online_playlist(stored.clone()))?;
        Ok(Some(stored))
    }

    /// Refresh all due online playlists and persist both successes and failure
    /// status.  A provider failure keeps the previous sync timestamp by the
    /// shared refresh rules.
    pub async fn refresh_online_playlists<F: OnlinePlaylistRefresh>(
        &mut self,
        fetcher: &mut F,
        now_ms: f64,
        now_iso: &str,
        force: bool,
    ) -> Result<AutoUpdateSummary, LibraryApplicationError> {
        let mut candidate = self.library.clone();
        let summary =
            refresh_due_online_playlists(fetcher, &mut candidate, now_ms, now_iso, force).await;
        if candidate == self.library {
            return Ok(summary);
        }
        Self::persist_library(&mut self.store, &candidate)?;
        self.library = candidate;
        Ok(summary)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::catalog::PlaylistDetail;
    use crate::model::song::SongPlatform;
    use std::future::Future;
    use std::pin::Pin;

    #[derive(Default)]
    struct MemoryStore {
        writes: Vec<(String, Value)>,
        fail: bool,
    }

    impl LibraryDocumentStore for MemoryStore {
        fn write_document(&mut self, name: &str, value: &Value) -> Result<(), String> {
            if self.fail {
                return Err("disk full".to_owned());
            }
            self.writes.push((name.to_owned(), value.clone()));
            Ok(())
        }
    }

    fn song(id: &str) -> Song {
        Song {
            id: id.to_owned(),
            name: id.to_owned(),
            artist: "artist".to_owned(),
            artists: None,
            album: "album".to_owned(),
            album_id: None,
            duration: 1.0,
            cover: Some(format!("https://cover/{id}")),
            url: Some(format!("https://stream/{id}")),
            lrc: None,
            platform: SongPlatform::Qq,
            quality: None,
            lx: None,
            local_path: None,
            local_folder: None,
            local_file_size: None,
            local_modified_at: None,
            local_track_no: None,
            local_disc_no: None,
            replay_gain: None,
        }
    }

    fn playlist(id: &str) -> Playlist {
        Playlist {
            id: id.to_owned(),
            name: id.to_owned(),
            description: None,
            cover: None,
            creator: None,
            songs: Vec::new(),
            song_count: 0,
            play_count: None,
            platform: None,
            created_at: "2026-12-24T00:00:00.000Z".to_owned(),
            updated_at: "2026-12-24T00:00:00.000Z".to_owned(),
            is_public: false,
        }
    }

    fn online_playlist(last_synced_at: Option<&str>) -> OnlinePlaylist {
        OnlinePlaylist {
            id: "online_qq_42".to_owned(),
            source_id: "42".to_owned(),
            source: Platform::Qq,
            name: "Playlist".to_owned(),
            description: None,
            author: None,
            cover: None,
            songs: Vec::new(),
            song_count: 0,
            imported_at: "2026-12-24T00:00:00.000Z".to_owned(),
            external_type: Some(Some("playlist".to_owned())),
            auto_update: Some(true),
            last_synced_at: last_synced_at.map(|value| Some(value.to_owned())),
            last_sync_error: Some(None),
        }
    }

    struct FixtureFetcher {
        result: Result<Option<PlaylistDetail>, String>,
    }

    impl OnlinePlaylistRefresh for FixtureFetcher {
        fn fetch_detail<'a>(
            &'a mut self,
            _platform: Platform,
            _source_id: &'a str,
        ) -> Pin<Box<dyn Future<Output = Result<Option<PlaylistDetail>, String>> + 'a>> {
            let result = self.result.clone();
            Box::pin(async move { result })
        }
    }

    #[test]
    fn failed_mutation_keeps_the_previous_memory_state() {
        let library = UserLibraryState::default();
        let mut app = LibraryApplication::new(
            library.clone(),
            MemoryStore {
                fail: true,
                ..MemoryStore::default()
            },
        );
        let error = app.add_to_favorites(song("one")).unwrap_err();
        assert!(matches!(error, LibraryApplicationError::Persistence(_)));
        assert_eq!(app.library(), &library);
    }

    #[test]
    fn record_playback_updates_both_lists_with_one_write() {
        let mut app = LibraryApplication::new(UserLibraryState::default(), MemoryStore::default());

        app.record_playback(song("played")).unwrap();

        assert_eq!(app.library().recently_played[0].id, "played");
        assert_eq!(app.library().play_history[0].id, "played");
        assert_eq!(app.store.writes.len(), 1);
        assert_eq!(
            UserLibraryState::from_document(Some(&app.store.writes[0].1)),
            *app.library()
        );
    }

    #[test]
    fn failed_record_playback_does_not_publish_either_list() {
        let original = UserLibraryState::default();
        let mut app = LibraryApplication::new(
            original.clone(),
            MemoryStore {
                fail: true,
                ..MemoryStore::default()
            },
        );

        let error = app.record_playback(song("played")).unwrap_err();

        assert!(matches!(error, LibraryApplicationError::Persistence(_)));
        assert_eq!(app.library(), &original);
    }

    #[test]
    fn adopting_persisted_library_does_not_write_again() {
        let mut app = LibraryApplication::new(UserLibraryState::default(), MemoryStore::default());
        let library = UserLibraryState {
            favorites: vec![song("restored")],
            ..UserLibraryState::default()
        };

        app.adopt_persisted_library(library.clone());

        assert_eq!(app.library(), &library);
        assert!(app.store.writes.is_empty());

        app.add_to_recently_played(song("after-restore")).unwrap();
        assert_eq!(app.library().favorites, library.favorites);
        assert_eq!(app.library().recently_played[0].id, "after-restore");
        assert_eq!(app.store.writes.len(), 1);
        assert_eq!(
            UserLibraryState::from_document(Some(&app.store.writes[0].1)),
            *app.library()
        );
    }

    #[test]
    fn online_playlist_urls_are_stripped_at_hydration_and_write_boundaries() {
        let mut library = UserLibraryState::default();
        library.upsert_online_playlist(OnlinePlaylist {
            id: "online_qq_1".to_owned(),
            source_id: "1".to_owned(),
            source: Platform::Qq,
            name: "one".to_owned(),
            description: None,
            author: None,
            cover: Some("https://example.test/music/api?type=pic&id=1".to_owned()),
            songs: vec![crate::model::catalog::OnlinePlaylistSong {
                id: "s".to_owned(),
                name: "s".to_owned(),
                artist: "a".to_owned(),
                album: "a".to_owned(),
                duration: 1.0,
                cover: Some("https://cover/s".to_owned()),
                url: Some("https://stream/s".to_owned()),
                platform: Platform::Qq,
                types: Vec::new(),
            }],
            song_count: 99,
            imported_at: "now".to_owned(),
            external_type: Some(Some("playlist".to_owned())),
            auto_update: Some(true),
            last_synced_at: Some(Some("now".to_owned())),
            last_sync_error: Some(None),
        });
        let value = library.to_document();
        assert_eq!(
            value["state"]["onlinePlaylists"][0]["songs"][0]["url"],
            Value::Null
        );
        assert_eq!(
            value["state"]["onlinePlaylists"][0]["cover"],
            "https://cover/s"
        );
        let restored = UserLibraryState::from_document(Some(&value));
        assert_eq!(restored.online_playlists[0].songs[0].url, None);
        assert_eq!(restored.online_playlists[0].song_count, 1);
    }

    #[tokio::test]
    async fn import_uses_refresh_contract_and_persists_one_upsert() {
        let detail = PlaylistDetail {
            id: "1".to_owned(),
            name: "one".to_owned(),
            description: String::new(),
            cover: "https://cover/one".to_owned(),
            author: "author".to_owned(),
            play_count: None,
            songs: vec![song("s")],
            platform: Platform::Qq,
        };
        let mut fetcher = FixtureFetcher {
            result: Ok(Some(detail)),
        };
        let mut app = LibraryApplication::new(UserLibraryState::default(), MemoryStore::default());
        let imported = app
            .import_online_playlist(&mut fetcher, Platform::Qq, " 1 ", None, "now")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(imported.source_id, "1");
        assert_eq!(app.library().online_playlists.len(), 1);
        let (_, store) = app.into_parts();
        assert_eq!(store.writes.len(), 1);
        assert_eq!(store.writes[0].0, USER_DOCUMENT_NAME);
    }

    #[test]
    fn move_between_sections_persists_only_a_real_move() {
        let library = UserLibraryState {
            playlists: vec![playlist("custom")],
            local_playlists: vec![playlist("local")],
            ..UserLibraryState::default()
        };
        let original = library.clone();
        let mut app = LibraryApplication::new(library, MemoryStore::default());

        assert!(
            !app.move_playlist_between_sections("custom", "custom", "custom", "custom")
                .unwrap()
        );
        assert!(
            !app.move_playlist_between_sections("custom", "custom", "local", "missing")
                .unwrap()
        );
        assert_eq!(app.library(), &original);
        assert!(app.store.writes.is_empty());

        assert!(
            app.move_playlist_between_sections("custom", "custom", "local", "local")
                .unwrap()
        );
        assert_eq!(app.library().playlists.len(), 0);
        assert_eq!(
            app.library()
                .local_playlists
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            vec!["custom", "local"]
        );
        assert_eq!(app.store.writes.len(), 1);
    }

    #[tokio::test]
    async fn failed_refresh_persists_error_without_advancing_sync_time() {
        let previous = "2026-12-24T00:00:00.000Z";
        let mut app = LibraryApplication::new(
            UserLibraryState {
                online_playlists: vec![online_playlist(Some(previous))],
                ..UserLibraryState::default()
            },
            MemoryStore::default(),
        );
        let mut fetcher = FixtureFetcher {
            result: Err("network down".to_owned()),
        };

        let summary = app
            .refresh_online_playlists(&mut fetcher, 0.0, "2026-12-25T00:00:00.000Z", true)
            .await
            .unwrap();

        assert_eq!(summary.checked, 1);
        assert_eq!(summary.updated, 0);
        assert_eq!(summary.failed, 1);
        assert_eq!(
            app.library().online_playlists[0].last_synced_at,
            Some(Some(previous.to_owned()))
        );
        assert_eq!(
            app.library().online_playlists[0].last_sync_error,
            Some(Some("network down".to_owned()))
        );
        assert_eq!(app.store.writes.len(), 1);
        let persisted = UserLibraryState::from_document(Some(&app.store.writes[0].1));
        assert_eq!(persisted, *app.library());
    }

    #[test]
    fn failed_replacement_keeps_the_previous_memory_state() {
        let original = UserLibraryState {
            favorites: vec![song("one")],
            ..UserLibraryState::default()
        };
        let mut app = LibraryApplication::new(
            original.clone(),
            MemoryStore {
                fail: true,
                ..MemoryStore::default()
            },
        );
        let mut replacement = song("one");
        replacement.name = "Fresh name".to_owned();

        let error = app.replace_song(&replacement).unwrap_err();

        assert!(matches!(error, LibraryApplicationError::Persistence(_)));
        assert_eq!(app.library(), &original);
    }

    #[test]
    fn replacement_updates_all_references_and_playlist_metadata_without_changing_timestamp() {
        let original_song = song("one");
        let old_cover = original_song.cover.clone();
        let old_url = original_song.url.clone();
        let mut original_local_song = song("local-one");
        original_local_song.platform = SongPlatform::Local;
        let playlist = Playlist {
            id: "custom".to_owned(),
            name: "Custom".to_owned(),
            description: None,
            cover: Some("https://playlist/cover".to_owned()),
            creator: None,
            songs: vec![original_song.clone()],
            song_count: 99,
            play_count: None,
            platform: None,
            created_at: "created".to_owned(),
            updated_at: "unchanged".to_owned(),
            is_public: false,
        };
        let local_playlist = Playlist {
            id: "local".to_owned(),
            songs: vec![original_local_song.clone()],
            ..playlist.clone()
        };
        let mut incoming_local_song = original_local_song.clone();
        incoming_local_song.name = "Fresh local name".to_owned();
        let library = UserLibraryState {
            favorites: vec![original_song.clone()],
            local_favorites: vec![original_local_song.clone()],
            playlists: vec![playlist],
            local_playlists: vec![local_playlist],
            recently_played: vec![original_song.clone()],
            play_history: vec![original_song.clone()],
            ..UserLibraryState::default()
        };
        let mut app = LibraryApplication::new(library, MemoryStore::default());
        let mut incoming_song = original_song.clone();
        incoming_song.name = "Fresh name".to_owned();
        incoming_song.cover = None;
        incoming_song.url = None;

        app.replace_song(&incoming_song).unwrap();
        app.replace_song(&incoming_local_song).unwrap();

        let library = app.library();
        assert_eq!(library.favorites[0].name, "Fresh name");
        assert_eq!(library.favorites[0].cover, old_cover);
        assert_eq!(library.favorites[0].url, old_url);
        assert_eq!(library.recently_played[0].name, "Fresh name");
        assert_eq!(library.play_history[0].name, "Fresh name");
        assert_eq!(library.playlists[0].songs[0].name, "Fresh name");
        assert_eq!(library.local_playlists[0].songs[0].name, "Fresh local name");
        assert_eq!(library.playlists[0].song_count, 1);
        assert_eq!(library.local_playlists[0].song_count, 1);
        assert_eq!(library.playlists[0].updated_at, "unchanged");
        assert_eq!(library.local_playlists[0].updated_at, "unchanged");
        assert_eq!(library.local_favorites[0].name, "Fresh local name");
        assert_eq!(app.store.writes.len(), 2);
    }

    #[tokio::test]
    async fn failed_refresh_does_not_publish_candidate_library() {
        let previous = "2026-12-24T00:00:00.000Z";
        let library = UserLibraryState {
            online_playlists: vec![online_playlist(Some(previous))],
            ..UserLibraryState::default()
        };
        let mut app = LibraryApplication::new(
            library.clone(),
            MemoryStore {
                fail: true,
                ..MemoryStore::default()
            },
        );
        let mut fetcher = FixtureFetcher {
            result: Err("network down".to_owned()),
        };

        let error = app
            .refresh_online_playlists(&mut fetcher, 0.0, "2026-12-25T00:00:00.000Z", true)
            .await
            .unwrap_err();

        assert!(matches!(error, LibraryApplicationError::Persistence(_)));
        assert_eq!(app.library(), &library);
    }
}
