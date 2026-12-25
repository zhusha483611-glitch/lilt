use chrono::{DateTime, SecondsFormat, Utc};

use crate::backup::summary::get_included_selection;
use crate::backup::{BackupSelectionPatch, NormalizedBackupSelection, normalize_selection};
use crate::model::backup::WebDavBackupData;
use crate::model::backup::{BackupOnlinePlaylist, BackupSongRef};
use crate::model::catalog::{OnlinePlaylist, OnlinePlaylistSong};
use crate::model::song::{Platform, Song, SongPlatform};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RestoreCounts {
    pub online_favorites_count: usize,
    pub online_playlists_count: usize,
    pub lx_source_count: usize,
}

pub fn resolve_restore_selection(
    backup: &WebDavBackupData,
    requested: Option<&BackupSelectionPatch>,
) -> Result<NormalizedBackupSelection, &'static str> {
    let available = get_included_selection(backup);
    if !available.online_favorites
        && !available.online_playlists
        && !available.netease_cookie
        && !available.lx_sources
    {
        return Err("该备份不包含桌面端可恢复的数据");
    }

    let requested = normalize_selection(requested, true);
    let selection = NormalizedBackupSelection {
        online_favorites: available.online_favorites && requested.online_favorites,
        online_playlists: available.online_playlists && requested.online_playlists,
        netease_cookie: available.netease_cookie && requested.netease_cookie,
        lx_sources: available.lx_sources && requested.lx_sources,
    };
    if selection.selected_items().is_empty() {
        return Err("请至少选择一个恢复项目");
    }
    Ok(selection)
}

pub fn summarize_restore_counts(
    backup: &WebDavBackupData,
    selection: &NormalizedBackupSelection,
    fallback_platform: Platform,
    now_iso: &str,
) -> RestoreCounts {
    RestoreCounts {
        online_favorites_count: if selection.online_favorites {
            backup.data.online_favorites.len()
        } else {
            0
        },
        online_playlists_count: if selection.online_playlists {
            backup
                .data
                .online_playlists
                .iter()
                .filter(|playlist| {
                    map_backup_playlist_to_user_playlist(
                        playlist,
                        fallback_platform.clone(),
                        now_iso,
                    )
                    .is_some()
                })
                .count()
        } else {
            0
        },
        lx_source_count: if selection.lx_sources {
            backup.data.lx_sources.len()
        } else {
            0
        },
    }
}

