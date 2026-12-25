//! Application-level backup orchestration.
//!
//! Combines the user library, Netease auth state and LX source library with
//! the schema v1 build/parse/restore rules, and wires the result to both the
//! offline JSON path and the WebDAV path.  Restore is applied only after
//! validation succeeds so a failure never leaves a half-applied state.

use serde_json::{Map, Value, json};
use std::sync::Arc;

use crate::backup::build::build_webdav_backup_data;
use crate::backup::normalize::derive_online_favorites_for_backup;
use crate::backup::normalize::map_platform_to_backup_source;
use crate::backup::parse::{parse_legacy_backup_data, parse_webdav_backup_data};
use crate::backup::restore::{
    map_backup_playlist_to_user_playlist, map_backup_song_to_library_song, merge_library_songs,
    resolve_restore_selection,
};
use crate::backup::summary::{build_summary, get_included_selection};
use crate::backup::{BackupSelectionPatch, NormalizedBackupSelection};
use crate::error::{AppError, AppResult};
use crate::local_storage::JsonDocumentStore;
use crate::lx_source::library::LxSourceLibrary;
use crate::model::backup::{
    BackupOnlinePlaylist, BackupSongRef, LxBackupState, WebDavBackupData, WebDavBackupPayload,
};
use crate::model::catalog::{OnlinePlaylist, OnlinePlaylistSong};
use crate::model::song::{Platform, Song, SongPlatform};

/// The backup contract is deliberately narrower than the complete persisted
/// application state.  Keeping this matrix next to the application service
/// makes the boundary explicit for callers (and prevents a newly persisted
/// field from accidentally becoming part of the public backup format).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BackupFieldPolicy {
    pub field: &'static str,
    pub export: bool,
    pub restore: bool,
    pub lan_snapshot: bool,
}

pub const BACKUP_FIELD_POLICY: [BackupFieldPolicy; 10] = [
    BackupFieldPolicy {
        field: "onlineFavorites",
        export: true,
        restore: true,
        lan_snapshot: false,
    },
    BackupFieldPolicy {
        field: "onlinePlaylists",
        export: true,
        restore: true,
        lan_snapshot: false,
    },
    BackupFieldPolicy {
        field: "neteaseCookie",
        export: true,
        restore: true,
        lan_snapshot: false,
    },
    BackupFieldPolicy {
        field: "lxSources",
        export: true,
        restore: true,
        lan_snapshot: false,
    },
    BackupFieldPolicy {
        field: "localFavoriteSongIds",
        export: false,
        restore: false,
        lan_snapshot: false,
    },
    BackupFieldPolicy {
        field: "localPlaylists",
        export: false,
        restore: false,
        lan_snapshot: false,
    },
    BackupFieldPolicy {
        field: "settings",
        export: false,
        restore: false,
        lan_snapshot: false,
    },
    BackupFieldPolicy {
        field: "webdavConfig",
        export: false,
        restore: false,
        lan_snapshot: false,
    },
    BackupFieldPolicy {
        field: "playbackUrls",
        export: false,
        restore: false,
        lan_snapshot: false,
    },
    BackupFieldPolicy {
        field: "audioFiles",
        export: false,
        restore: false,
        lan_snapshot: false,
    },
];

pub fn backup_field_policy() -> &'static [BackupFieldPolicy] {
    &BACKUP_FIELD_POLICY
}

pub const BACKUP_RESTORE_COMMIT_DOCUMENT: &str = "zbackup-restore-commit";

/// A non-blocking cover-art recovery seam.  Backup restore never performs
/// network requests for artwork itself; the host can schedule the candidates
/// after the durable commit succeeds.
pub trait CoverArtRecoveryHook: Send + Sync {
    fn schedule(&self, songs: Vec<Song>);
}

#[derive(Clone, Default)]
pub struct BackupRestoreHooks {
    pub cover_art: Option<Arc<dyn CoverArtRecoveryHook>>,
}

impl std::fmt::Debug for BackupRestoreHooks {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("BackupRestoreHooks")
            .field("cover_art", &self.cover_art.as_ref().map(|_| "configured"))
            .finish()
    }
}

impl BackupRestoreHooks {
    fn schedule_cover_art(&self, songs: Vec<Song>) {
        if songs.is_empty() {
            return;
        }
        if let Some(hook) = &self.cover_art {
            hook.schedule(songs);
        }
    }
}

/// Auth state owned by the Netease auth store.  `like_song_ids` is the
/// Netease cloud like list, which is distinct from the app-level favorites.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NeteaseAuthState {
    pub is_logged_in: bool,
    pub cookie: Option<String>,
    pub user_data: Option<crate::model::netease_auth::NeteaseUserData>,
    pub like_song_ids: Vec<i64>,
}

/// Result of validating a restored Netease cookie against the account API.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Debug, PartialEq)]
pub enum CookieRestoreOutcome {
    NoCookie,
    Valid {
        account: crate::netease::auth::NeteaseUserAccount,
    },
    Invalid {
        reason: String,
    },
}

#[cfg(not(target_arch = "wasm32"))]
#[allow(async_fn_in_trait)]
pub trait RestoredCookieValidator {
    async fn validate(&self, cookie: Option<&str>) -> CookieRestoreOutcome;
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy, Debug, Default)]
struct NeteaseCookieValidator;

