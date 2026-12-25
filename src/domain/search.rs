use crate::model::song::Platform;

pub fn has_more(page: f64, limit: f64, total: f64, count: f64, all_page: Option<f64>) -> bool {
    if let Some(all_page) = all_page.filter(|all_page| *all_page > 0.0) {
        return page < all_page;
    }
    if total > 0.0 {
        return page * limit < total;
    }
    count >= limit
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlatformBucket<T> {
    pub platform: Platform,
    pub items: Vec<T>,
}

pub fn interleave_platform_buckets<'a, T>(
    buckets: &'a [PlatformBucket<T>],
    platform_order: &[Platform],
) -> Vec<&'a T> {
    let ordered_items: Vec<_> = platform_order
        .iter()
        .map(|platform| {
            buckets
                .iter()
                .find(|bucket| bucket.platform == *platform)
                .map(|bucket| bucket.items.as_slice())
        })
        .collect();
    let max_length = ordered_items
        .iter()
        .filter_map(|items| items.map(<[T]>::len))
        .max()
        .unwrap_or(0);
    let mut merged = Vec::new();

    for index in 0..max_length {
        for items in &ordered_items {
            if let Some(item) = items.and_then(|items| items.get(index)) {
                merged.push(item);
            }
        }
    }

    merged
}
