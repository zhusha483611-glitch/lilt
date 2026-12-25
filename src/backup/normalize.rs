use crate::model::backup::{BackupOnlinePlaylist, BackupSongRef};
use crate::model::song::{Platform, SongPlatform};
use chrono::{NaiveDate, NaiveDateTime};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

const NETEASE_BACKUP_SOURCE: &str = "wy";

pub fn map_platform_to_backup_source(platform: &SongPlatform) -> Option<&'static str> {
    match platform {
        SongPlatform::Netease => Some("wy"),
        SongPlatform::Qq => Some("tx"),
        SongPlatform::Kuwo => Some("kw"),
        SongPlatform::Kugou => Some("kg"),
        SongPlatform::Migu => Some("mg"),
        SongPlatform::Local => None,
    }
}

pub fn map_backup_source_to_platform(source: &str) -> Option<Platform> {
    match source {
        "wy" => Some(Platform::Netease),
        "tx" => Some(Platform::Qq),
        "kw" => Some(Platform::Kuwo),
        "kg" => Some(Platform::Kugou),
        "mg" => Some(Platform::Migu),
        _ => None,
    }
}

fn string_field<'a>(record: &'a serde_json::Map<String, Value>, key: &str) -> Option<&'a str> {
    record.get(key).and_then(Value::as_str)
}

fn optional_string(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(str::to_owned)
}

fn source_alias(value: Option<&Value>) -> Option<String> {
    let source = value.and_then(Value::as_str)?.trim();
    if source.is_empty() {
        return None;
    }
    if map_backup_source_to_platform(source).is_some() {
        return Some(source.to_owned());
    }
    match source {
        "netease" => Some("wy".to_owned()),
        "qq" => Some("tx".to_owned()),
        "kuwo" => Some("kw".to_owned()),
        "kugou" => Some("kg".to_owned()),
        "migu" => Some("mg".to_owned()),
        _ => None,
    }
}

fn parse_int_prefix(value: &str) -> Option<f64> {
    let trimmed = value.trim_start();
    let (sign, digits) = match trimmed.as_bytes().first() {
        Some(b'-') => (-1.0, &trimmed[1..]),
        Some(b'+') => (1.0, &trimmed[1..]),
        _ => (1.0, trimmed),
    };
    let digit_count = digits.bytes().take_while(u8::is_ascii_digit).count();
    if digit_count == 0 {
        return None;
    }
    digits[..digit_count]
        .parse::<f64>()
        .ok()
        .map(|number| sign * number)
}

fn parse_date_timestamp(value: &str) -> Option<f64> {
    if let Ok(parsed) = chrono::DateTime::parse_from_rfc3339(value) {
        return Some(parsed.timestamp_millis() as f64);
    }
    if let Ok(parsed) = chrono::DateTime::parse_from_rfc2822(value) {
        return Some(parsed.timestamp_millis() as f64);
    }
    NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M:%S")
        .ok()
        .map(|parsed| parsed.and_utc().timestamp_millis() as f64)
        .or_else(|| {
            NaiveDate::parse_from_str(value, "%Y-%m-%d")
                .ok()
                .and_then(|date| date.and_hms_opt(0, 0, 0))
                .map(|parsed| parsed.and_utc().timestamp_millis() as f64)
        })
        .or_else(|| {
            if value.len() == 4 {
                let year = value.parse::<i32>().ok()?;
                return NaiveDate::from_ymd_opt(year, 1, 1)
                    .and_then(|date| date.and_hms_opt(0, 0, 0))
                    .map(|parsed| parsed.and_utc().timestamp_millis() as f64);
            }
            None
        })
        .or_else(|| {
            NaiveDate::parse_from_str(&format!("{value}-01"), "%Y-%m-%d")
                .ok()
                .and_then(|date| date.and_hms_opt(0, 0, 0))
                .map(|parsed| parsed.and_utc().timestamp_millis() as f64)
        })
}

