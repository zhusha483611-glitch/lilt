use crate::backup::entries::{normalize_lx_source, normalize_preference_entry};
use crate::backup::normalize::{normalize_online_playlist, normalize_song_ref};
use crate::backup::summary::build_summary;
use crate::model::backup::{BackupItemKey, WebDavBackupData, WebDavBackupPayload};
use serde_json::{Map, Value};
use std::collections::HashMap;

pub fn parse_legacy_backup_data(value: &Value) -> Option<Value> {
    let record = value.as_object()?;
    (record.get("version").is_some_and(js_truthy)
        || record.get("exportDate").is_some_and(js_truthy))
    .then(|| value.clone())
}

fn js_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(value) => value.as_f64().is_some_and(|value| value != 0.0),
        Value::String(value) => !value.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

fn js_string(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(value) => value.to_string(),
        Value::Number(value) => value.to_string(),
        Value::String(value) => value.clone(),
        Value::Array(values) => values
            .iter()
            .map(|value| match value {
                Value::Null => String::new(),
                _ => js_string(value),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_owned(),
    }
}

fn parse_integer_prefix(value: &str) -> Option<f64> {
    let value = value.trim_start();
    let (negative, digits) = match value.as_bytes().first() {
        Some(b'-') => (true, &value[1..]),
        Some(b'+') => (false, &value[1..]),
        _ => (false, value),
    };
    let digit_count = digits.bytes().take_while(u8::is_ascii_digit).count();
    if digit_count == 0 {
        return None;
    }
    let parsed = digits[..digit_count].parse::<f64>().ok()?;
    Some(if negative { -parsed } else { parsed })
}

fn string_or_default(record: &Map<String, Value>, key: &str, fallback: &str) -> String {
    record
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or(fallback)
        .to_owned()
}

fn nullable_string(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(str::to_owned)
}

fn normalize_included_items(record: &Map<String, Value>) -> Vec<BackupItemKey> {
    let Some(value) = record.get("includedItems") else {
        return vec![
            BackupItemKey::OnlineFavorites,
            BackupItemKey::OnlinePlaylists,
            BackupItemKey::NeteaseCookie,
            BackupItemKey::LxSources,
        ];
    };
    let Some(values) = value.as_array() else {
        return Vec::new();
    };

    let mut items = Vec::new();
    for value in values {
        let Some(item) = value.as_str().and_then(|value| match value {
            "onlineFavorites" => Some(BackupItemKey::OnlineFavorites),
            "onlinePlaylists" => Some(BackupItemKey::OnlinePlaylists),
            "neteaseCookie" => Some(BackupItemKey::NeteaseCookie),
            "lxSources" => Some(BackupItemKey::LxSources),
            _ => None,
        }) else {
            continue;
        };
        if !items.contains(&item) {
            items.push(item);
        }
    }
    items
}

fn normalize_local_favorite_ids(raw_data: &Map<String, Value>) -> Vec<f64> {
    raw_data
        .get("localFavoriteSongIds")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|value| parse_integer_prefix(&js_string(value)))
        .collect()
}

fn looks_like_online_playlist_record(value: &Value) -> bool {
    let Some(record) = value.as_object() else {
        return false;
    };
    [
        "externalSource",
        "externalId",
        "externalType",
        "sourceId",
        "importedAt",
    ]
    .iter()
    .any(|key| record.get(*key).is_some_and(Value::is_string))
}

fn playlist_identity(playlist: &crate::model::backup::BackupOnlinePlaylist) -> String {
    let source = playlist
        .external_source
        .as_ref()
        .and_then(Option::as_deref)
        .unwrap_or_default();
    let id = playlist
        .external_id
        .as_ref()
        .and_then(Option::as_deref)
        .unwrap_or_default();
    format!("{source}:{id}:{}", playlist.id)
}

fn extract_online_favorites(
    raw_data: &Map<String, Value>,
    now_ms: f64,
) -> Vec<crate::model::backup::BackupSongRef> {
    let raw_favorites = raw_data
        .get("onlineFavorites")
        .and_then(Value::as_array)
        .or_else(|| raw_data.get("favorites").and_then(Value::as_array));
    raw_favorites
        .into_iter()
        .flatten()
        .filter_map(|item| normalize_song_ref(item, now_ms))
        .collect()
}

fn extract_online_playlists(
    raw_data: &Map<String, Value>,
    now_ms: f64,
) -> Vec<crate::model::backup::BackupOnlinePlaylist> {
    let fallback_candidates = raw_data
        .get("playlists")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|item| looks_like_online_playlist_record(item));
    let primary_candidates = raw_data
        .get("onlinePlaylists")
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    let mut playlists = Vec::new();
    let mut positions = HashMap::<String, usize>::new();
    for candidate in fallback_candidates.chain(primary_candidates) {
        let Some(playlist) = normalize_online_playlist(candidate, now_ms) else {
            continue;
        };
        let key = playlist_identity(&playlist);
        if let Some(position) = positions.get(&key).copied() {
            playlists[position] = playlist;
            continue;
        }
        positions.insert(key, playlists.len());
        playlists.push(playlist);
    }
    playlists
}

pub fn parse_webdav_backup_data(
    value: &Value,
    now_ms: f64,
    now_iso: &str,
) -> Result<WebDavBackupData, String> {
    let Some(record) = value.as_object() else {
        return Err("备份文件不是合法 JSON 对象".to_owned());
    };
    let raw_data = record
        .get("data")
        .and_then(Value::as_object)
        .unwrap_or(record);
    let online_favorites = extract_online_favorites(raw_data, now_ms);
    let online_playlists = extract_online_playlists(raw_data, now_ms);
    let settings = raw_data
        .get("settings")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(normalize_preference_entry)
        .collect();
    let lx_sources = raw_data
        .get("lxSources")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| normalize_lx_source(item, now_iso))
        .collect();
    let data = WebDavBackupPayload {
        local_favorite_song_ids: normalize_local_favorite_ids(raw_data),
        local_playlists: raw_data
            .get("localPlaylists")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
        online_favorites,
        online_playlists,
        settings,
        netease_cookie: nullable_string(raw_data.get("neteaseCookie")),
        lx_sources,
        active_lx_source_id: nullable_string(raw_data.get("activeLxSourceId")),
    };

    let schema_version = record
        .get("schemaVersion")
        .filter(|value| !value.is_null())
        .map(js_string)
        .and_then(|value| parse_integer_prefix(&value))
        .filter(|version| *version != 0.0 && version.is_finite())
        .map(|version| version as i64)
        .unwrap_or(1);
    let included_items = Some(Some(normalize_included_items(record)));
    let summary = Some(build_summary(&data));

    Ok(WebDavBackupData {
        schema_version,
        created_at: string_or_default(record, "createdAt", now_iso),
        app_version: string_or_default(record, "appVersion", ""),
        platform: string_or_default(record, "platform", "unknown"),
        included_items,
        summary,
        data,
    })
}
