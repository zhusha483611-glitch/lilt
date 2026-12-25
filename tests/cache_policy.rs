#[path = "../src/cache.rs"]
mod cache;

use cache::{
    CacheKeyPart, CacheSettings, DEFAULT_CACHE_SETTINGS, cache_key, default_expiry_ms,
    effective_expiry_ms, eviction_keys, is_expired, normalize_settings, serialized_size,
};
use serde_json::json;

#[test]
fn cache_keys_join_type_and_args_without_escaping_or_reordering() {
    assert_eq!(
        cache_key(
            "search",
            &[
                CacheKeyPart::Text("qq"),
                CacheKeyPart::Number(2.0),
                CacheKeyPart::Text("x-y")
            ]
        ),
        "search-qq-2-x-y"
    );
}

#[test]
fn expiry_defaults_keep_the_existing_categories_and_fallback() {
    assert_eq!(default_expiry_ms("toplists"), 7_200_000);
    assert_eq!(default_expiry_ms("playlistTags"), 86_400_000);
    assert_eq!(default_expiry_ms("search"), 300_000);
    assert_eq!(default_expiry_ms("not-cached-by-name"), 300_000);
    assert_eq!(effective_expiry_ms("songUrl", Some(0.0)), 3_600_000.0);
    assert_eq!(effective_expiry_ms("search", Some(-1.0)), -1.0);
    assert_eq!(effective_expiry_ms("search", Some(f64::NAN)), 300_000.0);
}

#[test]
fn cache_entry_expires_at_the_exact_boundary() {
    assert!(!is_expired(1_000.0, 5_000.0, 5_999.0));
    assert!(is_expired(1_000.0, 5_000.0, 6_000.0));
    assert!(is_expired(1_000.0, -1.0, 1_000.0));
}

#[test]
fn settings_keep_enabled_default_and_reject_nonpositive_or_nonfinite_sizes() {
    assert_eq!(normalize_settings(None, None), DEFAULT_CACHE_SETTINGS);
    assert_eq!(
        normalize_settings(Some(false), Some(4.0)),
        CacheSettings {
            enabled: false,
            max_size_mb: 4.0
        }
    );
    assert_eq!(normalize_settings(None, Some(0.0)), DEFAULT_CACHE_SETTINGS);
    assert_eq!(
        normalize_settings(None, Some(f64::INFINITY)),
        DEFAULT_CACHE_SETTINGS
    );
}

#[test]
fn serialized_size_counts_utf16_units_like_javascript_string_length() {
    assert_eq!(serialized_size(&json!("😀")), 4);
    assert_eq!(serialized_size(&json!({"name": "歌"})), 12);
}

#[test]
fn eviction_removes_oldest_entries_only_until_the_limit_is_met() {
    let entries = [
        ("older".to_owned(), 10.0, 4),
        ("newer".to_owned(), 20.0, 5),
        ("newest".to_owned(), 30.0, 7),
    ];

    assert_eq!(eviction_keys(&entries, 11), ["older", "newer"]);
    assert!(eviction_keys(&entries, 16).is_empty());
}
