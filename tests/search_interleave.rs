use lilt::domain::search::{PlatformBucket, has_more, interleave_platform_buckets};
use lilt::model::song::Platform;

fn bucket(platform: Platform, items: &[&str]) -> PlatformBucket<String> {
    PlatformBucket {
        platform,
        items: items.iter().map(|item| (*item).to_owned()).collect(),
    }
}

#[test]
fn interleaves_items_round_robin_in_requested_platform_order() {
    let buckets = [
        bucket(Platform::Qq, &["q1", "q2", "q3"]),
        bucket(Platform::Netease, &["n1", "n2"]),
        bucket(Platform::Migu, &["m1"]),
    ];
    let order = [Platform::Netease, Platform::Qq, Platform::Migu];

    let merged = interleave_platform_buckets(&buckets, &order);

    assert_eq!(
        merged.into_iter().map(String::as_str).collect::<Vec<_>>(),
        ["n1", "q1", "m1", "n2", "q2", "q3"]
    );
}

#[test]
fn missing_platforms_are_skipped_and_first_matching_bucket_wins() {
    let buckets = [
        bucket(Platform::Qq, &["first"]),
        bucket(Platform::Netease, &["n1"]),
        bucket(Platform::Qq, &["duplicate"]),
    ];
    let order = [Platform::Kugou, Platform::Qq, Platform::Netease];

    let merged = interleave_platform_buckets(&buckets, &order);

    assert_eq!(
        merged.into_iter().map(String::as_str).collect::<Vec<_>>(),
        ["first", "n1"]
    );
}

#[test]
fn duplicate_platforms_in_order_repeat_that_platform_bucket() {
    let buckets = [
        bucket(Platform::Qq, &["q1", "q2"]),
        bucket(Platform::Migu, &["m1"]),
    ];
    let order = [Platform::Qq, Platform::Migu, Platform::Qq];

    let merged = interleave_platform_buckets(&buckets, &order);

    assert_eq!(
        merged.into_iter().map(String::as_str).collect::<Vec<_>>(),
        ["q1", "m1", "q1", "q2", "q2"]
    );
}

#[test]
fn empty_buckets_or_order_produce_no_items() {
    let buckets = [
        bucket(Platform::Qq, &["q1"]),
        bucket(Platform::Netease, &[]),
    ];

    assert!(interleave_platform_buckets::<String>(&buckets, &[]).is_empty());
    assert!(interleave_platform_buckets::<String>(&[], &[Platform::Qq]).is_empty());
    assert!(interleave_platform_buckets::<String>(&buckets, &[Platform::Netease]).is_empty());
}

#[test]
fn pagination_prefers_positive_all_page_over_total_and_count() {
    assert!(has_more(2.0, 20.0, 100.0, 0.0, Some(3.0)));
    assert!(!has_more(3.0, 20.0, 1_000.0, 20.0, Some(3.0)));
    assert!(has_more(1.0, 20.0, 1_000.0, 0.0, Some(0.0)));
}

#[test]
fn pagination_uses_positive_total_when_all_page_is_missing_or_nonpositive() {
    assert!(has_more(2.0, 20.0, 41.0, 0.0, None));
    assert!(!has_more(2.0, 20.0, 40.0, 20.0, Some(-1.0)));
    assert!(has_more(1.0, 20.0, 0.0, 20.0, None));
}

#[test]
fn pagination_falls_back_to_count_when_total_is_not_positive() {
    assert!(has_more(1.0, 20.0, 0.0, 20.0, None));
    assert!(!has_more(1.0, 20.0, -1.0, 19.0, None));
}
