use lilt::model::api_stats::{AdminStats, ApiResponse, DailyStats, PlatformStats, UserLibrary};
use lilt::model::catalog::Playlist;
use lilt::model::song::{Platform, Song};

#[test]
fn generic_api_response_preserves_envelope_fields() {
    let response: ApiResponse<Vec<String>> = serde_json::from_value(serde_json::json!({
        "code": 0, "message": "ok", "data": ["one"]
    }))
    .unwrap();
    assert_eq!(response.code, 0);
    assert_eq!(serde_json::to_value(response).unwrap()["data"][0], "one");
}

#[test]
fn user_library_round_trips_all_song_collections() {
    let stored = serde_json::json!({
        "favorites": [], "recentlyPlayed": [], "playlists": [], "downloadedSongs": []
    });
    let library: UserLibrary = serde_json::from_value(stored.clone()).unwrap();
    assert_eq!(serde_json::to_value(library).unwrap(), stored);
}

#[test]
fn platform_daily_and_admin_statistics_keep_nested_contract() {
    let stats: AdminStats = serde_json::from_value(serde_json::json!({
        "today": {
            "date":"2026-01-01",
            "totalRequests":4,
            "byPlatform":[{"platform":"netease","requests":4,"successRate":1.0}],
            "byType":[{"type":"search","count":4}]
        },
        "week":[], "month":[], "qps":1.5
    }))
    .unwrap();
    let encoded = serde_json::to_value(stats).unwrap();
    assert_eq!(encoded["today"]["byPlatform"][0]["successRate"], 1.0);
    assert_eq!(encoded["qps"], 1.5);

    let _: Option<PlatformStats> = None;
    let _: Option<DailyStats> = None;
    let _: Option<Playlist> = None;
    let _: Option<Platform> = None;
    let _: Option<Song> = None;
}
