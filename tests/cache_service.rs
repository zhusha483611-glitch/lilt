use lilt::cache::CacheKeyPart;
use lilt::cache_service::{CacheError, CacheGetResult, CacheService};
use serde_json::json;

#[test]
fn cache_service_reports_miss_hit_and_expired_states() {
    let mut service = CacheService::new();

    assert_eq!(service.get_at("search", &[], 1_000.0), CacheGetResult::Miss);
    service
        .set_at("search", json!({"items": ["a"]}), Some(100.0), &[], 1_000.0)
        .unwrap();

    assert_eq!(
        service.get_at("search", &[], 1_099.0),
        CacheGetResult::Hit(json!({"items": ["a"]}))
    );
    assert_eq!(
        service.get_at("search", &[], 1_100.0),
        CacheGetResult::Expired
    );
    assert_eq!(service.get_at("search", &[], 1_100.0), CacheGetResult::Miss);

    let stats = service.stats_at(1_100.0);
    assert_eq!(stats.hits, 1);
    assert_eq!(stats.misses, 2);
    assert_eq!(stats.expired, 1);
}

#[test]
fn cache_service_preserves_key_and_default_ttl_rules() {
    let mut service = CacheService::new();
    service
        .set_at(
            "songUrl",
            json!("https://example.test/song"),
            None,
            &[CacheKeyPart::Text("qq"), CacheKeyPart::Number(42.0)],
            10_000.0,
        )
        .unwrap();

    assert_eq!(
        service.get_key_at("songUrl-qq-42", 3_609_999.0),
        CacheGetResult::Hit(json!("https://example.test/song"))
    );
    assert_eq!(
        service.get_key_at("songUrl-qq-42", 3_610_000.0),
        CacheGetResult::Expired
    );
}

#[test]
fn cache_service_disabled_setting_clears_and_blocks_writes() {
    let mut service = CacheService::new();
    service
        .set_at("search", json!(1), Some(1_000.0), &[], 1_000.0)
        .unwrap();
    assert_eq!(service.stats_at(1_000.0).entries, 1);

    let settings = service.update_settings(Some(false), None);
    assert!(!settings.enabled);
    assert_eq!(service.stats_at(1_000.0).entries, 0);
    let result = service
        .set_at("search", json!(2), Some(1_000.0), &[], 1_000.0)
        .unwrap();
    assert!(!result.stored);
    assert_eq!(service.get_at("search", &[], 1_000.0), CacheGetResult::Miss);
}

#[test]
fn cache_service_evicts_oldest_entries_to_fit_capacity() {
    let mut service = CacheService::with_settings(lilt::cache::CacheSettings {
        enabled: true,
        max_size_mb: 0.00001,
    });
    service
        .set_at("one", json!("1234"), Some(60_000.0), &[], 1_000.0)
        .unwrap();
    service
        .set_at("two", json!("5678"), Some(60_000.0), &[], 2_000.0)
        .unwrap();
    service
        .set_at("three", json!("9012"), Some(60_000.0), &[], 3_000.0)
        .unwrap();

    assert_eq!(service.get_key_at("one", 3_000.0), CacheGetResult::Miss);
    assert_eq!(service.get_key_at("two", 3_000.0), CacheGetResult::Miss);
    assert_eq!(
        service.get_key_at("three", 3_000.0),
        CacheGetResult::Hit(json!("9012"))
    );
    assert!(service.stats_at(3_000.0).evictions >= 2);
}

#[test]
fn cache_service_cleanup_and_clear_report_removed_entries_and_size() {
    let mut service = CacheService::new();
    service
        .set_at("first", json!({"x": 1}), Some(10.0), &[], 100.0)
        .unwrap();
    service
        .set_at("second", json!({"x": 2}), Some(1000.0), &[], 100.0)
        .unwrap();
    assert!(service.stats_at(100.0).size_bytes > 0);
    assert_eq!(service.cleanup_at(110.0), 1);
    assert_eq!(service.stats_at(110.0).entries, 1);
    assert_eq!(service.clear(), 1);
    assert_eq!(service.stats_at(110.0).size_bytes, 0);
}

#[test]
fn cache_service_rejects_non_finite_clock_as_an_error_state() {
    let mut service = CacheService::new();
    assert_eq!(
        service.get_key_at("search", f64::NAN),
        CacheGetResult::Error(CacheError::InvalidClock)
    );
    assert_eq!(service.stats_at(0.0).errors, 1);
}
