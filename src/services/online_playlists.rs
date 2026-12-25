//! Online playlist import and 12-hour auto refresh, ported from
//! `src/services/sharedOnlinePlaylistImport.ts` and
//! `src/services/onlinePlaylistAutoUpdate.ts`.

use crate::model::catalog::{OnlinePlaylist, OnlinePlaylistSong, PlaylistDetail};
use crate::model::song::{Platform, Song};

/// 12 hours in milliseconds.
pub const AUTO_UPDATE_INTERVAL_MS: f64 = 12.0 * 60.0 * 60.0 * 1000.0;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AutoUpdateSummary {
    pub checked: usize,
    pub updated: usize,
    pub failed: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum UpsertAction {
    Created,
    Updated,
}

#[derive(Clone, Debug, Default)]
pub struct ImportOptions {
    pub playlist_id: Option<String>,
    pub external_type: Option<String>,
    pub imported_at: Option<String>,
    pub auto_update: Option<bool>,
    pub last_synced_at: Option<String>,
}

/// Result returned by [`fetch_imported_online_playlist`](super::online_playlist_refresh::fetch_imported_online_playlist).
///
/// Keeping the provider detail beside its stored representation lets callers
/// render the response before they decide whether to upsert it.  The shape is
/// the Rust equivalent of the legacy `{ detail, playlist }` result.
#[derive(Clone, Debug, PartialEq)]
pub struct ImportedOnlinePlaylist {
    pub detail: PlaylistDetail,
    pub playlist: OnlinePlaylist,
}

/// Return whether a cover is the gateway URL used by the legacy API for a
/// deferred picture lookup.  Such a URL is not a usable persisted cover; the
/// first direct song cover is a safer fallback.
pub fn is_gateway_cover_url(value: &str) -> bool {
    let normalized = value.trim().to_ascii_lowercase();
    if normalized.is_empty()
        || normalized.starts_with("blob:")
        || normalized.starts_with("data:")
        || normalized.starts_with("file:")
    {
        return false;
    }
    normalized.contains("/music/api")
        || (normalized.contains("type=pic")
            && (normalized.contains("source=") || normalized.contains("id=")))
}

/// Normalize a provider cover URL the same way the old cover resolver does.
pub fn normalize_cover_url(value: &str) -> String {
    let mut normalized = value.trim().replace("{size}", "240");
    if normalized.starts_with("//") {
        normalized = format!("https:{normalized}");
    } else if let Some(rest) = normalized.strip_prefix("http://") {
        normalized = format!("https://{rest}");
    }
    normalized
}

fn song_dedupe_key(song: &Song) -> String {
    format!(
        "{}:{}:{}",
        song_platform_name(&song.platform),
        song.id,
        song.lx
            .as_ref()
            .and_then(|meta| meta.hash.as_deref())
            .unwrap_or_default()
    )
}

fn song_platform_name(platform: &crate::model::song::SongPlatform) -> &'static str {
    match platform {
        crate::model::song::SongPlatform::Netease => "netease",
        crate::model::song::SongPlatform::Kuwo => "kuwo",
        crate::model::song::SongPlatform::Qq => "qq",
        crate::model::song::SongPlatform::Kugou => "kugou",
        crate::model::song::SongPlatform::Migu => "migu",
        crate::model::song::SongPlatform::Local => "local",
    }
}

/// Normalize a detail returned by a provider before it enters the cache or
/// the user's online-playlist state.
///
/// Provider pagination can repeat a song and some vendors return a gateway
/// cover.  Deduplication and cover fallback are deliberately done at this
/// boundary, so cached and freshly fetched details have identical semantics.
pub fn prepare_playlist_detail(mut detail: PlaylistDetail) -> PlaylistDetail {
    let mut seen = std::collections::HashSet::new();
    detail
        .songs
        .retain(|song| seen.insert(song_dedupe_key(song)));

    let cover = normalize_cover_url(&detail.cover);
    let direct_song_cover = detail.songs.iter().find_map(|song| {
        let cover = song.cover.as_deref().map(normalize_cover_url)?;
        (!cover.is_empty() && !is_gateway_cover_url(&cover)).then_some(cover)
    });
    detail.cover = if !cover.is_empty() && !is_gateway_cover_url(&cover) {
        cover
    } else {
        direct_song_cover.unwrap_or_default()
    };
    detail
}

