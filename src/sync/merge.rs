use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Clone, Debug, PartialEq)]
pub enum FavoriteSyncChange {
    Add(Value),
    Remove,
    Other { action: String },
}

fn js_string(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::Bool(value) => value.to_string(),
        Value::Number(value) => {
            if let Some(number) = value.as_f64()
                && number.fract() == 0.0
                && number.abs() < 1e21
            {
                return format!("{number:.0}");
            }
            value.to_string()
        }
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

fn song_key(song: &Value) -> String {
    let Some(record) = song.as_object() else {
        return String::new();
    };
    let (Some(id), Some(platform)) = (record.get("id"), record.get("platform")) else {
        return String::new();
    };
    if id.is_null() || platform.is_null() {
        return String::new();
    }
    format!("{}:{}", js_string(platform), js_string(id))
}

pub fn merge_online_favorites(
    local_favorites: &[Value],
    remote_favorites: &[Value],
    changes: &[(String, FavoriteSyncChange)],
) -> Vec<Value> {
    let mut merged = Vec::new();
    let mut seen = HashSet::new();
    for song in local_favorites.iter().chain(remote_favorites) {
        let key = song_key(song);
        if !key.is_empty() && !seen.insert(key) {
            continue;
        }
        merged.push(song.clone());
    }

    let local_by_key = local_favorites
        .iter()
        .map(|song| (song_key(song), song))
        .collect::<HashMap<_, _>>();
    for (key, change) in changes {
        if matches!(change, FavoriteSyncChange::Remove) {
            merged.retain(|song| song_key(song) != *key);
            continue;
        }

        let preferred_song = local_by_key.get(key).copied().or(match change {
            FavoriteSyncChange::Add(song) => Some(song),
            FavoriteSyncChange::Remove | FavoriteSyncChange::Other { .. } => None,
        });
        let Some(preferred_song) = preferred_song else {
            continue;
        };

        if let Some(index) = merged.iter().position(|song| song_key(song) == *key) {
            merged[index] = preferred_song.clone();
        } else {
            merged.insert(0, preferred_song.clone());
        }
    }
    merged
}

pub fn prune_acknowledged_favorite_changes(
    changes: &BTreeMap<String, FavoriteSyncChange>,
    remote_favorites: &[Value],
) -> BTreeMap<String, FavoriteSyncChange> {
    let remote_keys = remote_favorites
        .iter()
        .map(song_key)
        .filter(|key| !key.is_empty())
        .collect::<HashSet<_>>();
    changes
        .iter()
        .filter(|(key, change)| match change {
            FavoriteSyncChange::Add(_) => !remote_keys.contains(*key),
            FavoriteSyncChange::Remove | FavoriteSyncChange::Other { .. } => {
                remote_keys.contains(*key)
            }
        })
        .map(|(key, change)| (key.clone(), change.clone()))
        .collect()
}
