use serde::{Deserialize, Serialize};

use super::catalog::Playlist;
use super::song::{Platform, Song};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiResponse<T> {
    pub code: i64,
    pub message: String,
    pub data: T,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserLibrary {
    pub favorites: Vec<Song>,
    pub recently_played: Vec<Song>,
    pub playlists: Vec<Playlist>,
    pub downloaded_songs: Vec<Song>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformStats {
    pub platform: Platform,
    pub requests: u64,
    pub success_rate: f64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestTypeStats {
    #[serde(rename = "type")]
    pub request_type: String,
    pub count: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyStats {
    pub date: String,
    pub total_requests: u64,
    pub by_platform: Vec<PlatformStats>,
    pub by_type: Vec<RequestTypeStats>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminStats {
    pub today: DailyStats,
    pub week: Vec<DailyStats>,
    pub month: Vec<DailyStats>,
    pub qps: f64,
}