/// A cached detail with no direct cover but with a song cover predates the
/// gateway fallback rule and must be fetched again.  A legitimately coverless
/// playlist remains cacheable.
pub fn has_invalid_playlist_detail_cache(detail: &PlaylistDetail) -> bool {
    is_gateway_cover_url(&detail.cover)
        || (detail.cover.trim().is_empty()
            && detail.songs.iter().any(|song| {
                song.cover
                    .as_deref()
                    .is_some_and(|cover| !cover.trim().is_empty())
            }))
}

/// Convert provider songs to the stored online-playlist song shape.  Runtime
/// URLs are not persisted; `types` mirrors `song.lx.types[].type`.
pub fn to_online_playlist_songs(
    platform: &Platform,
    detail: &PlaylistDetail,
) -> Vec<OnlinePlaylistSong> {
    detail
        .songs
        .iter()
        .map(|song| OnlinePlaylistSong {
            id: song.id.clone(),
            name: song.name.clone(),
            artist: song.artist.clone(),
            album: song.album.clone(),
            duration: song.duration,
            cover: song.cover.clone(),
            url: None,
            platform: platform.clone(),
            types: song
                .lx
                .as_ref()
                .and_then(|lx| lx.types.as_ref())
                .map(|types| {
                    types
                        .iter()
                        .map(|quality| {
                            match quality.quality {
                                crate::model::song::AudioQuality::K128 => "128k",
                                crate::model::song::AudioQuality::K320 => "320k",
                                crate::model::song::AudioQuality::Flac => "flac",
                                crate::model::song::AudioQuality::Flac24Bit => "flac24bit",
                                crate::model::song::AudioQuality::Hires => "hires",
                                crate::model::song::AudioQuality::Atmos => "atmos",
                                crate::model::song::AudioQuality::Master => "master",
                            }
                            .to_owned()
                        })
                        .collect()
                })
                .unwrap_or_default(),
        })
        .collect()
}

/// Build an `OnlinePlaylist` from a fetched detail.
pub fn build_imported_online_playlist(
    platform: &Platform,
    source_id: &str,
    detail: &PlaylistDetail,
    options: &ImportOptions,
    now_iso: &str,
) -> OnlinePlaylist {
    let prepared_detail = prepare_playlist_detail(detail.clone());
    let songs = to_online_playlist_songs(platform, &prepared_detail);
    let imported_at = options
        .imported_at
        .clone()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| now_iso.to_owned());
    let id = options
        .playlist_id
        .clone()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| format!("online_{}_{source_id}", platform_name(platform)));
    OnlinePlaylist {
        id,
        source_id: source_id.to_owned(),
        source: platform.clone(),
        name: prepared_detail.name,
        description: (!prepared_detail.description.is_empty())
            .then_some(prepared_detail.description),
        author: (!prepared_detail.author.is_empty()).then_some(prepared_detail.author),
        cover: (!prepared_detail.cover.is_empty()).then_some(prepared_detail.cover),
        song_count: songs.len() as u64,
        songs,
        imported_at: imported_at.clone(),
        external_type: Some(Some(
            options
                .external_type
                .clone()
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| "playlist".to_owned()),
        )),
        auto_update: Some(options.auto_update.unwrap_or(true)),
        last_synced_at: Some(Some(
            options
                .last_synced_at
                .clone()
                .unwrap_or_else(|| imported_at.clone()),
        )),
        last_sync_error: Some(None),
    }
}

fn platform_name(platform: &Platform) -> &'static str {
    match platform {
        Platform::Netease => "netease",
        Platform::Qq => "qq",
        Platform::Kuwo => "kuwo",
        Platform::Kugou => "kugou",
        Platform::Migu => "migu",
    }
}

