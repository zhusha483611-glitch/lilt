use serde_json::Value;

pub const DEFAULT_CACHE_SETTINGS: CacheSettings = CacheSettings {
    enabled: true,
    max_size_mb: 32.0,
};

pub fn default_expiry_ms(cache_type: &str) -> u64 {
    match cache_type {
        "toplists" | "toplistsV2" | "toplistSongs" | "toplistSongsV2" | "recommendPlaylists"
        | "playlistDetail" | "albumDetail" => 2 * 60 * 60 * 1_000,
        "playlistTags" | "lyrics" | "lyricData" => 24 * 60 * 60 * 1_000,
        "search" => 5 * 60 * 1_000,
        "songUrl" => 60 * 60 * 1_000,
        "songComments" | "songHotComments" => 10 * 60 * 1_000,
        _ => 5 * 60 * 1_000,
    }
}

pub fn effective_expiry_ms(cache_type: &str, requested_ms: Option<f64>) -> f64 {
    requested_ms
        .filter(|value| *value != 0.0 && !value.is_nan())
        .unwrap_or_else(|| default_expiry_ms(cache_type) as f64)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CacheKeyPart<'a> {
    Text(&'a str),
    Number(f64),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CacheSettings {
    pub enabled: bool,
    pub max_size_mb: f64,
}

pub fn cache_key(cache_type: &str, args: &[CacheKeyPart<'_>]) -> String {
    let mut key = cache_type.to_owned();
    for argument in args {
        key.push('-');
        match argument {
            CacheKeyPart::Text(value) => key.push_str(value),
            CacheKeyPart::Number(value) => key.push_str(&js_number(*value)),
        }
    }
    key
}

pub fn is_expired(timestamp_ms: f64, expiry_ms: f64, now_ms: f64) -> bool {
    now_ms.partial_cmp(&(timestamp_ms + expiry_ms)) != Some(std::cmp::Ordering::Less)
}

pub fn normalize_settings(enabled: Option<bool>, max_size_mb: Option<f64>) -> CacheSettings {
    CacheSettings {
        enabled: enabled.unwrap_or(true),
        max_size_mb: max_size_mb
            .filter(|value| value.is_finite() && *value > 0.0)
            .unwrap_or(DEFAULT_CACHE_SETTINGS.max_size_mb),
    }
}

pub fn serialized_size(value: &Value) -> usize {
    serde_json::to_string(value)
        .map(|serialized| serialized.encode_utf16().count())
        .unwrap_or(1_024)
}

pub fn eviction_keys(entries: &[(String, f64, usize)], max_bytes: usize) -> Vec<String> {
    let total_size = entries.iter().map(|(_, _, size)| size).sum::<usize>();
    if total_size <= max_bytes {
        return Vec::new();
    }

    let mut oldest_first: Vec<_> = entries.iter().collect();
    oldest_first.sort_by(|left, right| left.1.total_cmp(&right.1));

    let mut remaining_size = total_size;
    oldest_first
        .into_iter()
        .take_while(|(_, _, size)| {
            if remaining_size <= max_bytes {
                return false;
            }
            remaining_size -= size;
            true
        })
        .map(|(key, _, _)| key.clone())
        .collect()
}

fn js_number(value: f64) -> String {
    if value == 0.0 {
        return "0".to_owned();
    }
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if value == f64::INFINITY {
        return "Infinity".to_owned();
    }
    if value == f64::NEG_INFINITY {
        return "-Infinity".to_owned();
    }
    value.to_string()
}