fn platform_for_backup_source(source: &str) -> Option<Platform> {
    match source {
        "wy" => Some(Platform::Netease),
        "tx" => Some(Platform::Qq),
        "kw" => Some(Platform::Kuwo),
        "kg" => Some(Platform::Kugou),
        "mg" => Some(Platform::Migu),
        _ => None,
    }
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

fn library_song_key(song: &Song) -> String {
    let platform = match song.platform {
        SongPlatform::Netease => "netease",
        SongPlatform::Kuwo => "kuwo",
        SongPlatform::Qq => "qq",
        SongPlatform::Kugou => "kugou",
        SongPlatform::Migu => "migu",
        SongPlatform::Local => "local",
    };
    format!("{platform}:{}", song.id)
}

fn duration_seconds(duration_ms: Option<Option<f64>>) -> f64 {
    match duration_ms.flatten() {
        Some(duration) if duration > 0.0 => (duration / 1000.0).round(),
        _ => 0.0,
    }
}

pub fn map_backup_song_to_online_playlist_song(song: &BackupSongRef) -> Option<OnlinePlaylistSong> {
    let platform = platform_for_backup_source(&song.source)?;
    Some(OnlinePlaylistSong {
        id: song.song_id.clone(),
        name: song
            .name
            .as_ref()
            .and_then(|value| value.as_deref())
            .filter(|value| !value.is_empty())
            .unwrap_or("未知歌曲")
            .to_owned(),
        artist: song
            .artist
            .as_ref()
            .and_then(|value| value.as_deref())
            .filter(|value| !value.is_empty())
            .unwrap_or("未知歌手")
            .to_owned(),
        album: song
            .album
            .as_ref()
            .and_then(|value| value.as_deref())
            .filter(|value| !value.is_empty())
            .unwrap_or("")
            .to_owned(),
        duration: duration_seconds(song.duration_ms),
        cover: song
            .cover
            .as_ref()
            .and_then(|value| value.as_deref())
            .filter(|value| !value.is_empty())
            .map(str::to_owned),
        url: None,
        platform,
        types: Vec::new(),
    })
}

pub fn map_backup_song_to_library_song(song: &BackupSongRef) -> Option<Song> {
    let mapped = map_backup_song_to_online_playlist_song(song)?;
    Some(Song {
        id: mapped.id,
        name: mapped.name,
        artist: mapped.artist,
        artists: None,
        album: mapped.album,
        album_id: None,
        duration: mapped.duration,
        cover: mapped.cover,
        url: None,
        lrc: None,
        platform: song_platform(&mapped.platform),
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
}

pub fn merge_library_songs(preferred_songs: &[Song], fallback_songs: &[Song]) -> Vec<Song> {
    let fallback_by_key = fallback_songs
        .iter()
        .map(|song| (library_song_key(song), song))
        .collect::<std::collections::HashMap<_, _>>();
    preferred_songs
        .iter()
        .map(|primary| {
            let Some(fallback) = fallback_by_key.get(&library_song_key(primary)).copied() else {
                return primary.clone();
            };
            let mut merged = primary.clone();
            if primary.name.is_empty() {
                merged.name = fallback.name.clone();
            }
            if primary.artist.is_empty() {
                merged.artist = fallback.artist.clone();
            }
            if primary.album.is_empty() {
                merged.album = fallback.album.clone();
            }
            if primary.cover.as_ref().is_none_or(String::is_empty) {
                merged.cover = fallback.cover.clone();
            }
            if primary.duration == 0.0 {
                merged.duration = fallback.duration;
            }
            if primary.album_id.as_ref().is_none_or(String::is_empty) {
                merged.album_id = fallback.album_id.clone();
            }
            if primary.url.as_ref().is_none_or(String::is_empty) {
                merged.url = fallback.url.clone();
            }
            if primary.lx.is_none() {
                merged.lx = fallback.lx.clone();
            }
            merged
        })
        .collect()
}

fn truthy_string(value: &Option<Option<String>>) -> Option<Option<String>> {
    value
        .as_ref()
        .filter(|inner| inner.as_ref().is_some_and(|text| !text.is_empty()))
        .cloned()
}

fn merge_backup_playlist_song(primary: &BackupSongRef, fallback: &BackupSongRef) -> BackupSongRef {
    BackupSongRef {
        source: primary.source.clone(),
        song_id: primary.song_id.clone(),
        added_at_ms: if primary.added_at_ms != 0.0 {
            primary.added_at_ms
        } else {
            fallback.added_at_ms
        },
        name: truthy_string(&primary.name).or_else(|| truthy_string(&fallback.name)),
        artist: truthy_string(&primary.artist).or_else(|| truthy_string(&fallback.artist)),
        album: truthy_string(&primary.album).or_else(|| truthy_string(&fallback.album)),
        cover: truthy_string(&primary.cover).or_else(|| truthy_string(&fallback.cover)),
        duration_ms: primary
            .duration_ms
            .as_ref()
            .filter(|value| value.is_some_and(|number| number != 0.0))
            .cloned()
            .or_else(|| {
                fallback
                    .duration_ms
                    .as_ref()
                    .filter(|value| value.is_some_and(|number| number != 0.0))
                    .cloned()
            }),
    }
}

pub fn merge_backup_playlist_songs(
    preferred_songs: &[BackupSongRef],
    fallback_songs: &[BackupSongRef],
) -> Vec<BackupSongRef> {
    let fallback_by_key = fallback_songs
        .iter()
        .map(|song| (format!("{}:{}", song.source, song.song_id), song))
        .collect::<std::collections::HashMap<_, _>>();
    let mut merged: Vec<_> = preferred_songs
        .iter()
        .map(|primary| {
            fallback_by_key
                .get(&format!("{}:{}", primary.source, primary.song_id))
                .copied()
                .map_or_else(
                    || primary.clone(),
                    |fallback| merge_backup_playlist_song(primary, fallback),
                )
        })
        .collect();
    merged.extend(
        fallback_songs
            .iter()
            .filter(|fallback| {
                !preferred_songs.iter().any(|primary| {
                    primary.source == fallback.source && primary.song_id == fallback.song_id
                })
            })
            .cloned(),
    );
    merged
}

fn iso_from_millis(timestamp: f64) -> Option<String> {
    if !timestamp.is_finite() {
        return None;
    }
    DateTime::<Utc>::from_timestamp_millis(timestamp.round() as i64)
        .map(|date| date.to_rfc3339_opts(SecondsFormat::Millis, true))
}

pub fn map_backup_playlist_to_user_playlist(
    playlist: &BackupOnlinePlaylist,
    fallback_platform: Platform,
    now_iso: &str,
) -> Option<OnlinePlaylist> {
    let songs: Vec<_> = playlist
        .songs
        .iter()
        .filter_map(map_backup_song_to_online_playlist_song)
        .collect();
    let source = playlist
        .external_source
        .as_ref()
        .and_then(|value| value.as_deref())
        .and_then(platform_for_backup_source)
        .or_else(|| songs.first().map(|song| song.platform.clone()))
        .unwrap_or(fallback_platform);
    let imported_at = (playlist.updated_at_ms != 0.0)
        .then_some(playlist.updated_at_ms)
        .or_else(|| (playlist.created_at_ms != 0.0).then_some(playlist.created_at_ms))
        .and_then(iso_from_millis)
        .unwrap_or_else(|| now_iso.to_owned());
    Some(OnlinePlaylist {
        id: playlist.id.clone(),
        source_id: playlist
            .external_id
            .as_ref()
            .and_then(|value| value.as_deref())
            .filter(|value| !value.is_empty())
            .unwrap_or("")
            .to_owned(),
        source,
        name: playlist.name.clone(),
        description: playlist
            .description
            .as_ref()
            .and_then(|value| value.as_deref())
            .filter(|value| !value.is_empty())
            .map(str::to_owned),
        author: None,
        cover: playlist
            .songs
            .first()
            .and_then(|song| song.cover.as_ref())
            .and_then(|value| value.as_deref())
            .filter(|value| !value.is_empty())
            .map(str::to_owned),
        song_count: playlist.songs.len() as u64,
        songs,
        imported_at,
        external_type: playlist.external_type.clone(),
        auto_update: None,
        last_synced_at: None,
        last_sync_error: None,
    })
}