/// Identity used for deduplication: `source + externalType + sourceId`.
pub fn online_playlist_identity(playlist: &OnlinePlaylist) -> String {
    let source_id = playlist.source_id.trim();
    let external_type = playlist
        .external_type
        .as_ref()
        .and_then(|value| value.as_deref())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("playlist");
    format!(
        "{}:{}:{}",
        platform_name(&playlist.source),
        external_type,
        source_id
    )
}

/// Insert or update an online playlist, matching the legacy
/// `upsertOnlinePlaylist` merge rules: existing id and import timestamp are
/// preserved; `autoUpdate` falls back to the existing value then `true`;
/// `lastSyncedAt` falls back to the existing value; `lastSyncError` resets to
/// null unless the incoming record carries one.
pub fn upsert_online_playlist(
    playlists: &mut Vec<OnlinePlaylist>,
    incoming: OnlinePlaylist,
) -> UpsertAction {
    let identity = online_playlist_identity(&incoming);
    if let Some(index) = playlists.iter().position(|item| {
        if incoming.source_id.trim().is_empty() || item.source_id.trim().is_empty() {
            return item.id == incoming.id;
        }
        online_playlist_identity(item) == identity
    }) {
        let existing = &playlists[index];
        let mut next = existing.clone();
        next.name = incoming.name;
        next.description = incoming.description;
        next.author = incoming.author;
        next.cover = incoming.cover;
        next.songs = incoming.songs;
        next.song_count = incoming.song_count;
        next.imported_at = if incoming.imported_at.is_empty() {
            existing.imported_at.clone()
        } else {
            incoming.imported_at
        };
        next.external_type = incoming
            .external_type
            .or_else(|| existing.external_type.clone());
        next.auto_update = incoming.auto_update.or(existing.auto_update).or(Some(true));
        next.last_synced_at = incoming
            .last_synced_at
            .or_else(|| existing.last_synced_at.clone());
        next.last_sync_error = incoming.last_sync_error.or(Some(None));
        playlists[index] = next;
        UpsertAction::Updated
    } else {
        playlists.push(incoming);
        UpsertAction::Created
    }
}

/// Whether an auto-update playlist is due for refresh.
pub fn should_refresh_playlist(last_synced_at: Option<&str>, now_ms: f64, force: bool) -> bool {
    if force {
        return true;
    }
    let Some(last_synced_at) = last_synced_at.filter(|value| !value.trim().is_empty()) else {
        return true;
    };
    let Ok(timestamp) = chrono::DateTime::parse_from_rfc3339(last_synced_at) else {
        return true;
    };
    now_ms - timestamp.timestamp_millis() as f64 >= AUTO_UPDATE_INTERVAL_MS
}

/// Select playlists eligible for the automatic refresh pass.
pub fn select_auto_update_playlists(
    playlists: &[OnlinePlaylist],
    now_ms: f64,
    force: bool,
) -> Vec<usize> {
    playlists
        .iter()
        .enumerate()
        .filter(|(_, playlist)| {
            playlist.auto_update == Some(true)
                && !playlist.source_id.trim().is_empty()
                && should_refresh_playlist(
                    playlist
                        .last_synced_at
                        .as_ref()
                        .and_then(|value| value.as_deref()),
                    now_ms,
                    force,
                )
        })
        .map(|(index, _)| index)
        .collect()
}

/// Mark the refresh result on a playlist.  A failed refresh stores the error
/// and keeps the previous `lastSyncedAt` (matching the legacy store), while a
/// success updates both fields.
pub fn mark_sync_status(
    playlist: &mut OnlinePlaylist,
    ok: bool,
    now_iso: &str,
    error: Option<&str>,
) {
    if ok {
        playlist.last_synced_at = Some(Some(now_iso.to_owned()));
        playlist.last_sync_error = Some(None);
    } else {
        playlist.last_sync_error = Some(Some(
            error
                .filter(|message| !message.is_empty())
                .unwrap_or("刷新失败，请检查歌单来源是否有效")
                .to_owned(),
        ));
    }
}