pub fn resolve_backup_timestamp(values: &[Option<&Value>], now_ms: f64) -> f64 {
    for value in values.iter().flatten() {
        if let Some(number) = value.as_f64().filter(|number| number.is_finite()) {
            return number;
        }
        if let Some(text) = value.as_str() {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(timestamp) = parse_date_timestamp(trimmed) {
                return timestamp;
            }
            if let Some(timestamp) = parse_int_prefix(trimmed) {
                return timestamp;
            }
        }
    }
    now_ms
}

fn normalize_optional(value: Option<&Value>) -> Option<Option<String>> {
    Some(optional_string(value))
}

pub fn normalize_song_ref(value: &Value, now_ms: f64) -> Option<BackupSongRef> {
    let record = value.as_object()?;
    let source =
        source_alias(record.get("source")).or_else(|| source_alias(record.get("platform")))?;
    let song_id = string_field(record, "songId")
        .unwrap_or_default()
        .trim()
        .to_owned();
    let song_id = if song_id.is_empty() {
        string_field(record, "id")?.trim().to_owned()
    } else {
        song_id
    };
    if song_id.is_empty() {
        return None;
    }

    let duration_ms = record
        .get("durationMs")
        .and_then(Value::as_f64)
        .filter(|duration| duration.is_finite())
        .or_else(|| {
            record
                .get("duration")
                .and_then(Value::as_f64)
                .filter(|duration| duration.is_finite() && *duration > 0.0)
                .map(|duration| (duration * 1_000.0).round())
        });

    Some(BackupSongRef {
        source,
        song_id,
        added_at_ms: resolve_backup_timestamp(
            &[
                record.get("addedAtMs"),
                record.get("importedAt"),
                record.get("updatedAt"),
                record.get("createdAt"),
            ],
            now_ms,
        ),
        name: normalize_optional(record.get("name")),
        artist: normalize_optional(record.get("artist")),
        album: normalize_optional(record.get("album")),
        cover: normalize_optional(record.get("cover")),
        duration_ms: Some(duration_ms),
    })
}