#[cfg(not(target_arch = "wasm32"))]
impl RestoredCookieValidator for NeteaseCookieValidator {
    async fn validate(&self, cookie: Option<&str>) -> CookieRestoreOutcome {
        let Some(cookie) = cookie.map(str::trim).filter(|value| !value.is_empty()) else {
            return CookieRestoreOutcome::NoCookie;
        };
        let auth = crate::netease::auth::NeteaseAuth::new(Some(cookie.to_owned()));
        match auth.validate_cookie().await {
            Ok(account) => CookieRestoreOutcome::Valid { account },
            Err(error) => CookieRestoreOutcome::Invalid {
                reason: error.to_string(),
            },
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn validate_restored_cookie_with<V: RestoredCookieValidator>(
    validator: &V,
    cookie: Option<&str>,
) -> CookieRestoreOutcome {
    validator.validate(cookie).await
}

/// Validate a restored cookie with the Netease account API, matching
/// `restoreNeteaseState` in `backupStrategy.ts`:
/// * empty cookie → logged out, `restored_cookie = false`;
/// * valid account → logged in with user data;
/// * API error or no account → keep the cookie but logged out so the caller can
///   retry verification later.
#[cfg(not(target_arch = "wasm32"))]
pub async fn validate_restored_cookie(
    cookie: Option<&str>,
    _like_song_ids: Vec<i64>,
) -> CookieRestoreOutcome {
    validate_restored_cookie_with(&NeteaseCookieValidator, cookie).await
}

/// Apply the result of [`validate_restored_cookie`] onto the auth state while
/// keeping the restored `like_song_ids`.
#[cfg(not(target_arch = "wasm32"))]
pub fn apply_cookie_validation(
    auth: &mut NeteaseAuthState,
    outcome: CookieRestoreOutcome,
    like_song_ids: Vec<i64>,
) {
    auth.like_song_ids = like_song_ids;
    match outcome {
        CookieRestoreOutcome::Valid { account } => {
            auth.is_logged_in = true;
            auth.user_data = Some(user_from_account(&account));
        }
        CookieRestoreOutcome::NoCookie => {
            auth.cookie = None;
            auth.is_logged_in = false;
            auth.user_data = None;
        }
        CookieRestoreOutcome::Invalid { .. } => {
            auth.is_logged_in = false;
            auth.user_data = None;
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn user_from_account(
    account: &crate::netease::auth::NeteaseUserAccount,
) -> crate::model::netease_auth::NeteaseUserData {
    crate::model::netease_auth::NeteaseUserData::from(account)
}

/// State collected from the user/feature stores for backup and restore.
#[derive(Clone, Debug, Default)]
pub struct BackupAppState {
    pub favorites: Vec<Song>,
    pub online_playlists: Vec<OnlinePlaylist>,
    pub auth: NeteaseAuthState,
    pub lx_library: LxSourceLibrary,
    pub playlist_section_order: Vec<String>,
}

/// Result of applying a restore to in-memory state.
#[derive(Clone, Debug, PartialEq)]
pub struct BackupApplyResult {
    pub selection: NormalizedBackupSelection,
    pub online_favorites_count: usize,
    pub online_playlists_count: usize,
    pub lx_source_count: usize,
    pub restored_cookie: bool,
    pub warnings: Vec<String>,
}

pub struct BackupRestoreTransaction<'store, 'state> {
    store_transaction: crate::local_storage::DocumentTransaction<'store>,
    state: &'state mut BackupAppState,
    candidate: BackupAppState,
    result: BackupApplyResult,
    hooks: BackupRestoreHooks,
    cover_art_songs: Vec<Song>,
}

impl<'store, 'state> BackupRestoreTransaction<'store, 'state> {
    /// Commit every staged application document.  A failed commit leaves the
    /// underlying storage transaction pending, so the caller can repair the
    /// storage and call `commit` again.
    pub fn commit(&mut self) -> AppResult<BackupApplyResult> {
        self.store_transaction
            .commit()
            .map_err(|error| AppError::Storage(error.to_string()))?;
        *self.state = self.candidate.clone();
        self.hooks.schedule_cover_art(self.cover_art_songs.clone());
        Ok(self.result.clone())
    }

    pub fn rollback(&mut self) {
        self.store_transaction.rollback();
    }

    pub fn is_pending(&self) -> bool {
        self.store_transaction.is_pending()
    }
}

/// Derive the Netease cloud-like list from the explicit online favorites
/// payload. Other platforms stay application favorites but are never copied
/// into `auth.like_song_ids`.
pub fn backup_like_song_ids(favorites: &[BackupSongRef]) -> Vec<i64> {
    let mut ids = Vec::new();
    for id in favorites
        .iter()
        .filter(|song| song.source == "wy")
        .filter_map(|song| song.song_id.parse::<i64>().ok())
    {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids
}

/// Metadata helpers replicated from `backupStrategy.ts` so callers do not need
/// to reimplement conversion rules.
pub fn map_song_to_backup_song(song: &Song) -> Option<BackupSongRef> {
    map_song_to_backup_song_at(song, chrono::Utc::now().timestamp_millis() as f64)
}

fn map_song_to_backup_song_at(song: &Song, added_at_ms: f64) -> Option<BackupSongRef> {
    let source = map_platform_to_backup_source(&song.platform)?;
    Some(BackupSongRef {
        source: source.to_owned(),
        song_id: song.id.clone(),
        added_at_ms,
        name: Some(Some(song.name.clone())),
        artist: Some(Some(song.artist.clone())),
        album: Some(Some(song.album.clone())),
        cover: Some(song.cover.clone()),
        duration_ms: (song.duration > 0.0).then_some(Some(song.duration * 1000.0)),
    })
}

fn platform_to_song_platform(platform: &Platform) -> Option<SongPlatform> {
    match platform {
        Platform::Netease => Some(SongPlatform::Netease),
        Platform::Qq => Some(SongPlatform::Qq),
        Platform::Kuwo => Some(SongPlatform::Kuwo),
        Platform::Kugou => Some(SongPlatform::Kugou),
        Platform::Migu => Some(SongPlatform::Migu),
    }
}

pub fn map_online_playlist_song_to_backup_song(song: &OnlinePlaylistSong) -> Option<BackupSongRef> {
    map_online_playlist_song_to_backup_song_at(song, chrono::Utc::now().timestamp_millis() as f64)
}

fn map_online_playlist_song_to_backup_song_at(
    song: &OnlinePlaylistSong,
    added_at_ms: f64,
) -> Option<BackupSongRef> {
    let platform = platform_to_song_platform(&song.platform)?;
    let source = map_platform_to_backup_source(&platform)?;
    Some(BackupSongRef {
        source: source.to_owned(),
        song_id: song.id.clone(),
        added_at_ms,
        name: Some(Some(song.name.clone())),
        artist: Some(Some(song.artist.clone())),
        album: Some(Some(song.album.clone())),
        cover: Some(song.cover.clone()),
        duration_ms: (song.duration > 0.0).then_some(Some(song.duration * 1000.0)),
    })
}

fn normalize_online_playlist_for_backup(
    playlist: &OnlinePlaylist,
    now_ms: f64,
) -> BackupOnlinePlaylist {
    let external_type = playlist
        .external_type
        .as_ref()
        .and_then(|value| value.as_deref())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let external_id =
        (!playlist.source_id.trim().is_empty()).then(|| playlist.source_id.trim().to_owned());
    let external_source = match (&external_type, &external_id) {
        (Some(_), Some(_)) => platform_to_song_platform(&playlist.source)
            .and_then(|platform| map_platform_to_backup_source(&platform))
            .map(str::to_owned),
        _ => None,
    };
    let imported_at = chrono::DateTime::parse_from_rfc3339(&playlist.imported_at)
        .ok()
        .map(|time| time.timestamp_millis() as f64)
        .filter(|timestamp| *timestamp != 0.0)
        .unwrap_or(now_ms);
    let songs = playlist
        .songs
        .iter()
        .filter_map(|song| map_online_playlist_song_to_backup_song_at(song, now_ms))
        .collect();
    BackupOnlinePlaylist {
        id: playlist.id.clone(),
        name: playlist.name.clone(),
        description: Some(playlist.description.clone()),
        songs,
        external_source: external_source.map(Some),
        external_type: external_type.map(Some),
        external_id: external_id.map(Some),
        created_at_ms: imported_at,
        updated_at_ms: imported_at,
    }
}

/// Collect the real user/auth/LX state into a schema v1 backup payload.
pub fn build_backup_app_data(
    state: &BackupAppState,
    selection: Option<&BackupSelectionPatch>,
    app_version: &str,
    platform: &str,
    created_at: &str,
) -> AppResult<WebDavBackupData> {
    let lx_backup: LxBackupState = state.lx_library.export_backup_state();
    let now_ms = chrono::DateTime::parse_from_rfc3339(created_at)
        .map(|time| time.timestamp_millis() as f64)
        .unwrap_or_else(|_| chrono::Utc::now().timestamp_millis() as f64);
    let raw_favorites: Vec<BackupSongRef> = state
        .favorites
        .iter()
        .filter_map(|song| map_song_to_backup_song_at(song, now_ms))
        .collect();
    let online_favorites =
        derive_online_favorites_for_backup(&state.auth.like_song_ids, &raw_favorites, now_ms);
    let online_playlists: Vec<BackupOnlinePlaylist> = state
        .online_playlists
        .iter()
        .map(|playlist| normalize_online_playlist_for_backup(playlist, now_ms))
        .collect();
    let cookie = state
        .auth
        .cookie
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let payload = WebDavBackupPayload {
        local_favorite_song_ids: Vec::new(),
        local_playlists: Vec::new(),
        online_favorites,
        online_playlists,
        settings: Vec::new(),
        netease_cookie: cookie,
        lx_sources: lx_backup.sources,
        active_lx_source_id: lx_backup.active_source_id,
    };
    build_webdav_backup_data(payload, selection, app_version, platform, created_at)
        .map_err(|message| AppError::InvalidInput(message.to_owned()))
}

/// Serialize a backup exactly like `stringifyWebDavBackupData`: refresh the
/// `includedItems` and `summary` fields before pretty-printing.
pub fn stringify_backup(backup: &WebDavBackupData) -> AppResult<String> {
    let mut cloned = backup.clone();
    let selection = crate::backup::summary::get_included_selection(backup);
    let items = crate::backup::BackupItemKey::ORDERED
        .into_iter()
        .filter(|item| match item {
            crate::backup::BackupItemKey::OnlineFavorites => selection.online_favorites,
            crate::backup::BackupItemKey::OnlinePlaylists => selection.online_playlists,
            crate::backup::BackupItemKey::NeteaseCookie => selection.netease_cookie,
            crate::backup::BackupItemKey::LxSources => selection.lx_sources,
        })
        .collect::<Vec<_>>();
    cloned.included_items = Some(Some(items));
    cloned.summary = Some(build_summary(&backup.data));
    serde_json::to_string_pretty(&cloned).map_err(|error| AppError::Parse(error.to_string()))
}

/// Parse offline JSON text.  Accepts both schema v1 and the legacy local
/// backup shape; invalid JSON is an explicit error.
pub fn parse_backup_json(text: &str, now_ms: f64, now_iso: &str) -> AppResult<WebDavBackupData> {
    let value: Value =
        serde_json::from_str(text).map_err(|error| AppError::Parse(error.to_string()))?;
    if value.get("data").is_some() {
        return parse_webdav_backup_data(&value, now_ms, now_iso).map_err(AppError::Parse);
    }
    if let Some(legacy) = parse_legacy_backup_data(&value) {
        return parse_webdav_backup_data(&legacy, now_ms, now_iso).map_err(AppError::Parse);
    }
    parse_webdav_backup_data(&value, now_ms, now_iso).map_err(AppError::Parse)
}

/// Validate a restore request and build the next state without mutating the
/// caller's state.  All conversion errors are reported before anything is
/// committed, which keeps failures atomic from the caller's perspective.
pub fn prepare_restore(
    backup: &WebDavBackupData,
    requested: Option<&BackupSelectionPatch>,
) -> AppResult<NormalizedBackupSelection> {
    resolve_restore_selection(backup, requested)
        .map_err(|message| AppError::InvalidInput(message.to_owned()))
}

/// Apply a restore to the in-memory state.
///
/// The declared contract is preserved: local favorites, local playlists,
/// ordinary settings and WebDAV connection config are never restored by the
/// desktop backup. A restored cookie is deliberately kept logged out until
/// [`validate_restored_cookie`] succeeds at the auth boundary.
pub fn apply_restore(
    backup: &WebDavBackupData,
    requested: Option<&BackupSelectionPatch>,
    state: &mut BackupAppState,
    now_iso: &str,
) -> AppResult<BackupApplyResult> {
    let selection = resolve_restore_selection(backup, requested)
        .map_err(|message| AppError::InvalidInput(message.to_owned()))?;
    let fallback_platform = crate::backup::summary::resolve_backup_fallback_platform(backup);
    let mut candidate = state.clone();

    if selection.lx_sources {
        candidate
            .lx_library
            .restore_backup_state(LxBackupState {
                sources: backup.data.lx_sources.clone(),
                active_source_id: backup.data.active_lx_source_id.clone(),
            })
            .map_err(|_| {
                AppError::InvalidInput("LX 音源恢复失败，请在设置页检查音源状态".to_owned())
            })?;
    }

    let mapped_playlists: Vec<OnlinePlaylist> = backup
        .data
        .online_playlists
        .iter()
        .filter_map(|playlist| {
            map_backup_playlist_to_user_playlist(playlist, fallback_platform.clone(), now_iso)
        })
        .collect();
    let mapped_songs: Vec<Song> = backup
        .data
        .online_favorites
        .iter()
        .filter_map(map_backup_song_to_library_song)
        .collect();

    if selection.online_favorites {
        candidate.favorites = merge_library_songs(&mapped_songs, &candidate.favorites);
        candidate.auth.like_song_ids = backup_like_song_ids(&backup.data.online_favorites);
    }
    let online_playlists_count = mapped_playlists.len();
    if selection.online_playlists {
        candidate.online_playlists = mapped_playlists;
    }
    let restored_cookie = if selection.netease_cookie {
        let cookie = backup
            .data
            .netease_cookie
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        candidate.auth.cookie = cookie.clone();
        candidate.auth.is_logged_in = false;
        candidate.auth.user_data = None;
        false
    } else {
        false
    };

    let online_favorites_count = if selection.online_favorites {
        backup.data.online_favorites.len()
    } else {
        0
    };
    let online_playlists_count = if selection.online_playlists {
        online_playlists_count
    } else {
        0
    };
    let lx_source_count = if selection.lx_sources {
        backup.data.lx_sources.len()
    } else {
        0
    };
    let result = BackupApplyResult {
        selection,
        online_favorites_count,
        online_playlists_count,
        lx_source_count,
        restored_cookie,
        warnings: Vec::new(),
    };
    *state = candidate;
    Ok(result)
}

fn read_document_or_default(
    store: &JsonDocumentStore,
    name: &str,
    default: Value,
) -> AppResult<Value> {
    match store
        .read(name)
        .map_err(|error| AppError::Storage(error.to_string()))?
    {
        Some(value) => Ok(value),
        None => Ok(default),
    }
}

fn patch_document_state(document: Value, update: impl FnOnce(&mut Map<String, Value>)) -> Value {
    let mut root = document.as_object().cloned().unwrap_or_default();
    if let Some(state) = root.get_mut("state").and_then(Value::as_object_mut) {
        update(state);
        return Value::Object(root);
    }
    update(&mut root);
    Value::Object(root)
}

fn auth_document_value(
    store: &JsonDocumentStore,
    candidate: &BackupAppState,
    result: &BackupApplyResult,
    now_iso: &str,
) -> AppResult<Value> {
    let document = read_document_or_default(store, "auth", json!({"state": {}, "version": 0}))?;
    Ok(patch_document_state(document, |state| {
        if result.selection.online_favorites {
            state.insert(
                "likeSongIds".to_owned(),
                json!(&candidate.auth.like_song_ids),
            );
        }
        if result.selection.netease_cookie {
            state.insert("cookie".to_owned(), json!(&candidate.auth.cookie));
            state.insert(
                "isLoggedIn".to_owned(),
                Value::Bool(candidate.auth.is_logged_in),
            );
            state.insert("userData".to_owned(), json!(&candidate.auth.user_data));
            state.insert("loginExpireTime".to_owned(), Value::Null);
            state.insert(
                "lastLoginTime".to_owned(),
                json!(
                    chrono::DateTime::parse_from_rfc3339(now_iso)
                        .map(|time| time.timestamp_millis())
                        .unwrap_or_else(|_| chrono::Utc::now().timestamp_millis())
                ),
            );
            state.insert(
                "loginType".to_owned(),
                candidate
                    .auth
                    .cookie
                    .as_ref()
                    .map_or(Value::Null, |_| json!("cookie")),
            );
            state.insert(
                "dailyRecommend".to_owned(),
                json!({"timestamp": null, "songs": []}),
            );
            state.insert(
                "userPlaylists".to_owned(),
                json!({
                    "userId": candidate.auth.user_data.as_ref().map_or(0, |user| user.user_id),
                    "playlists": [],
                    "createdPlaylists": [],
                    "collectedPlaylists": [],
                    "lastUpdated": null
                }),
            );
        }
    }))
}

fn user_document_value(
    store: &JsonDocumentStore,
    candidate: &BackupAppState,
    result: &BackupApplyResult,
) -> AppResult<Value> {
    let document = read_document_or_default(store, "user", json!({"state": {}, "version": 0}))?;
    let favorites = serde_json::to_value(&candidate.favorites)
        .map_err(|error| AppError::Parse(error.to_string()))?;
    let playlists = serde_json::to_value(&candidate.online_playlists)
        .map_err(|error| AppError::Parse(error.to_string()))?;
    Ok(patch_document_state(document, |state| {
        if result.selection.online_favorites {
            state.insert("favorites".to_owned(), favorites);
        }
        if result.selection.online_playlists {
            state.insert("onlinePlaylists".to_owned(), playlists);
        }
    }))
}

fn cover_art_recovery_songs(candidate: &BackupAppState, result: &BackupApplyResult) -> Vec<Song> {
    let favorites = result.selection.online_favorites.then(|| {
        candidate
            .favorites
            .iter()
            .filter(|song| song.cover.is_none())
            .cloned()
    });
    let playlists = result.selection.online_playlists.then(|| {
        candidate
            .online_playlists
            .iter()
            .flat_map(online_playlist_to_songs)
            .filter(|song| song.cover.is_none())
            .collect::<Vec<_>>()
    });
    favorites
        .into_iter()
        .flatten()
        .chain(playlists.into_iter().flatten())
        .collect()
}

/// Stage a selective restore in the same storage transaction used by the
/// application write-back facade.  The in-memory state is changed only after
/// the durable commit succeeds.
pub fn begin_restore_transaction<'store, 'state>(
    store: &'store JsonDocumentStore,
    backup: &WebDavBackupData,
    requested: Option<&BackupSelectionPatch>,
    state: &'state mut BackupAppState,
    now_iso: &str,
    hooks: BackupRestoreHooks,
) -> AppResult<BackupRestoreTransaction<'store, 'state>> {
    let mut candidate = state.clone();
    let result = apply_restore(backup, requested, &mut candidate, now_iso)?;
    stage_restore_transaction(store, state, candidate, result, now_iso, hooks)
}

fn stage_restore_transaction<'store, 'state>(
    store: &'store JsonDocumentStore,
    state: &'state mut BackupAppState,
    candidate: BackupAppState,
    result: BackupApplyResult,
    now_iso: &str,
    hooks: BackupRestoreHooks,
) -> AppResult<BackupRestoreTransaction<'store, 'state>> {
    let mut store_transaction = store.begin_transaction();
    if result.selection.online_favorites || result.selection.online_playlists {
        store_transaction
            .stage_write("user", user_document_value(store, &candidate, &result)?)
            .map_err(|error| AppError::Storage(error.to_string()))?;
    }
    if result.selection.online_favorites || result.selection.netease_cookie {
        store_transaction
            .stage_write(
                "auth",
                auth_document_value(store, &candidate, &result, now_iso)?,
            )
            .map_err(|error| AppError::Storage(error.to_string()))?;
    }
    if result.selection.lx_sources {
        store_transaction
            .stage_write("lx-source-config", candidate.lx_library.to_persisted())
            .map_err(|error| AppError::Storage(error.to_string()))?;
    }
    let included_items = serde_json::to_value(result.selection.selected_items())
        .map_err(|error| AppError::Parse(error.to_string()))?;
    store_transaction
        .stage_write(
            BACKUP_RESTORE_COMMIT_DOCUMENT,
            json!({"schemaVersion": 1, "completedAt": now_iso, "includedItems": included_items}),
        )
        .map_err(|error| AppError::Storage(error.to_string()))?;

    let cover_art_songs = cover_art_recovery_songs(&candidate, &result);
    Ok(BackupRestoreTransaction {
        store_transaction,
        state,
        candidate,
        result,
        hooks,
        cover_art_songs,
    })
}

/// Stage and commit a restore atomically.  Use [`begin_restore_transaction`]
/// when the caller needs a retry/rollback handle after a storage failure.
pub fn restore_to_store(
    store: &JsonDocumentStore,
    backup: &WebDavBackupData,
    requested: Option<&BackupSelectionPatch>,
    state: &mut BackupAppState,
    now_iso: &str,
    hooks: BackupRestoreHooks,
) -> AppResult<BackupApplyResult> {
    begin_restore_transaction(store, backup, requested, state, now_iso, hooks)?.commit()
}

pub fn last_restore_commit(store: &JsonDocumentStore) -> AppResult<Option<Value>> {
    store
        .read_successful(BACKUP_RESTORE_COMMIT_DOCUMENT)
        .map_err(|error| AppError::Storage(error.to_string()))
}

/// Restore in memory and verify a selected Netease cookie before reporting a
/// logged-in result.  The network call is isolated at this boundary; parsing,
/// mapping and document staging remain deterministic and synchronous.
#[cfg(not(target_arch = "wasm32"))]
pub async fn apply_restore_with_cookie_verification(
    backup: &WebDavBackupData,
    requested: Option<&BackupSelectionPatch>,
    state: &mut BackupAppState,
    now_iso: &str,
) -> AppResult<BackupApplyResult> {
    let mut candidate = state.clone();
    let mut result = apply_restore(backup, requested, &mut candidate, now_iso)?;
    if !result.selection.netease_cookie {
        *state = candidate;
        return Ok(result);
    }
    let outcome = validate_restored_cookie(
        candidate.auth.cookie.as_deref(),
        candidate.auth.like_song_ids.clone(),
    )
    .await;
    let reason = match &outcome {
        CookieRestoreOutcome::Invalid { reason } => Some(reason.clone()),
        _ => None,
    };
    let like_song_ids = candidate.auth.like_song_ids.clone();
    apply_cookie_validation(&mut candidate.auth, outcome, like_song_ids);
    result.restored_cookie = candidate.auth.is_logged_in;
    if let Some(reason) = reason {
        result
            .warnings
            .push(format!("网易云 Cookie 校验失败：{reason}"));
    }
    *state = candidate;
    Ok(result)
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn restore_to_store_with_cookie_verification(
    store: &JsonDocumentStore,
    backup: &WebDavBackupData,
    requested: Option<&BackupSelectionPatch>,
    state: &mut BackupAppState,
    now_iso: &str,
    hooks: BackupRestoreHooks,
) -> AppResult<BackupApplyResult> {
    restore_to_store_with_cookie_validator(
        store,
        backup,
        requested,
        state,
        now_iso,
        hooks,
        &NeteaseCookieValidator,
    )
    .await
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn restore_to_store_with_cookie_validator<V: RestoredCookieValidator>(
    store: &JsonDocumentStore,
    backup: &WebDavBackupData,
    requested: Option<&BackupSelectionPatch>,
    state: &mut BackupAppState,
    now_iso: &str,
    hooks: BackupRestoreHooks,
    validator: &V,
) -> AppResult<BackupApplyResult> {
    let mut candidate = state.clone();
    let mut result = apply_restore(backup, requested, &mut candidate, now_iso)?;
    if !result.selection.netease_cookie {
        return stage_restore_transaction(store, state, candidate, result, now_iso, hooks)?
            .commit();
    }
    let outcome = validate_restored_cookie_with(validator, candidate.auth.cookie.as_deref()).await;
    let reason = match &outcome {
        CookieRestoreOutcome::Invalid { reason } => Some(reason.clone()),
        _ => None,
    };
    let like_song_ids = candidate.auth.like_song_ids.clone();
    apply_cookie_validation(&mut candidate.auth, outcome, like_song_ids);
    result.restored_cookie = candidate.auth.is_logged_in;
    if let Some(reason) = reason {
        result
            .warnings
            .push(format!("网易云 Cookie 校验失败：{reason}"));
    }
    stage_restore_transaction(store, state, candidate, result, now_iso, hooks)?.commit()
}

/// Offline JSON export for the settings page.
pub fn export_backup_json(
    state: &BackupAppState,
    selection: Option<&BackupSelectionPatch>,
    app_version: &str,
    platform: &str,
    created_at: &str,
) -> AppResult<String> {
    let backup = build_backup_app_data(state, selection, app_version, platform, created_at)?;
    stringify_backup(&backup)
}

/// Offline JSON import.
pub fn import_backup_json(
    text: &str,
    requested: Option<&BackupSelectionPatch>,
    state: &mut BackupAppState,
    now_ms: f64,
    now_iso: &str,
) -> AppResult<BackupApplyResult> {
    let backup = parse_backup_json(text, now_ms, now_iso)?;
    apply_restore(&backup, requested, state, now_iso)
}

pub fn import_backup_json_to_store(
    store: &JsonDocumentStore,
    text: &str,
    requested: Option<&BackupSelectionPatch>,
    state: &mut BackupAppState,
    now_ms: f64,
    now_iso: &str,
    hooks: BackupRestoreHooks,
) -> AppResult<BackupApplyResult> {
    let backup = parse_backup_json(text, now_ms, now_iso)?;
    restore_to_store(store, &backup, requested, state, now_iso, hooks)
}

#[cfg(not(target_arch = "wasm32"))]
/// WebDAV upload of the current state.
#[allow(clippy::too_many_arguments)]
pub async fn upload_backup_webdav(
    store: &crate::local_storage::JsonDocumentStore,
    client: &reqwest::Client,
    config: &crate::model::backup::WebDavBackupConfig,
    file_name: &str,
    state: &BackupAppState,
    selection: Option<&BackupSelectionPatch>,
    app_version: &str,
    platform: &str,
    created_at: &str,
) -> AppResult<WebDavBackupData> {
    let backup = build_backup_app_data(state, selection, app_version, platform, created_at)?;
    let service = crate::backup::webdav::WebDavBackupService::new(store, client);
    service
        .upload_backup_data(config, file_name, &backup)
        .await?;
    Ok(backup)
}

#[cfg(not(target_arch = "wasm32"))]
/// WebDAV download + parse + selective restore.
#[allow(clippy::too_many_arguments)]
pub async fn restore_backup_webdav(
    store: &crate::local_storage::JsonDocumentStore,
    client: &reqwest::Client,
    config: &crate::model::backup::WebDavBackupConfig,
    file: &crate::webdav::WebDavRemoteFile,
    requested: Option<&BackupSelectionPatch>,
    state: &mut BackupAppState,
    now_iso: &str,
) -> AppResult<BackupApplyResult> {
    let service = crate::backup::webdav::WebDavBackupService::new(store, client);
    let content = service.download_backup(config, file).await?;
    let now_ms = chrono::DateTime::parse_from_rfc3339(now_iso)
        .map(|time| time.timestamp_millis() as f64)
        .unwrap_or_else(|_| chrono::Utc::now().timestamp_millis() as f64);
    let backup = parse_backup_json(&content, now_ms, now_iso)?;
    restore_to_store_with_cookie_verification(
        store,
        &backup,
        requested,
        state,
        now_iso,
        BackupRestoreHooks::default(),
    )
    .await
}

/// Count entries in a backup for UI summary badges.
pub fn backup_entry_count(backup: &WebDavBackupData) -> u64 {
    let summary = backup
        .summary
        .clone()
        .unwrap_or_else(|| build_summary(&backup.data));
    summary.online_favorites_count
        + summary.online_playlists_count
        + summary.lx_source_count
        + u64::from(summary.has_netease_cookie)
}

/// The available selection derived from the backup envelope.
pub fn backup_selection(backup: &WebDavBackupData) -> NormalizedBackupSelection {
    let available = get_included_selection(backup);
    NormalizedBackupSelection {
        online_favorites: available.online_favorites,
        online_playlists: available.online_playlists,
        netease_cookie: available.netease_cookie,
        lx_sources: available.lx_sources,
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::backup::BackupItemKey;
    use crate::backup::webdav::WebDavBackupService;
    use crate::local_storage::JsonDocumentStore;
    use crate::lx_source::library::{LxManagedSource, LxSourceScriptInfo};
    use crate::model::backup::WebDavBackupConfig;
    use reqwest::Client;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn field_policy_keeps_sensitive_and_local_fields_out_of_backup_and_lan() {
        let policy = backup_field_policy();
        let local = policy
            .iter()
            .find(|item| item.field == "localPlaylists")
            .unwrap();
        assert!(!local.export && !local.restore && !local.lan_snapshot);
        let cookie = policy
            .iter()
            .find(|item| item.field == "neteaseCookie")
            .unwrap();
        assert!(cookie.export && cookie.restore && !cookie.lan_snapshot);
    }

    #[test]
    fn like_ids_only_include_netease_favorites_and_are_sorted_unique() {
        let favorites = vec![
            BackupSongRef {
                source: "tx".into(),
                song_id: "1".into(),
                added_at_ms: 0.0,
                name: None,
                artist: None,
                album: None,
                cover: None,
                duration_ms: None,
            },
            BackupSongRef {
                source: "wy".into(),
                song_id: "2".into(),
                added_at_ms: 0.0,
                name: None,
                artist: None,
                album: None,
                cover: None,
                duration_ms: None,
            },
            BackupSongRef {
                source: "wy".into(),
                song_id: "2".into(),
                added_at_ms: 0.0,
                name: None,
                artist: None,
                album: None,
                cover: None,
                duration_ms: None,
            },
            BackupSongRef {
                source: "wy".into(),
                song_id: "bad".into(),
                added_at_ms: 0.0,
                name: None,
                artist: None,
                album: None,
                cover: None,
                duration_ms: None,
            },
        ];
        assert_eq!(backup_like_song_ids(&favorites), vec![2]);
    }

    #[derive(Default)]
    struct RecordingCoverHook(std::sync::Mutex<Vec<Song>>);

    impl CoverArtRecoveryHook for RecordingCoverHook {
        fn schedule(&self, songs: Vec<Song>) {
            self.0.lock().unwrap().extend(songs);
        }
    }

    #[test]
    fn restore_to_store_commits_documents_and_runs_cover_hook_after_commit() {
        let (store, root) = store();
        let source = state();
        let backup = build_backup_app_data(
            &source,
            Some(&BackupSelectionPatch {
                online_favorites: Some(true),
                online_playlists: Some(false),
                netease_cookie: Some(false),
                lx_sources: Some(false),
            }),
            "1.3.8",
            "linux",
            "2026-12-24T00:00:00.000Z",
        )
        .unwrap();
        let hook = Arc::new(RecordingCoverHook::default());
        let mut target = BackupAppState::default();
        let result = restore_to_store(
            &store,
            &backup,
            None,
            &mut target,
            "2026-12-24T00:01:00.000Z",
            BackupRestoreHooks {
                cover_art: Some(hook.clone()),
            },
        )
        .unwrap();
        assert_eq!(result.online_favorites_count, 2);
        assert_eq!(target.favorites.len(), 2);
        assert!(store.read_successful("user").unwrap().is_some());
        assert_eq!(
            last_restore_commit(&store).unwrap().unwrap()["schemaVersion"],
            1
        );
        assert_eq!(hook.0.lock().unwrap().len(), 1);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn invalid_lx_source_aborts_the_entire_restore_before_state_or_documents_change() {
        let (store, root) = store();
        store
            .write_immediate("user", json!({"state": {"favorites": []}, "version": 0}))
            .unwrap();
        store
            .write_immediate("auth", json!({"state": {"cookie": "old=1"}, "version": 0}))
            .unwrap();
        let user_before = store.read_successful("user").unwrap();
        let auth_before = store.read_successful("auth").unwrap();

        let mut backup =
            build_backup_app_data(&state(), None, "1.3.8", "linux", "2026-12-24T00:00:00.000Z")
                .unwrap();
        backup.data.lx_sources[0].info.raw_script.clear();
        let mut target = BackupAppState::default();

        let result = apply_restore(&backup, None, &mut target, "2026-12-24T00:01:00.000Z");
        assert!(matches!(result, Err(AppError::InvalidInput(_))));
        assert!(target.favorites.is_empty());
        assert!(target.online_playlists.is_empty());
        assert!(target.auth.cookie.is_none());
        assert!(target.lx_library.sources().is_empty());

        assert!(matches!(
            begin_restore_transaction(
                &store,
                &backup,
                None,
                &mut target,
                "2026-12-24T00:01:00.000Z",
                BackupRestoreHooks::default(),
            ),
            Err(AppError::InvalidInput(_))
        ));
        assert_eq!(store.read_successful("user").unwrap(), user_before);
        assert_eq!(store.read_successful("auth").unwrap(), auth_before);
        assert!(last_restore_commit(&store).unwrap().is_none());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn storage_commit_failure_restores_earlier_documents_and_keeps_memory_unchanged() {
        let (store, root) = store();
        store
            .write_immediate(
                "user",
                json!({"state": {"favorites": ["old"]}, "version": 0}),
            )
            .unwrap();
        store
            .write_immediate("auth", json!({"state": {"cookie": "old=1"}, "version": 0}))
            .unwrap();
        let user_before = store.read_successful("user").unwrap();
        let auth_before = store.read_successful("auth").unwrap();
        std::fs::create_dir_all(root.join("store/lx-source-config.json")).unwrap();

        let backup =
            build_backup_app_data(&state(), None, "1.3.8", "linux", "2026-12-24T00:00:00.000Z")
                .unwrap();
        let mut target = BackupAppState::default();
        let result = begin_restore_transaction(
            &store,
            &backup,
            None,
            &mut target,
            "2026-12-24T00:01:00.000Z",
            BackupRestoreHooks::default(),
        )
        .unwrap()
        .commit();

        assert!(matches!(result, Err(AppError::Storage(_))));
        assert_eq!(store.read_successful("user").unwrap(), user_before);
        assert_eq!(store.read_successful("auth").unwrap(), auth_before);
        let restarted_store = JsonDocumentStore::new(&root);
        assert_eq!(
            restarted_store.read_successful("user").unwrap(),
            user_before
        );
        assert_eq!(
            restarted_store.read_successful("auth").unwrap(),
            auth_before
        );
        assert!(last_restore_commit(&store).unwrap().is_none());
        assert!(target.favorites.is_empty());
        assert!(target.online_playlists.is_empty());
        assert_eq!(store.pending("user"), None);
        assert_eq!(store.pending("auth"), None);
        assert_eq!(store.pending(BACKUP_RESTORE_COMMIT_DOCUMENT), None);
        std::fs::remove_dir_all(root).unwrap();
    }

    fn store() -> (JsonDocumentStore, std::path::PathBuf) {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("sollin-backup-service-{unique}"));
        std::fs::create_dir_all(&root).unwrap();
        (JsonDocumentStore::new(&root), root)
    }

    fn song(id: &str, platform: SongPlatform) -> Song {
        Song {
            id: id.to_owned(),
            name: format!("Song {id}"),
            artist: "Artist".to_owned(),
            artists: None,
            album: "Album".to_owned(),
            album_id: None,
            duration: 180.0,
            cover: Some("https://example.test/cover.jpg".to_owned()),
            url: None,
            lrc: None,
            platform,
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

    fn lx_source(id: &str) -> LxManagedSource {
        let mut source = LxManagedSource::new_url(
            id,
            "https://example.test/source.js",
            format!("/tmp/{id}.js"),
            LxSourceScriptInfo {
                name: "Source".to_owned(),
                description: String::new(),
                author: "author".to_owned(),
                homepage: String::new(),
                version: "2.0.0".to_owned(),
            },
            1_700_000_000_000,
            "/* @name Source */",
        );
        source.is_active = true;
        source
    }

    fn state() -> BackupAppState {
        let mut lx_library = LxSourceLibrary::new();
        lx_library.add_source(lx_source("src-1")).unwrap();
        let playlist = OnlinePlaylist {
            id: "online_qq_42".to_owned(),
            source_id: "42".to_owned(),
            source: Platform::Qq,
            name: "Playlist".to_owned(),
            description: Some("desc".to_owned()),
            author: None,
            cover: Some("https://example.test/cover.jpg".to_owned()),
            songs: vec![OnlinePlaylistSong {
                id: "s1".to_owned(),
                name: "Song 1".to_owned(),
                artist: "Artist".to_owned(),
                album: "Album".to_owned(),
                duration: 180.0,
                cover: None,
                url: None,
                platform: Platform::Qq,
                types: vec!["128k".to_owned()],
            }],
            song_count: 1,
            imported_at: "2026-12-24T00:00:00.000Z".to_owned(),
            external_type: Some(Some("playlist".to_owned())),
            auto_update: Some(true),
            last_synced_at: None,
            last_sync_error: None,
        };
        BackupAppState {
            favorites: vec![song("1", SongPlatform::Qq)],
            online_playlists: vec![playlist],
            auth: NeteaseAuthState {
                is_logged_in: true,
                cookie: Some("MUSIC_U=token".to_owned()),
                user_data: None,
                like_song_ids: vec![1],
            },
            lx_library,
            playlist_section_order: vec!["custom".into(), "local".into(), "online".into()],
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn cookie_validation_maps_outcomes_without_inventing_login() {
        let mut auth = NeteaseAuthState {
            is_logged_in: true,
            cookie: Some("old=1".to_owned()),
            user_data: None,
            like_song_ids: vec![9],
        };
        apply_cookie_validation(&mut auth, CookieRestoreOutcome::NoCookie, vec![1, 2]);
        assert!(!auth.is_logged_in);
        assert!(auth.cookie.is_none());
        assert_eq!(auth.like_song_ids, vec![1, 2]);

        let mut auth = NeteaseAuthState {
            cookie: Some("MUSIC_U=expired".to_owned()),
            is_logged_in: true,
            ..NeteaseAuthState::default()
        };
        apply_cookie_validation(
            &mut auth,
            CookieRestoreOutcome::Invalid {
                reason: "boom".to_owned(),
            },
            vec![3],
        );
        assert!(!auth.is_logged_in);
        assert!(auth.user_data.is_none());
        assert_eq!(auth.cookie.as_deref(), Some("MUSIC_U=expired"));
        assert_eq!(auth.like_song_ids, vec![3]);

        let mut auth = NeteaseAuthState::default();
        apply_cookie_validation(
            &mut auth,
            CookieRestoreOutcome::Valid {
                account: crate::netease::auth::NeteaseUserAccount {
                    user_id: 42,
                    nickname: "User".to_owned(),
                    avatar_url: "https://example.test/a.jpg".to_owned(),
                    signature: String::new(),
                    vip_type: 0,
                },
            },
            vec![5],
        );
        assert!(auth.is_logged_in);
        assert_eq!(auth.user_data.unwrap().user_id, 42);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn invalid_cookie_result_commits_logged_out_state_and_cloud_likes_atomically() {
        let (store, root) = store();
        store
            .write_immediate(
                "auth",
                json!({
                    "state": {
                        "loginExpireTime": 99,
                        "lastLoginTime": 98,
                        "dailyRecommend": {"timestamp": 97, "songs": ["old"]},
                        "userPlaylists": {
                            "userId": 96,
                            "playlists": ["old"],
                            "createdPlaylists": ["old"],
                            "collectedPlaylists": ["old"],
                            "lastUpdated": 95
                        }
                    },
                    "version": 0
                }),
            )
            .unwrap();
        let backup = build_backup_app_data(
            &state(),
            Some(&BackupSelectionPatch {
                online_favorites: Some(true),
                online_playlists: Some(false),
                netease_cookie: Some(true),
                lx_sources: Some(false),
            }),
            "1.3.8",
            "linux",
            "2026-12-24T00:00:00.000Z",
        )
        .unwrap();
        let mut target = BackupAppState::default();
        let mut candidate = target.clone();
        let mut result =
            apply_restore(&backup, None, &mut candidate, "2026-12-24T00:01:00.000Z").unwrap();
        let like_song_ids = candidate.auth.like_song_ids.clone();
        apply_cookie_validation(
            &mut candidate.auth,
            CookieRestoreOutcome::Invalid {
                reason: "expired".to_owned(),
            },
            like_song_ids,
        );
        result
            .warnings
            .push("网易云 Cookie 校验失败：expired".to_owned());
        let result = stage_restore_transaction(
            &store,
            &mut target,
            candidate,
            result,
            "2026-12-24T00:01:00.000Z",
            BackupRestoreHooks::default(),
        )
        .unwrap()
        .commit()
        .unwrap();

        assert!(!result.restored_cookie);
        assert_eq!(result.warnings, vec!["网易云 Cookie 校验失败：expired"]);
        assert_eq!(target.auth.cookie.as_deref(), Some("MUSIC_U=token"));
        assert!(!target.auth.is_logged_in);
        assert_eq!(target.auth.like_song_ids, vec![1]);
        let auth = store.read_successful("auth").unwrap().unwrap();
        assert_eq!(auth["state"]["cookie"], "MUSIC_U=token");
        assert_eq!(auth["state"]["isLoggedIn"], false);
        assert_eq!(auth["state"]["likeSongIds"], json!([1]));
        assert_eq!(auth["state"]["loginExpireTime"], Value::Null);
        assert_eq!(auth["state"]["lastLoginTime"], 1_798_070_460_000i64);
        assert_eq!(
            auth["state"]["dailyRecommend"],
            json!({"timestamp": null, "songs": []})
        );
        assert_eq!(
            auth["state"]["userPlaylists"],
            json!({
                "userId": 0,
                "playlists": [],
                "createdPlaylists": [],
                "collectedPlaylists": [],
                "lastUpdated": null
            })
        );
        assert_eq!(
            last_restore_commit(&store).unwrap().unwrap()["includedItems"],
            json!(["onlineFavorites", "neteaseCookie"])
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn export_builds_schema_v1_with_selection_and_round_trips_through_import() {
        let state = state();
        let json =
            export_backup_json(&state, None, "1.3.8", "linux", "2026-12-24T00:00:00.000Z").unwrap();
        let parsed: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["schemaVersion"], 1);
        assert_eq!(parsed["createdAt"], "2026-12-24T00:00:00.000Z");
        assert_eq!(parsed["includedItems"].as_array().unwrap().len(), 4);
        assert_eq!(parsed["summary"]["onlineFavoritesCount"], 2);
        assert_eq!(parsed["summary"]["onlinePlaylistsCount"], 1);
        assert_eq!(parsed["summary"]["lxSourceCount"], 1);
        assert_eq!(parsed["summary"]["hasNeteaseCookie"], true);
        assert_eq!(parsed["data"]["onlineFavorites"][0]["source"], "tx");
        assert_eq!(parsed["data"]["onlinePlaylists"][0]["externalSource"], "tx");
        assert_eq!(
            parsed["data"]["localFavoriteSongIds"],
            serde_json::json!([])
        );

        let mut target = BackupAppState::default();
        let result =
            import_backup_json(&json, None, &mut target, 0.0, "2026-12-24T00:00:00.000Z").unwrap();
        assert_eq!(result.online_favorites_count, 2);
        assert_eq!(target.favorites[0].id, "1");
        assert_eq!(target.favorites[0].platform, SongPlatform::Qq);
        assert_eq!(target.online_playlists[0].id, "online_qq_42");
        assert_eq!(
            target.online_playlists[0].imported_at,
            "2026-12-24T00:00:00.000Z"
        );
        assert_eq!(target.auth.cookie.as_deref(), Some("MUSIC_U=token"));
        assert!(!target.auth.is_logged_in);
        assert_eq!(target.auth.like_song_ids, vec![1]);
        assert_eq!(target.lx_library.sources().len(), 1);
        assert_eq!(target.lx_library.sources()[0].script_info.name, "Source");
    }

    #[test]
    fn export_round_trips_only_netease_cloud_like_ids_with_a_stable_timestamp() {
        let mut source = state();
        source.favorites = vec![
            song("qq-1", SongPlatform::Qq),
            song("netease-8", SongPlatform::Netease),
            song("netease-17", SongPlatform::Netease),
        ];
        source.auth.like_song_ids = vec![17, 8, 17];
        let created_at = "2026-12-24T00:00:00.123Z";

        let first = export_backup_json(&source, None, "1.3.8", "linux", created_at).unwrap();
        let second = export_backup_json(&source, None, "1.3.8", "linux", created_at).unwrap();
        assert_eq!(first, second);

        let backup: Value = serde_json::from_str(&first).unwrap();
        let favorites = backup["data"]["onlineFavorites"].as_array().unwrap();
        assert!(
            favorites
                .iter()
                .any(|favorite| { favorite["source"] == "tx" && favorite["songId"] == "qq-1" })
        );
        assert!(
            favorites
                .iter()
                .any(|favorite| { favorite["source"] == "wy" && favorite["songId"] == "8" })
        );
        assert!(
            favorites
                .iter()
                .any(|favorite| { favorite["source"] == "wy" && favorite["songId"] == "17" })
        );
        assert_eq!(
            favorites
                .iter()
                .filter(|favorite| favorite["source"] == "wy")
                .count(),
            2
        );
        assert!(
            favorites
                .iter()
                .all(|favorite| { favorite["addedAtMs"] == 1_798_070_400_123.0 })
        );

        let mut restored = BackupAppState::default();
        import_backup_json(&first, None, &mut restored, 0.0, created_at).unwrap();
        assert_eq!(restored.auth.like_song_ids, vec![17, 8]);
    }

    #[test]
    fn s4_04_golden_fixture_keeps_declared_scope_and_auth_like_ids() {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../tests/fixtures/backup/s4-04-golden.json"
        ))
        .unwrap();
        let json = fixture.to_string();
        let backup = parse_backup_json(&json, 0.0, "fallback").unwrap();
        let mut restored = BackupAppState::default();

        let result =
            apply_restore(&backup, None, &mut restored, "2026-12-24T00:01:00.000Z").unwrap();
        assert_eq!(
            result.selection.selected_items(),
            BackupItemKey::ORDERED.to_vec()
        );
        assert_eq!(restored.auth.like_song_ids, vec![42]);
        assert_eq!(restored.favorites.len(), 2);
        assert_eq!(restored.online_playlists.len(), 1);
        assert_eq!(restored.lx_library.sources().len(), 1);

        let serialized = stringify_backup(&backup).unwrap();
        let exported: Value = serde_json::from_str(&serialized).unwrap();
        assert_eq!(exported["data"]["localFavoriteSongIds"], json!([]));
        assert_eq!(exported["data"]["localPlaylists"], json!([]));
        assert_eq!(exported["data"]["settings"], json!([]));
        assert_eq!(exported["data"]["neteaseCookie"], "MUSIC_U=golden");
        assert_eq!(exported["createdAt"], "2026-12-24T00:00:00.123Z");
        assert_eq!(exported["summary"]["onlineFavoritesCount"], json!(2));
    }

    #[test]
    fn partial_selection_only_applies_selected_items() {
        let source = state();
        let backup = build_backup_app_data(
            &source,
            Some(&BackupSelectionPatch {
                online_favorites: Some(true),
                online_playlists: Some(false),
                netease_cookie: Some(false),
                lx_sources: Some(false),
            }),
            "1.3.8",
            "linux",
            "2026-12-24T00:00:00.000Z",
        )
        .unwrap();
        assert_eq!(backup.data.online_playlists.len(), 0);
        assert!(backup.data.netease_cookie.is_none());
        assert!(backup.data.lx_sources.is_empty());

        let mut target = BackupAppState {
            favorites: vec![song("keep", SongPlatform::Netease)],
            ..BackupAppState::default()
        };
        let result = apply_restore(&backup, None, &mut target, "2026-12-24T00:00:00.000Z").unwrap();
        assert_eq!(result.online_favorites_count, 2);
        assert!(!result.restored_cookie);
        // Restoring online favorites replaces the list (fallback only fills
        // missing fields for matching identities), matching the legacy store.
        assert!(!target.favorites.iter().any(|song| song.id == "keep"));
        assert!(target.lx_library.sources().is_empty());
    }

    #[test]
    fn selecting_favorites_does_not_touch_unselected_auth_cookie_or_login() {
        let backup =
            build_backup_app_data(&state(), None, "1.3.8", "linux", "2026-12-24T00:00:00.000Z")
                .unwrap();
        let auth = NeteaseAuthState {
            is_logged_in: true,
            cookie: Some("current=valid".to_owned()),
            user_data: Some(crate::model::netease_auth::NeteaseUserData {
                user_id: 9,
                nickname: "Current".to_owned(),
                avatar_url: String::new(),
                signature: None,
                vip_type: None,
            }),
            like_song_ids: vec![99],
        };
        let mut target = BackupAppState {
            auth: auth.clone(),
            ..BackupAppState::default()
        };
        apply_restore(
            &backup,
            Some(&BackupSelectionPatch {
                online_favorites: Some(true),
                online_playlists: Some(false),
                netease_cookie: Some(false),
                lx_sources: Some(false),
            }),
            &mut target,
            "2026-12-24T00:01:00.000Z",
        )
        .unwrap();
        assert_eq!(target.auth.cookie, auth.cookie);
        assert_eq!(target.auth.user_data, auth.user_data);
        assert!(target.auth.is_logged_in);
        assert_eq!(target.auth.like_song_ids, vec![1]);
    }

    #[test]
    fn empty_selection_or_empty_backup_is_rejected_without_mutating_state() {
        let source = state();
        let backup =
            build_backup_app_data(&source, None, "1.3.8", "linux", "2026-12-24T00:00:00.000Z")
                .unwrap();
        let mut target = BackupAppState::default();
        let error = apply_restore(
            &backup,
            Some(&BackupSelectionPatch {
                online_favorites: Some(false),
                online_playlists: Some(false),
                netease_cookie: Some(false),
                lx_sources: Some(false),
            }),
            &mut target,
            "2026-12-24T00:00:00.000Z",
        )
        .unwrap_err();
        assert!(matches!(error, AppError::InvalidInput(_)));
        assert!(target.favorites.is_empty());

        let empty = WebDavBackupData {
            schema_version: 1,
            created_at: "2026-12-24T00:00:00.000Z".to_owned(),
            app_version: "1.3.8".to_owned(),
            platform: "linux".to_owned(),
            included_items: Some(Some(Vec::new())),
            summary: None,
            data: WebDavBackupPayload {
                local_favorite_song_ids: Vec::new(),
                local_playlists: Vec::new(),
                online_favorites: Vec::new(),
                online_playlists: Vec::new(),
                settings: Vec::new(),
                netease_cookie: None,
                lx_sources: Vec::new(),
                active_lx_source_id: None,
            },
        };
        let error =
            apply_restore(&empty, None, &mut target, "2026-12-24T00:00:00.000Z").unwrap_err();
        assert!(matches!(error, AppError::InvalidInput(_)));
    }

    #[test]
    fn invalid_json_and_bad_lx_sources_do_not_leave_partial_state() {
        let mut target = state();
        assert!(matches!(
            parse_backup_json("not json", 0.0, "2026-12-24T00:00:00.000Z"),
            Err(AppError::Parse(_))
        ));

        let mut backup =
            build_backup_app_data(&state(), None, "1.3.8", "linux", "2026-12-24T00:00:00.000Z")
                .unwrap();
        backup.data.lx_sources[0].info.raw_script = String::new();
        let before = target.clone();
        let result = apply_restore(&backup, None, &mut target, "2026-12-24T00:00:00.000Z");
        assert!(matches!(result, Err(AppError::InvalidInput(_))));
        assert_eq!(target.favorites, before.favorites);
        assert_eq!(target.online_playlists, before.online_playlists);
        assert_eq!(target.lx_library.sources().len(), 1);
    }

    #[tokio::test]
    async fn webdav_round_trip_uploads_and_restores_selected_items() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let mut stored: Option<String> = None;
            for _ in 0..8 {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let mut request = Vec::new();
                let mut chunk = [0; 4096];
                let mut header_end = None;
                loop {
                    let size = stream.read(&mut chunk).unwrap_or(0);
                    if size == 0 {
                        break;
                    }
                    request.extend_from_slice(&chunk[..size]);
                    if header_end.is_none() {
                        header_end = request
                            .windows(4)
                            .position(|window| window == b"\r\n\r\n")
                            .map(|index| index + 4);
                    }
                    if let Some(end) = header_end {
                        let header = String::from_utf8_lossy(&request[..end]).to_ascii_lowercase();
                        let length = header
                            .lines()
                            .find_map(|line| line.strip_prefix("content-length: "))
                            .and_then(|value| value.trim().parse::<usize>().ok())
                            .unwrap_or(0);
                        if request.len() >= end + length {
                            break;
                        }
                    }
                }
                let text = String::from_utf8_lossy(&request).into_owned();
                let first_line = text.lines().next().unwrap_or_default().to_owned();
                if first_line.starts_with("PUT ") {
                    if let Some(end) = header_end {
                        stored = Some(String::from_utf8_lossy(&request[end..]).into_owned());
                    }
                    stream
                        .write_all(b"HTTP/1.1 201 Created\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                        .unwrap();
                } else if first_line.starts_with("MKCOL ") {
                    stream
                        .write_all(b"HTTP/1.1 201 Created\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                        .unwrap();
                } else if first_line.starts_with("PROPFIND ") {
                    let body = format!(
                        "<?xml version=\"1.0\"?><d:multistatus xmlns:d=\"DAV:\"><d:response><d:href>/dav/sollin_music_backups/sollin_backup_test.json</d:href><d:propstat><d:prop><d:getcontentlength>{}</d:getcontentlength></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>",
                        stored.as_ref().map(String::len).unwrap_or(0)
                    );
                    stream
                        .write_all(format!("HTTP/1.1 207 Multi-Status\r\nContent-Type: application/xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).as_bytes())
                        .unwrap();
                } else if first_line.starts_with("GET ") {
                    let body = stored.clone().unwrap_or_default();
                    stream
                        .write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).as_bytes())
                        .unwrap();
                } else {
                    stream
                        .write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        )
                        .unwrap();
                }
                if stored.is_some() {
                    // Keep serving until the test finishes.
                }
            }
        });

        let (store, root) = store();
        let client = Client::new();
        let config = WebDavBackupConfig {
            server_url: format!("http://{address}/dav"),
            username: "u".to_owned(),
            password: "p".to_owned(),
            remote_directory: "sollin_music_backups".to_owned(),
        };
        let source = state();
        let backup = upload_backup_webdav(
            &store,
            &client,
            &config,
            "sollin_backup_test.json",
            &source,
            None,
            "1.3.8",
            "linux",
            "2026-12-24T00:00:00.000Z",
        )
        .await
        .unwrap();
        assert_eq!(backup.schema_version, 1);

        let service = WebDavBackupService::new(&store, &client);
        let files = service.list_backups(&config).await.unwrap();
        assert_eq!(files.len(), 1);
        let mut target = BackupAppState::default();
        let result = restore_backup_webdav(
            &store,
            &client,
            &config,
            &files[0],
            Some(&BackupSelectionPatch {
                online_favorites: Some(true),
                online_playlists: Some(false),
                netease_cookie: Some(false),
                lx_sources: Some(false),
            }),
            &mut target,
            "2026-12-24T00:01:00.000Z",
        )
        .await
        .unwrap();
        assert_eq!(result.online_favorites_count, 2);
        assert_eq!(target.favorites.len(), 2);
        assert!(target.online_playlists.is_empty());
        assert!(target.lx_library.sources().is_empty());

        drop(server);
        std::fs::remove_dir_all(root).unwrap();
    }
}

/// Convert a stored [`OnlinePlaylist`] into playable [`Song`] values for the
/// UI/player.  Runtime URLs are intentionally not present in stored playlists.
pub fn online_playlist_to_songs(playlist: &OnlinePlaylist) -> Vec<Song> {
    playlist
        .songs
        .iter()
        .map(|song| Song {
            id: song.id.clone(),
            name: song.name.clone(),
            artist: song.artist.clone(),
            artists: None,
            album: song.album.clone(),
            album_id: None,
            duration: song.duration,
            cover: song.cover.clone(),
            url: None,
            lrc: None,
            platform: song_platform(&song.platform),
            quality: None,
            lx: None,
            local_path: None,
            local_folder: None,
            local_file_size: None,
            local_modified_at: None,
            local_track_no: None,
            local_disc_no: None,
            replay_gain: None,
        })
        .collect()
}

fn song_platform(platform: &Platform) -> SongPlatform {
    match platform {
        Platform::Netease => SongPlatform::Netease,
        Platform::Qq => SongPlatform::Qq,
        Platform::Kuwo => SongPlatform::Kuwo,
        Platform::Kugou => SongPlatform::Kugou,
        Platform::Migu => SongPlatform::Migu,
    }
}