/// Convert an online playlist into a local playlist and remove the online
/// entry, mirroring `convertToLocalPlaylist`.
pub fn convert_online_playlist_to_local(
    online_playlists: &mut Vec<OnlinePlaylist>,
    online_playlist_id: &str,
    songs: &[Song],
    new_playlist_id: &str,
    now: &str,
) -> Option<crate::model::catalog::Playlist> {
    let online = online_playlists
        .iter()
        .find(|playlist| playlist.id == online_playlist_id)
        .cloned()?;
    let prepared_songs: Vec<Song> = songs
        .iter()
        .map(|song| {
            let mut song = song.clone();
            if song
                .url
                .as_deref()
                .is_some_and(|url| url.starts_with("http"))
            {
                song.url = None;
            }
            song
        })
        .collect();
    let playlist = crate::model::catalog::Playlist {
        id: new_playlist_id.to_owned(),
        name: online.name.clone(),
        description: Some(format!(
            "从{}导入，原作者：{}",
            platform_name(&online.source),
            online.author.as_deref().unwrap_or("未知")
        )),
        cover: Some(
            online
                .cover
                .clone()
                .or_else(|| prepared_songs.first().and_then(|song| song.cover.clone()))
                .unwrap_or_default(),
        ),
        creator: None,
        song_count: prepared_songs.len() as u64,
        songs: prepared_songs,
        play_count: None,
        platform: None,
        created_at: now.to_owned(),
        updated_at: now.to_owned(),
        is_public: false,
    };
    online_playlists.retain(|item| item.id != online_playlist_id);
    Some(playlist)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn detail(id: &str) -> PlaylistDetail {
        PlaylistDetail {
            id: id.to_owned(),
            name: "Playlist".to_owned(),
            description: "desc".to_owned(),
            cover: "https://example.test/cover.jpg".to_owned(),
            author: "author".to_owned(),
            play_count: Some(10),
            songs: vec![Song {
                id: "s1".to_owned(),
                name: "Song".to_owned(),
                artist: "Artist".to_owned(),
                artists: None,
                album: "Album".to_owned(),
                album_id: None,
                duration: 180.0,
                cover: None,
                url: Some("https://example.test/stream.mp3".to_owned()),
                lrc: None,
                platform: crate::model::song::SongPlatform::Qq,
                quality: None,
                lx: None,
                local_path: None,
                local_folder: None,
                local_file_size: None,
                local_modified_at: None,
                local_track_no: None,
                local_disc_no: None,
                replay_gain: None,
            }],
            platform: Platform::Qq,
        }
    }

    #[test]
    fn imported_playlist_drops_runtime_urls_and_defaults_auto_update() {
        let playlist = build_imported_online_playlist(
            &Platform::Qq,
            "42",
            &detail("42"),
            &ImportOptions::default(),
            "2026-12-24T00:00:00.000Z",
        );
        assert_eq!(playlist.id, "online_qq_42");
        assert_eq!(playlist.external_type, Some(Some("playlist".to_owned())));
        assert_eq!(playlist.auto_update, Some(true));
        assert_eq!(
            playlist.last_synced_at,
            Some(Some("2026-12-24T00:00:00.000Z".to_owned()))
        );
        assert_eq!(playlist.songs[0].url, None);
        assert_eq!(playlist.song_count, 1);
    }

    #[test]
    fn upsert_deduplicates_by_source_type_and_id() {
        let mut playlists = Vec::new();
        let first = build_imported_online_playlist(
            &Platform::Qq,
            "42",
            &detail("42"),
            &ImportOptions {
                playlist_id: Some("mine".to_owned()),
                auto_update: Some(false),
                ..ImportOptions::default()
            },
            "2026-12-24T00:00:00.000Z",
        );
        assert_eq!(
            upsert_online_playlist(&mut playlists, first),
            UpsertAction::Created
        );

        let mut updated = detail("42");
        updated.name = "Renamed".to_owned();
        let second = build_imported_online_playlist(
            &Platform::Qq,
            " 42 ",
            &updated,
            &ImportOptions::default(),
            "2026-12-25T00:00:00.000Z",
        );
        assert_eq!(
            upsert_online_playlist(&mut playlists, second),
            UpsertAction::Updated
        );
        assert_eq!(playlists.len(), 1);
        assert_eq!(playlists[0].id, "mine");
        assert_eq!(playlists[0].name, "Renamed");
        // The refreshed import carries the builder default (true), matching
        // the legacy `playlist.autoUpdate ?? existing.autoUpdate ?? true`.
        assert_eq!(playlists[0].auto_update, Some(true));
        // `importedAt: playlist.importedAt || new Date().toISOString()`
        assert_eq!(playlists[0].imported_at, "2026-12-25T00:00:00.000Z");
    }

    #[test]
    fn empty_source_id_falls_back_to_playlist_id_for_upsert() {
        let mut playlists = vec![
            build_imported_online_playlist(
                &Platform::Qq,
                " ",
                &detail("first"),
                &ImportOptions {
                    playlist_id: Some("first".to_owned()),
                    ..ImportOptions::default()
                },
                "2026-12-24T00:00:00Z",
            ),
            build_imported_online_playlist(
                &Platform::Qq,
                "",
                &detail("second"),
                &ImportOptions {
                    playlist_id: Some("second".to_owned()),
                    ..ImportOptions::default()
                },
                "2026-12-24T00:00:00Z",
            ),
        ];
        let mut update = detail("updated");
        update.name = "Updated second".to_owned();
        let incoming = build_imported_online_playlist(
            &Platform::Qq,
            "\t",
            &update,
            &ImportOptions {
                playlist_id: Some("second".to_owned()),
                ..ImportOptions::default()
            },
            "2026-12-25T00:00:00Z",
        );

        assert_eq!(
            upsert_online_playlist(&mut playlists, incoming),
            UpsertAction::Updated
        );
        assert_eq!(playlists.len(), 2);
        assert_eq!(playlists[0].id, "first");
        assert_eq!(playlists[0].name, "Playlist");
        assert_eq!(playlists[1].id, "second");
        assert_eq!(playlists[1].name, "Updated second");
    }

    #[test]
    fn missing_source_identity_falls_back_to_id_even_when_other_record_has_source() {
        let existing = build_imported_online_playlist(
            &Platform::Qq,
            "42",
            &detail("42"),
            &ImportOptions {
                playlist_id: Some("stable-id".to_owned()),
                ..ImportOptions::default()
            },
            "2026-12-24T00:00:00Z",
        );
        let mut updated_detail = detail("updated");
        updated_detail.name = "Updated by stable ID".to_owned();
        let incoming = build_imported_online_playlist(
            &Platform::Qq,
            " ",
            &updated_detail,
            &ImportOptions {
                playlist_id: Some("stable-id".to_owned()),
                ..ImportOptions::default()
            },
            "2026-12-25T00:00:00Z",
        );
        let mut playlists = vec![existing];

        assert_eq!(
            upsert_online_playlist(&mut playlists, incoming),
            UpsertAction::Updated
        );
        assert_eq!(playlists.len(), 1);
        assert_eq!(playlists[0].id, "stable-id");
        assert_eq!(playlists[0].name, "Updated by stable ID");
    }

    #[test]
    fn different_external_types_do_not_deduplicate() {
        let first = build_imported_online_playlist(
            &Platform::Qq,
            "42",
            &detail("42"),
            &ImportOptions {
                external_type: Some("playlist".to_owned()),
                ..ImportOptions::default()
            },
            "2026-12-24T00:00:00Z",
        );
        let second = build_imported_online_playlist(
            &Platform::Qq,
            "42",
            &detail("42"),
            &ImportOptions {
                external_type: Some("album".to_owned()),
                ..ImportOptions::default()
            },
            "2026-12-24T00:00:00Z",
        );
        let mut playlists = vec![first];

        assert_eq!(
            upsert_online_playlist(&mut playlists, second),
            UpsertAction::Created
        );
        assert_eq!(playlists.len(), 2);
    }

    #[test]
    fn refresh_window_is_twelve_hours_unless_forced() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-12-24T12:00:00Z")
            .unwrap()
            .timestamp_millis() as f64;
        assert!(should_refresh_playlist(None, now, false));
        assert!(should_refresh_playlist(Some("not a date"), now, false));
        assert!(!should_refresh_playlist(
            Some("2026-12-24T01:00:00Z"),
            now,
            false
        ));
        assert!(should_refresh_playlist(
            Some("2026-12-23T23:00:00Z"),
            now,
            false
        ));
        assert!(should_refresh_playlist(
            Some("2026-12-24T11:59:00Z"),
            now,
            true
        ));
    }

    #[test]
    fn auto_update_selection_skips_disabled_and_empty_sources() {
        let base = build_imported_online_playlist(
            &Platform::Qq,
            "42",
            &detail("42"),
            &ImportOptions {
                last_synced_at: Some("2026-12-24T01:00:00Z".to_owned()),
                ..ImportOptions::default()
            },
            "2026-12-24T01:00:00Z",
        );
        let mut disabled = base.clone();
        disabled.id = "disabled".to_owned();
        disabled.source_id = "43".to_owned();
        disabled.auto_update = Some(false);
        let mut empty_source = base.clone();
        empty_source.id = "empty".to_owned();
        empty_source.source_id = " ".to_owned();
        let playlists = vec![base.clone(), disabled, empty_source];
        let now = chrono::DateTime::parse_from_rfc3339("2026-12-24T12:00:00Z")
            .unwrap()
            .timestamp_millis() as f64;
        assert!(select_auto_update_playlists(&playlists, now, false).is_empty());
        assert_eq!(select_auto_update_playlists(&playlists, now, true), vec![0]);
    }

    #[test]
    fn failure_keeps_previous_sync_time_and_records_error() {
        let mut playlist = build_imported_online_playlist(
            &Platform::Qq,
            "42",
            &detail("42"),
            &ImportOptions {
                last_synced_at: Some("2026-12-24T01:00:00Z".to_owned()),
                ..ImportOptions::default()
            },
            "2026-12-24T01:00:00Z",
        );
        mark_sync_status(
            &mut playlist,
            false,
            "2026-12-24T13:00:00Z",
            Some("HTTP 500"),
        );
        assert_eq!(
            playlist.last_synced_at,
            Some(Some("2026-12-24T01:00:00Z".to_owned()))
        );
        assert_eq!(playlist.last_sync_error, Some(Some("HTTP 500".to_owned())));
        mark_sync_status(&mut playlist, true, "2026-12-24T13:00:00Z", None);
        assert_eq!(
            playlist.last_synced_at,
            Some(Some("2026-12-24T13:00:00Z".to_owned()))
        );
        assert_eq!(playlist.last_sync_error, Some(None));
    }

    #[test]
    fn conversion_creates_local_playlist_and_removes_online_entry() {
        let mut playlists = vec![build_imported_online_playlist(
            &Platform::Qq,
            "42",
            &detail("42"),
            &ImportOptions::default(),
            "2026-12-24T00:00:00.000Z",
        )];
        let songs = detail("42").songs;
        let local = convert_online_playlist_to_local(
            &mut playlists,
            "online_qq_42",
            &songs,
            "local_playlist_1",
            "2026-12-24T00:00:00.000Z",
        )
        .unwrap();
        assert!(playlists.is_empty());
        assert_eq!(local.id, "local_playlist_1");
        assert_eq!(local.songs[0].url, None);
        assert!(local.description.unwrap().contains("qq"));
        assert!(
            convert_online_playlist_to_local(
                &mut playlists,
                "missing",
                &songs,
                "local_playlist_2",
                "2026-12-24T00:00:00.000Z"
            )
            .is_none()
        );
    }
}