pub fn normalize_online_playlist(value: &Value, now_ms: f64) -> Option<BackupOnlinePlaylist> {
    let record = value.as_object()?;
    let id = string_field(record, "id")?.trim();
    let name = string_field(record, "name")?.trim();
    if id.is_empty() || name.is_empty() {
        return None;
    }

    let songs = record
        .get("songs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| normalize_song_ref(item, now_ms))
        .collect();
    let external_source =
        source_alias(record.get("externalSource")).or_else(|| source_alias(record.get("source")));
    let external_id = optional_string(record.get("externalId"))
        .or_else(|| optional_string(record.get("sourceId")));
    let external_type = optional_string(record.get("externalType"))
        .or_else(|| optional_string(record.get("type")))
        .or_else(|| {
            (external_source.is_some() && external_id.is_some()).then(|| "playlist".to_owned())
        });

    Some(BackupOnlinePlaylist {
        id: id.to_owned(),
        name: name.to_owned(),
        description: normalize_optional(record.get("description")),
        songs,
        external_source: Some(external_source),
        external_type: Some(external_type),
        external_id: Some(external_id),
        created_at_ms: resolve_backup_timestamp(
            &[
                record.get("createdAtMs"),
                record.get("importedAt"),
                record.get("createdAt"),
            ],
            now_ms,
        ),
        updated_at_ms: resolve_backup_timestamp(
            &[
                record.get("updatedAtMs"),
                record.get("importedAt"),
                record.get("updatedAt"),
                record.get("createdAt"),
            ],
            now_ms,
        ),
    })
}

fn merge_optional_string(
    primary: &Option<Option<String>>,
    fallback: &Option<Option<String>>,
) -> Option<Option<String>> {
    Some(
        primary
            .as_ref()
            .and_then(Option::as_ref)
            .filter(|value| !value.is_empty())
            .or_else(|| {
                fallback
                    .as_ref()
                    .and_then(Option::as_ref)
                    .filter(|value| !value.is_empty())
            })
            .cloned(),
    )
}

fn merge_song(primary: &BackupSongRef, fallback: &BackupSongRef, now_ms: f64) -> BackupSongRef {
    BackupSongRef {
        source: primary.source.clone(),
        song_id: primary.song_id.clone(),
        added_at_ms: if primary.added_at_ms != 0.0 {
            primary.added_at_ms
        } else if fallback.added_at_ms != 0.0 {
            fallback.added_at_ms
        } else {
            now_ms
        },
        name: merge_optional_string(&primary.name, &fallback.name),
        artist: merge_optional_string(&primary.artist, &fallback.artist),
        album: merge_optional_string(&primary.album, &fallback.album),
        cover: merge_optional_string(&primary.cover, &fallback.cover),
        duration_ms: Some(
            primary
                .duration_ms
                .as_ref()
                .and_then(Option::as_ref)
                .filter(|duration| **duration != 0.0)
                .or_else(|| {
                    fallback
                        .duration_ms
                        .as_ref()
                        .and_then(Option::as_ref)
                        .filter(|duration| **duration != 0.0)
                })
                .copied(),
        ),
    }
}

fn identity(song: &BackupSongRef) -> (String, String) {
    (song.source.clone(), song.song_id.clone())
}

pub fn merge_backup_favorites(
    preferred_songs: &[BackupSongRef],
    fallback_songs: &[BackupSongRef],
    now_ms: f64,
) -> Vec<BackupSongRef> {
    let mut merged = Vec::<BackupSongRef>::new();
    let mut positions = HashMap::<(String, String), usize>::new();
    for song in preferred_songs.iter().chain(fallback_songs) {
        if song.song_id.is_empty() {
            continue;
        }
        let key = identity(song);
        if let Some(index) = positions.get(&key).copied() {
            merged[index] = merge_song(&merged[index], song, now_ms);
            continue;
        }
        positions.insert(key, merged.len());
        merged.push(song.clone());
    }
    merged
}

pub fn merge_backup_playlist_songs(
    preferred_songs: &[BackupSongRef],
    fallback_songs: &[BackupSongRef],
    now_ms: f64,
) -> Vec<BackupSongRef> {
    let fallback_by_key = fallback_songs
        .iter()
        .map(|song| (identity(song), song))
        .collect::<HashMap<_, _>>();
    let preferred_keys = preferred_songs.iter().map(identity).collect::<HashSet<_>>();
    let mut merged = preferred_songs
        .iter()
        .map(|song| match fallback_by_key.get(&identity(song)) {
            Some(fallback) => merge_song(song, fallback, now_ms),
            None => song.clone(),
        })
        .collect::<Vec<_>>();
    merged.extend(
        fallback_songs
            .iter()
            .filter(|song| !preferred_keys.contains(&identity(song)))
            .cloned(),
    );
    merged
}

pub fn derive_online_favorites_for_backup(
    like_song_ids: &[i64],
    raw_favorites: &[BackupSongRef],
    now_ms: f64,
) -> Vec<BackupSongRef> {
    let mut favorites = raw_favorites.to_vec();
    if like_song_ids.is_empty() {
        favorites.sort_by(|left, right| right.added_at_ms.total_cmp(&left.added_at_ms));
        return favorites;
    }

    let mut netease_ids = Vec::new();
    for id in like_song_ids {
        if !netease_ids.contains(id) {
            netease_ids.push(*id);
        }
    }
    let mut result = favorites
        .iter()
        .filter(|song| song.source != NETEASE_BACKUP_SOURCE)
        .cloned()
        .collect::<Vec<_>>();
    for song_id in netease_ids {
        let existing = favorites.iter().rev().find(|song| {
            song.source == NETEASE_BACKUP_SOURCE && song.song_id == song_id.to_string()
        });
        result.push(existing.cloned().unwrap_or_else(|| BackupSongRef {
            source: NETEASE_BACKUP_SOURCE.to_owned(),
            song_id: song_id.to_string(),
            added_at_ms: now_ms,
            name: Some(None),
            artist: Some(None),
            album: Some(None),
            cover: Some(None),
            duration_ms: Some(None),
        }));
    }
    result.sort_by(|left, right| right.added_at_ms.total_cmp(&left.added_at_ms));
    result
}
