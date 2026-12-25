//! Migu search, resource information and comments API.

use md5::{Digest, Md5};
use serde::Deserialize;

use crate::error::{AppError, AppResult};
use crate::model::catalog::{
    AlbumDetail, PaginatedSongsResult, PlaylistDetail, PlaylistSummary, RecommendPlaylist,
    RecommendPlaylistPage, Toplist,
};
use crate::model::lyrics_comments::{SongComment, SongCommentPage, SongCommentUser};
use crate::model::song::{LxSongMeta, LxSourcePlatform, Song, SongPlatform};
use crate::music_api::http::{HttpMethod, HttpRequest, request};

const SEARCH_URL: &str = "https://jadeite.migu.cn/music_search/v3/search/searchAll";
const DETAILS_URL: &str = "https://c.musicapp.migu.cn/MIGUM2.0/v1.0/content/resourceinfo.do";
const COMMENT_URL: &str = "https://app.c.nf.migu.cn/MIGUM3.0/user/comment/stack/v1.0";
const APP_SECRET: &str = "6cdc72a439cef99a3418d2a78aa28c73";
const APP_SUFFIX: &str = "yyapp2d16148780a1dcc7408e06336b98cfd50";
const DEVICE_ID: &str = "963B7AA0D21511ED807EE5846EC87D20";
const CHANNEL: &str = "0146921";
const USER_AGENT: &str = "Mozilla/5.0 (Linux; U; Android 11.0.0; zh-cn; MI 11 Build/OPR1.170623.032) AppleWebKit/534.30 (KHTML, like Gecko) Version/4.0 Mobile Safari/534.30";
const COMMENT_USER_AGENT: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 13_2_3 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/13.0.3 Mobile/15E148 Safari/604.1";
const PLAYLIST_SEARCH_URL: &str = "https://jadeite.migu.cn/music_search/v3/search/searchAll";
const PLAYLIST_DETAIL_URL: &str = "https://app.c.nf.migu.cn/MIGUM3.0/resource/playlist/song/v2.0";
const ALBUM_SONG_URL: &str = "https://app.c.nf.migu.cn/MIGUM2.0/v1.0/content/queryAlbumSong";
const TOPLIST_URL: &str = "https://app.c.nf.migu.cn/MIGUM2.0/v1.0/content/querycontentbyId.do";

#[derive(Clone, Debug, PartialEq)]
pub struct MiguSearchResult {
    pub list: Vec<Song>,
    pub total: u64,
    pub page: u64,
    pub limit: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MiguSongDetails {
    pub songs: Vec<Song>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MiguPlaylistSearchResult {
    pub playlists: Vec<PlaylistSummary>,
    pub total: u64,
    pub page: u64,
    pub limit: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MiguToplistResult {
    pub toplist: Toplist,
    pub songs: Vec<Song>,
    pub total: u64,
    pub page: u64,
    pub limit: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Default)]
struct SearchResponse {
    #[serde(default)]
    code: String,
    #[serde(default, rename = "songResultData")]
    result: Option<SearchResultData>,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Default)]
struct SearchResultData {
    #[serde(default, rename = "totalCount")]
    total: serde_json::Value,
    #[serde(default, rename = "resultList")]
    groups: Vec<Vec<SearchSong>>,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Default)]
struct SearchSong {
    #[serde(default, rename = "songId")]
    song_id: String,
    #[serde(default, rename = "copyrightId")]
    copyright_id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    album: String,
    #[serde(default, rename = "albumId")]
    album_id: String,
    #[serde(default, rename = "singerList")]
    singers: Vec<Singer>,
    #[serde(default, rename = "duration")]
    duration: serde_json::Value,
    #[serde(default, rename = "img3")]
    img3: String,
    #[serde(default, rename = "img2")]
    img2: String,
    #[serde(default, rename = "img1")]
    img1: String,
    #[serde(default, rename = "lrcUrl")]
    lrc_url: Option<String>,
    #[serde(default, rename = "mrcurl")]
    mrc_url: Option<String>,
    #[serde(default, rename = "trcUrl")]
    trc_url: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Default)]
struct Singer {
    #[serde(default)]
    name: String,
}

#[derive(Deserialize, Default)]
struct DetailsResponse {
    #[serde(default)]
    code: String,
    #[serde(default)]
    data: Option<DetailsData>,
    #[serde(default)]
    resource: Vec<DetailSong>,
}

#[derive(Deserialize, Default)]
struct DetailsData {
    #[serde(default)]
    resource: Vec<DetailSong>,
}

#[derive(Deserialize, Default)]
struct DetailSong {
    #[serde(default, rename = "songId")]
    song_id: String,
    #[serde(default, rename = "copyrightId")]
    copyright_id: String,
    #[serde(default, rename = "songName")]
    name: String,
    #[serde(default)]
    album: String,
    #[serde(default, rename = "albumId")]
    album_id: String,
    #[serde(default, rename = "artists")]
    artists: Vec<DetailArtist>,
    #[serde(default)]
    length: String,
    #[serde(default, rename = "albumImgs")]
    album_images: Vec<Image>,
    #[serde(default, rename = "lrcUrl")]
    lrc_url: Option<String>,
    #[serde(default, rename = "mrcUrl")]
    mrc_url: Option<String>,
    #[serde(default, rename = "trcUrl")]
    trc_url: Option<String>,
}

#[derive(Deserialize, Default)]
struct DetailArtist {
    #[serde(default)]
    name: String,
}

#[derive(Deserialize, Default)]
struct Image {
    #[serde(default)]
    img: String,
}

#[derive(Deserialize, Default)]
struct CommentResponse {
    #[serde(default)]
    code: String,
    #[serde(default)]
    data: Option<CommentData>,
}

#[derive(Deserialize, Default)]
struct CommentData {
    #[serde(default, rename = "commentNums")]
    comment_count: serde_json::Value,
    #[serde(default, rename = "cfgHotCount")]
    hot_count: serde_json::Value,
    #[serde(default)]
    comments: Vec<CommentItem>,
    #[serde(default, rename = "hotComments")]
    hot_comments: Vec<CommentItem>,
    #[serde(default, rename = "mainCommentItem")]
    main_comment: Option<MainComment>,
    #[serde(default, rename = "replyTotalCount")]
    reply_count: serde_json::Value,
}

#[derive(Deserialize, Default)]
struct MainComment {
    #[serde(default, rename = "replyComments")]
    replies: Vec<CommentItem>,
}

#[derive(Deserialize, Default)]
struct CommentItem {
    #[serde(default, rename = "commentId")]
    id: String,
    #[serde(default, rename = "commentInfo")]
    text: String,
    #[serde(default, rename = "commentTime")]
    time: String,
    #[serde(default, rename = "replyTotalCount")]
    reply_count: serde_json::Value,
    #[serde(default)]
    user: Option<CommentUser>,
    #[serde(default, rename = "opNumItem")]
    likes: Option<LikeCount>,
    #[serde(default, rename = "replyComments")]
    replies: Vec<CommentItem>,
    #[serde(default, rename = "replyId")]
    reply_id: String,
    #[serde(default, rename = "replyInfo")]
    reply_text: String,
    #[serde(default, rename = "replyTime")]
    reply_time: String,
}

#[derive(Deserialize, Default)]
struct CommentUser {
    #[serde(default, rename = "userId")]
    id: String,
    #[serde(default, rename = "nickName")]
    name: String,
    #[serde(default, rename = "middleIcon")]
    middle_avatar: String,
    #[serde(default, rename = "bigIcon")]
    big_avatar: String,
    #[serde(default, rename = "smallIcon")]
    small_avatar: String,
}

#[derive(Deserialize, Default)]
struct LikeCount {
    #[serde(default, rename = "thumbNum")]
    count: serde_json::Value,
}

fn value_u64(value: &serde_json::Value) -> u64 {
    value
        .as_u64()
        .or_else(|| value.as_str().and_then(|s| s.parse().ok()))
        .unwrap_or(0)
}

fn md5_hex(input: &str) -> String {
    let mut hasher = Md5::new();
    hasher.update(input.as_bytes());
    format!("{:x}", hasher.finalize())
}

/// Returns the fixed device id and MD5 signature used by Migu's search API.
pub fn create_signature(timestamp: &str, query: &str) -> (String, String) {
    let sign = md5_hex(&format!(
        "{query}{APP_SECRET}{APP_SUFFIX}{DEVICE_ID}{timestamp}"
    ));
    (DEVICE_ID.to_owned(), sign)
}

fn normalize_cover(value: &str) -> Option<String> {
    if value.is_empty() {
        return None;
    }
    if value.starts_with("http://") || value.starts_with("https://") {
        return Some(value.to_owned());
    }
    Some(format!("http://d.musicapp.migu.cn{value}"))
}

fn parse_duration(value: &serde_json::Value) -> f64 {
    if let Some(n) = value.as_f64() {
        return n;
    }
    let text = value.as_str().unwrap_or("");
    if let Ok(n) = text.parse::<f64>() {
        return n;
    }
    let mut result = 0.0;
    for part in text.split(':') {
        result = result * 60.0 + part.parse::<f64>().unwrap_or(0.0);
    }
    result
}

fn join_singers(singers: impl IntoIterator<Item = String>) -> String {
    singers
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

fn map_search_song(item: SearchSong) -> Song {
    let id = if item.song_id.is_empty() {
        item.copyright_id.clone()
    } else {
        item.song_id.clone()
    };
    let artist = join_singers(item.singers.into_iter().map(|s| s.name));
    let cover = [&item.img3, &item.img2, &item.img1]
        .iter()
        .find_map(|s| normalize_cover(s));
    Song {
        id: id.clone(),
        name: item.name,
        artist,
        artists: None,
        album: item.album,
        album_id: (!item.album_id.is_empty()).then_some(item.album_id),
        duration: parse_duration(&item.duration),
        cover: cover.clone(),
        url: None,
        lrc: None,
        platform: SongPlatform::Migu,
        quality: None,
        lx: Some(LxSongMeta {
            source: LxSourcePlatform::Mg,
            songmid: Some(id),
            song_id: None,
            album_id: None,
            album_mid: None,
            str_media_mid: None,
            hash: None,
            copyright_id: (!item.copyright_id.is_empty()).then_some(item.copyright_id),
            lrc_url: item.lrc_url,
            mrc_url: item.mrc_url,
            trc_url: item.trc_url,
            interval: None,
            album_name: None,
            img: cover,
            types: None,
            quality_details: None,
        }),
        local_path: None,
        local_folder: None,
        local_file_size: None,
        local_modified_at: None,
        local_track_no: None,
        local_disc_no: None,
        replay_gain: None,
    }
}

fn map_detail_song(item: DetailSong, fallback_id: &str) -> Song {
    let id = if item.song_id.is_empty() {
        fallback_id.to_owned()
    } else {
        item.song_id.clone()
    };
    let artist = join_singers(item.artists.into_iter().map(|s| s.name));
    let cover = item
        .album_images
        .iter()
        .find_map(|i| normalize_cover(&i.img));
    let duration = parse_duration(&serde_json::Value::String(item.length));
    Song {
        id: id.clone(),
        name: item.name,
        artist,
        artists: None,
        album: item.album,
        album_id: (!item.album_id.is_empty()).then_some(item.album_id),
        duration,
        cover: cover.clone(),
        url: None,
        lrc: None,
        platform: SongPlatform::Migu,
        quality: None,
        lx: Some(LxSongMeta {
            source: LxSourcePlatform::Mg,
            songmid: Some(id),
            song_id: None,
            album_id: None,
            album_mid: None,
            str_media_mid: None,
            hash: None,
            copyright_id: (!item.copyright_id.is_empty()).then_some(item.copyright_id),
            lrc_url: item.lrc_url,
            mrc_url: item.mrc_url,
            trc_url: item.trc_url,
            interval: None,
            album_name: None,
            img: cover,
            types: None,
            quality_details: None,
        }),
        local_path: None,
        local_folder: None,
        local_file_size: None,
        local_modified_at: None,
        local_track_no: None,
        local_disc_no: None,
        replay_gain: None,
    }
}

pub fn build_search_request(query: &str, page: u64, limit: u64, timestamp: &str) -> HttpRequest {
    let (device_id, sign) = create_signature(timestamp, query);
    HttpRequest::get(SEARCH_URL)
        .query("isCorrect", "0")
        .query("isCopyright", "1")
        .query("searchSwitch", r#"{"song":1,"album":0,"singer":0,"tagSong":1,"mvSong":0,"bestShow":1,"songlist":0,"lyricSong":0}"#)
        .query("pageSize", limit.max(1).to_string()).query("text", query).query("pageNo", page.max(1).to_string()).query("sort", "0").query("sid", "USS")
        .header("uiVersion", "A_music_3.6.1").header("deviceId", device_id).header("timestamp", timestamp)
        .header("sign", sign).header("channel", CHANNEL).header("user-agent", USER_AGENT)
}

pub fn build_details_request(song_id: &str) -> AppResult<HttpRequest> {
    if song_id.trim().is_empty() {
        return Err(AppError::InvalidInput(
            "Migu song ID cannot be empty".to_owned(),
        ));
    }
    let body = format!(
        "resourceId={}",
        url::form_urlencoded::byte_serialize(song_id.as_bytes()).collect::<String>()
    );
    Ok(HttpRequest::new(HttpMethod::Post, DETAILS_URL)
        .query("resourceType", "2")
        .header("content-type", "application/x-www-form-urlencoded")
        .body(body.into_bytes()))
}

fn build_comment_request(
    song_id: &str,
    page: u64,
    limit: u64,
    hot: bool,
    cursor: Option<&str>,
) -> HttpRequest {
    let mut request = HttpRequest::get(COMMENT_URL)
        .query("pageSize", limit.max(1).to_string())
        .query("queryType", if hot { "2" } else { "1" })
        .query("resourceId", song_id)
        .query("resourceType", "2")
        .header("user-agent", COMMENT_USER_AGENT);
    if hot {
        request = request.query(
            "hotCommentStart",
            limit
                .max(1)
                .saturating_mul(page.saturating_sub(1))
                .to_string(),
        );
    } else {
        request = request.query("commentId", cursor.unwrap_or(""));
    }
    request
}

pub fn build_comments_request(
    song_id: &str,
    page: u64,
    limit: u64,
    cursor: Option<&str>,
) -> HttpRequest {
    build_comment_request(song_id, page, limit, false, cursor)
}
pub fn build_hot_comments_request(song_id: &str, page: u64, limit: u64) -> HttpRequest {
    build_comment_request(song_id, page, limit, true, None)
}

pub async fn search(query: &str, page: u64, limit: u64) -> AppResult<MiguSearchResult> {
    let timestamp = chrono::Utc::now().timestamp_millis().to_string();
    let response = request(build_search_request(query, page, limit, &timestamp)).await?;
    let body: SearchResponse = serde_json::from_slice(&response.body)
        .map_err(|error| AppError::Parse(error.to_string()))?;
    if body.code != "000000" {
        return Err(AppError::Network(format!(
            "Migu search failed: {}",
            body.code
        )));
    }
    let result = body.result.unwrap_or_default();
    let list = result
        .groups
        .into_iter()
        .flatten()
        .map(map_search_song)
        .collect();
    Ok(MiguSearchResult {
        list,
        total: value_u64(&result.total),
        page: page.max(1),
        limit: limit.max(1),
    })
}

pub async fn details(song_id: &str) -> AppResult<MiguSongDetails> {
    let response = request(build_details_request(song_id)?).await?;
    let body: DetailsResponse = serde_json::from_slice(&response.body)
        .map_err(|error| AppError::Parse(error.to_string()))?;
    if body.code != "000000" {
        return Err(AppError::Network(format!(
            "Migu details failed: {}",
            body.code
        )));
    }
    let details = body.data.map(|data| data.resource).unwrap_or(body.resource);
    let songs = details
        .into_iter()
        .map(|song| map_detail_song(song, song_id))
        .collect();
    Ok(MiguSongDetails { songs })
}

fn timestamp_ms(value: &str) -> Option<f64> {
    if let Ok(number) = value.parse::<f64>() {
        return Some(if number < 1_000_000_000_000.0 {
            number * 1000.0
        } else {
            number
        });
    }
    chrono::DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|date| date.timestamp_millis() as f64)
}

fn map_comment(item: CommentItem) -> SongComment {
    let user = item.user.unwrap_or_default();
    let avatar = [&user.middle_avatar, &user.big_avatar, &user.small_avatar]
        .iter()
        .find(|s| !s.is_empty())
        .map(|s| (*s).clone());
    let reply = if item.replies.is_empty() {
        None
    } else {
        Some(item.replies.into_iter().map(map_comment).collect())
    };
    let id = if item.id.is_empty() {
        item.reply_id
    } else {
        item.id
    };
    let text = if item.text.is_empty() {
        item.reply_text
    } else {
        item.text
    };
    let time = if item.time.is_empty() {
        item.reply_time
    } else {
        item.time
    };
    SongComment {
        id,
        root_id: None,
        text,
        time: timestamp_ms(&time),
        time_str: timestamp_ms(&time).map(|ts| {
            chrono::DateTime::from_timestamp_millis(ts as i64)
                .map(|d| d.format("%Y-%m-%d %H:%M:%S").to_string())
                .unwrap_or_default()
        }),
        location: None,
        images: None,
        liked_count: item.likes.map(|l| value_u64(&l.count)),
        liked: None,
        reply_num: Some(value_u64(&item.reply_count)),
        user: SongCommentUser {
            id: (!user.id.is_empty()).then_some(user.id),
            name: user.name,
            avatar,
        },
        reply,
    }
}

fn map_comments(
    body: CommentResponse,
    page: u64,
    limit: u64,
    hot: bool,
    reply: bool,
) -> AppResult<SongCommentPage> {
    if body.code != "000000" {
        return Err(AppError::Network("Migu comments request failed".to_owned()));
    }
    let data = body.data.unwrap_or_default();
    let (total, comments) = if reply {
        (
            value_u64(&data.reply_count),
            data.main_comment
                .map(|item| item.replies)
                .unwrap_or_default(),
        )
    } else if hot {
        (value_u64(&data.hot_count), data.hot_comments)
    } else {
        (value_u64(&data.comment_count), data.comments)
    };
    Ok(SongCommentPage {
        source: LxSourcePlatform::Mg,
        comments: comments.into_iter().map(map_comment).collect(),
        total,
        page,
        limit,
        max_page: (total / limit.max(1)).max(1) + u64::from(total % limit.max(1) != 0),
    })
}

pub async fn comments(
    song_id: &str,
    page: u64,
    limit: u64,
    cursor: Option<&str>,
) -> AppResult<SongCommentPage> {
    if page > 1 && cursor.is_none() {
        return Err(AppError::InvalidInput(
            "Migu page > 1 requires the previous comment id".to_owned(),
        ));
    }
    let response = request(build_comments_request(
        song_id,
        page.max(1),
        limit.max(1),
        cursor,
    ))
    .await?;
    let body: CommentResponse = serde_json::from_slice(&response.body)
        .map_err(|error| AppError::Parse(error.to_string()))?;
    map_comments(body, page.max(1), limit.max(1), false, false)
}

pub async fn hot_comments(song_id: &str, page: u64, limit: u64) -> AppResult<SongCommentPage> {
    let response = request(build_hot_comments_request(
        song_id,
        page.max(1),
        limit.max(1),
    ))
    .await?;
    let body: CommentResponse = serde_json::from_slice(&response.body)
        .map_err(|error| AppError::Parse(error.to_string()))?;
    map_comments(body, page.max(1), limit.max(1), true, false)
}

pub async fn reply_comments(
    song_id: &str,
    reply_id: &str,
    page: u64,
    limit: u64,
) -> AppResult<SongCommentPage> {
    let http_request = HttpRequest::get(format!(
        "https://app.c.nf.migu.cn/MIGUM3.0/user/comment/stack/{reply_id}/v1.0"
    ))
    .query("pageSize", limit.max(1).to_string())
    .query("queryType", "2")
    .query("resourceId", song_id)
    .query("resourceType", "2")
    .query(
        "start",
        limit
            .max(1)
            .saturating_mul(page.saturating_sub(1))
            .to_string(),
    )
    .header("user-agent", COMMENT_USER_AGENT);
    let response = request(http_request).await?;
    let body: CommentResponse = serde_json::from_slice(&response.body)
        .map_err(|error| AppError::Parse(error.to_string()))?;
    map_comments(body, page.max(1), limit.max(1), false, true)
}

/// Build Migu's playlist-search request.  Search, details and comments expose
/// their wire builders so Desktop and WASM callers can share exactly the same
/// query/signature contract and fixture tests.
pub fn build_playlist_search_request(
    query: &str,
    page: u64,
    limit: u64,
    timestamp: &str,
) -> HttpRequest {
    let (device_id, sign) = create_signature(timestamp, query);
    HttpRequest::get(PLAYLIST_SEARCH_URL)
        .query("isCorrect", "1")
        .query("isCopyright", "1")
        .query(
            "searchSwitch",
            r#"{"song":0,"album":0,"singer":0,"tagSong":0,"mvSong":0,"bestShow":0,"songlist":1,"lyricSong":0}"#,
        )
        .query("pageSize", limit.max(1).to_string())
        .query("text", query)
        .query("pageNo", page.max(1).to_string())
        .query("sort", "0")
        .query("sid", "USS")
        .header("uiVersion", "A_music_3.6.1")
        .header("deviceId", device_id)
        .header("timestamp", timestamp)
        .header("sign", sign)
        .header("channel", CHANNEL)
        .header("user-agent", USER_AGENT)
}

pub fn parse_playlist_search_fixture(
    body: &serde_json::Value,
    page: u64,
    limit: u64,
) -> AppResult<MiguPlaylistSearchResult> {
    let result = body
        .get("songListResultData")
        .or_else(|| body.get("playlistResultData"))
        .ok_or_else(|| AppError::Parse("Migu playlist response has no result data".to_owned()))?;
    let total = value_u64(result.get("totalCount").unwrap_or(&serde_json::Value::Null));
    let list = result
        .get("result")
        .or_else(|| result.get("playlist"))
        .and_then(serde_json::Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let id = value_string(item, &["id", "playlistId", "contentId"]);
                    let name = value_string(item, &["name", "title", "txt"]);
                    if id.is_empty() || name.is_empty() {
                        return None;
                    }
                    Some(PlaylistSummary {
                        id,
                        name,
                        creator: optional_string(item, &["author", "userName", "ownerName"]),
                        cover: optional_string(item, &["img", "imageUrl", "musicListPicUrl"]),
                        track_count: item
                            .get("total")
                            .or_else(|| item.get("musicNum"))
                            .or_else(|| item.get("songnum"))
                            .map(value_u64_value),
                        play_count: item
                            .get("play_count")
                            .or_else(|| item.get("playCount"))
                            .map(value_u64_value),
                        platform: crate::model::song::Platform::Migu,
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    Ok(MiguPlaylistSearchResult {
        playlists: list,
        total,
        page: page.max(1),
        limit: limit.max(1),
    })
}

pub async fn search_playlists(
    query: &str,
    page: u64,
    limit: u64,
) -> AppResult<MiguPlaylistSearchResult> {
    if query.trim().is_empty() {
        return Err(AppError::InvalidInput(
            "Migu playlist search keyword cannot be empty".to_owned(),
        ));
    }
    let timestamp = chrono::Utc::now().timestamp_millis().to_string();
    let response = request(build_playlist_search_request(
        query, page, limit, &timestamp,
    ))
    .await?;
    let body: serde_json::Value = serde_json::from_slice(&response.body)
        .map_err(|error| AppError::Parse(error.to_string()))?;
    parse_playlist_search_fixture(&body, page, limit)
}

/// Migu's playlist detail endpoint returns page-number pagination.  The mapper
/// tolerates both the current `data.songList` shape and the legacy flat list so
/// an empty/partial response remains an explicit parse error rather than a
/// fabricated successful page.
pub fn build_playlist_detail_request(id: &str, page: u64, limit: u64) -> AppResult<HttpRequest> {
    if id.trim().is_empty() {
        return Err(AppError::InvalidInput(
            "Migu playlist ID cannot be empty".to_owned(),
        ));
    }
    Ok(HttpRequest::get(PLAYLIST_DETAIL_URL)
        .query("pageNo", page.max(1).to_string())
        .query("pageSize", limit.max(1).to_string())
        .query("playlistId", id))
}

pub fn parse_playlist_detail_fixture(
    body: &serde_json::Value,
    id: &str,
    page: u64,
    limit: u64,
) -> AppResult<PaginatedSongsResult> {
    let data = body.get("data").unwrap_or(body);
    let raw = data
        .get("songList")
        .or_else(|| data.get("list"))
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| AppError::Parse("Migu playlist response has no song list".to_owned()))?;
    let songs = raw
        .iter()
        .filter_map(parse_catalog_song)
        .collect::<Vec<_>>();
    let total = data
        .get("totalCount")
        .or_else(|| data.get("total"))
        .map(value_u64_value)
        .unwrap_or(songs.len() as u64);
    let actual_limit = data
        .get("pageSize")
        .map(value_u64_value)
        .filter(|value| *value > 0)
        .unwrap_or(limit.max(1));
    Ok(PaginatedSongsResult {
        songs,
        total,
        page: page.max(1),
        limit: actual_limit,
        has_more: page.max(1).saturating_mul(actual_limit) < total,
        info: Some(PlaylistDetail {
            id: id.to_owned(),
            name: value_string(data, &["title", "name"]),
            description: optional_string(data, &["summary", "description"]).unwrap_or_default(),
            cover: optional_string(data, &["img", "imageUrl"]).unwrap_or_default(),
            author: optional_string(data, &["ownerName", "author"]).unwrap_or_default(),
            play_count: data
                .get("playCount")
                .or_else(|| data.get("playNum"))
                .map(value_u64_value),
            songs: Vec::new(),
            platform: crate::model::song::Platform::Migu,
        }),
    })
}

pub async fn playlist_detail(id: &str, page: u64, limit: u64) -> AppResult<PaginatedSongsResult> {
    let response = request(build_playlist_detail_request(id, page, limit)?).await?;
    let body: serde_json::Value = serde_json::from_slice(&response.body)
        .map_err(|error| AppError::Parse(error.to_string()))?;
    parse_playlist_detail_fixture(&body, id, page, limit)
}

/// The public Migu rank catalogue is intentionally static, matching the old
/// vendor provider's deterministic board list.  Individual board requests are
/// still fetched from the official endpoint below.
pub fn toplists() -> Vec<Toplist> {
    [
        ("15127315", "推荐榜"),
        ("23604040", "新歌榜"),
        ("23604032", "原创榜"),
    ]
    .into_iter()
    .map(|(id, name)| Toplist {
        id: id.to_owned(),
        name: name.to_owned(),
        description: None,
        cover: None,
        update_time: None,
        platform: crate::model::song::Platform::Migu,
    })
    .collect()
}

pub fn build_toplist_request(id: &str) -> AppResult<HttpRequest> {
    if id.trim().is_empty() {
        return Err(AppError::InvalidInput(
            "Migu toplist ID cannot be empty".to_owned(),
        ));
    }
    Ok(HttpRequest::get(TOPLIST_URL)
        .query("columnId", id)
        .query("needAll", "0"))
}

pub fn parse_toplist_fixture(
    body: &serde_json::Value,
    id: &str,
    page: u64,
    limit: u64,
) -> AppResult<MiguToplistResult> {
    let contents = body
        .pointer("/columnInfo/contents")
        .or_else(|| body.pointer("/data/columnInfo/contents"))
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| AppError::Parse("Migu toplist response has no contents".to_owned()))?;
    let songs = contents
        .iter()
        .filter_map(|item| item.get("objectInfo").and_then(parse_catalog_song))
        .collect::<Vec<_>>();
    Ok(MiguToplistResult {
        toplist: Toplist {
            id: id.to_owned(),
            name: value_string(body, &["columnTitle", "title", "name"]),
            description: None,
            cover: None,
            update_time: None,
            platform: crate::model::song::Platform::Migu,
        },
        total: songs.len() as u64,
        songs,
        page: page.max(1),
        limit: limit.max(1),
    })
}

pub async fn toplist(id: &str, page: u64, limit: u64) -> AppResult<MiguToplistResult> {
    let response = request(build_toplist_request(id)?).await?;
    let body: serde_json::Value = serde_json::from_slice(&response.body)
        .map_err(|error| AppError::Parse(error.to_string()))?;
    parse_toplist_fixture(&body, id, page, limit)
}

pub fn build_recommend_playlist_request(page: u64, tag: Option<&str>) -> HttpRequest {
    let mut request = HttpRequest::get(if tag.is_some() {
        "https://app.c.nf.migu.cn/pc/v1.0/template/musiclistplaza-listbytag/release"
    } else {
        "https://app.c.nf.migu.cn/pc/bmw/page-data/playlist-square-recommend/v1.0"
    })
    .query("pageNumber", page.max(1).to_string())
    .query("pageNo", page.max(1).to_string())
    .query("templateVersion", "2");
    if let Some(tag) = tag {
        request = request.query("tagId", tag);
    }
    request
}

pub fn parse_recommend_playlist_fixture(
    body: &serde_json::Value,
    page: u64,
    limit: u64,
) -> RecommendPlaylistPage {
    let mut playlists = Vec::new();
    collect_recommend_playlists(body, &mut playlists);
    let limit = limit.max(1);
    RecommendPlaylistPage {
        total: body
            .get("total")
            .or_else(|| body.pointer("/data/total"))
            .map(value_u64_value)
            .unwrap_or(playlists.len() as u64),
        page: page.max(1),
        limit,
        has_more: playlists.len() as u64 >= limit,
        playlists,
    }
}

fn collect_recommend_playlists(value: &serde_json::Value, output: &mut Vec<RecommendPlaylist>) {
    if let Some(items) = value.as_array() {
        for item in items {
            collect_recommend_playlists(item, output);
        }
        return;
    }
    if let Some(object) = value.as_object() {
        let id = value_string(value, &["id", "playlistId", "resId"]);
        let name = value_string(value, &["name", "title", "txt"]);
        if !id.is_empty() && !name.is_empty() {
            output.push(RecommendPlaylist {
                id,
                name,
                cover: optional_string(value, &["img", "imageUrl", "musicListPicUrl"])
                    .unwrap_or_default(),
                play_count: object
                    .get("playCount")
                    .or_else(|| object.get("playNum"))
                    .map(value_u64_value),
                description: optional_string(value, &["desc", "summary", "description"]),
                platform: crate::model::song::Platform::Migu,
            });
        }
        for child in object.values() {
            collect_recommend_playlists(child, output);
        }
    }
}

pub async fn recommend_playlists(
    page: u64,
    limit: u64,
    tag: Option<&str>,
) -> AppResult<RecommendPlaylistPage> {
    let response = request(build_recommend_playlist_request(page, tag)).await?;
    let body: serde_json::Value = serde_json::from_slice(&response.body)
        .map_err(|error| AppError::Parse(error.to_string()))?;
    Ok(parse_recommend_playlist_fixture(&body, page, limit))
}

pub fn build_album_detail_request(id: &str, page: u64) -> AppResult<HttpRequest> {
    if id.trim().is_empty() {
        return Err(AppError::InvalidInput(
            "Migu album ID cannot be empty".to_owned(),
        ));
    }
    Ok(HttpRequest::get(ALBUM_SONG_URL)
        .query("albumId", id)
        .query("pageNo", page.max(1).to_string()))
}

pub fn parse_album_detail_fixture(body: &serde_json::Value, id: &str) -> AppResult<AlbumDetail> {
    let songs = body
        .get("songList")
        .or_else(|| body.pointer("/data/songList"))
        .and_then(serde_json::Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(parse_catalog_song)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let info = body
        .get("album")
        .or_else(|| body.get("data"))
        .unwrap_or(body);
    Ok(AlbumDetail {
        id: id.to_owned(),
        name: value_string(info, &["title", "name", "albumName"]),
        artist: value_string(info, &["singer", "artist", "singerName"]),
        artist_id: optional_string(info, &["singerId", "artistId"]),
        cover: optional_string(info, &["image", "img", "albumPic"]),
        release_date: optional_string(info, &["publishDate", "releaseDate"]),
        description: optional_string(info, &["summary", "description", "desc"]),
        songs,
        platform: crate::model::song::Platform::Migu,
    })
}

pub async fn album_detail(id: &str, page: u64) -> AppResult<Option<AlbumDetail>> {
    let response = request(build_album_detail_request(id, page)?).await?;
    let body: serde_json::Value = serde_json::from_slice(&response.body)
        .map_err(|error| AppError::Parse(error.to_string()))?;
    Ok(Some(parse_album_detail_fixture(&body, id)?))
}

pub fn build_url_request(song_id: &str, _quality: &str) -> AppResult<HttpRequest> {
    build_details_request(song_id)
}

/// Official Migu metadata may include a direct URL in some deployments.  The
/// parser returns `None` when the endpoint only exposes quality metadata so the
/// caller can continue to the configured LX source instead of fabricating a URL.
pub fn parse_url_fixture(body: &serde_json::Value) -> Option<String> {
    find_string_field(body, &["url", "playUrl", "toneUrl", "resourceUrl"])
}

fn parse_catalog_song(item: &serde_json::Value) -> Option<Song> {
    let id = value_string(item, &["songId", "id", "copyrightId"]);
    if id.is_empty() {
        return None;
    }
    let artist = optional_string(item, &["singer", "artist", "singerName"])
        .or_else(|| {
            item.get("singerList")
                .and_then(serde_json::Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| item.get("name").and_then(serde_json::Value::as_str))
                        .collect::<Vec<_>>()
                        .join("、")
                })
        })
        .unwrap_or_default();
    let album = value_string(item, &["album", "albumName"]);
    let cover = optional_string(item, &["img", "img3", "image", "imageUrl", "albumPic"]);
    let duration = item
        .get("duration")
        .or_else(|| item.get("length"))
        .map(value_f64_value)
        .unwrap_or(0.0);
    Some(Song {
        id: id.clone(),
        name: value_string(item, &["name", "songName", "title"]),
        artist,
        artists: None,
        album: album.clone(),
        album_id: optional_string(item, &["albumId"]),
        duration,
        cover: cover.clone(),
        url: parse_url_fixture(item),
        lrc: None,
        platform: SongPlatform::Migu,
        quality: None,
        lx: Some(LxSongMeta {
            source: LxSourcePlatform::Mg,
            songmid: Some(id),
            song_id: None,
            album_id: None,
            album_mid: None,
            str_media_mid: None,
            hash: None,
            copyright_id: optional_string(item, &["copyrightId"]),
            lrc_url: optional_string(item, &["lrcUrl"]),
            mrc_url: optional_string(item, &["mrcUrl", "mrcurl"]),
            trc_url: optional_string(item, &["trcUrl"]),
            interval: None,
            album_name: Some(album),
            img: cover,
            types: None,
            quality_details: None,
        }),
        local_path: None,
        local_folder: None,
        local_file_size: None,
        local_modified_at: None,
        local_track_no: None,
        local_disc_no: None,
        replay_gain: None,
    })
}

fn value_string(value: &serde_json::Value, keys: &[&str]) -> String {
    find_string_field(value, keys).unwrap_or_default()
}

fn optional_string(value: &serde_json::Value, keys: &[&str]) -> Option<String> {
    find_string_field(value, keys).filter(|value| !value.trim().is_empty())
}

fn find_string_field(value: &serde_json::Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| {
        value.get(*key).and_then(|value| {
            value
                .as_str()
                .map(str::to_owned)
                .or_else(|| value.as_i64().map(|number| number.to_string()))
                .or_else(|| value.as_u64().map(|number| number.to_string()))
        })
    })
}

fn value_u64_value(value: &serde_json::Value) -> u64 {
    value
        .as_u64()
        .or_else(|| value.as_i64().and_then(|number| u64::try_from(number).ok()))
        .or_else(|| value.as_str().and_then(|value| value.parse().ok()))
        .unwrap_or(0)
}

fn value_f64_value(value: &serde_json::Value) -> f64 {
    value
        .as_f64()
        .or_else(|| value.as_str().and_then(|value| value.parse().ok()))
        .unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migu_signature_matches_vendor_algorithm() {
        let (device, sign) = create_signature("1700000000000", "hello");
        assert_eq!(device, DEVICE_ID);
        assert_eq!(sign, "0004d001c8e323f5f4321aad38bfad30");
    }

    #[test]
    fn search_request_has_signed_headers_and_pagination() {
        let request = build_search_request("hello world", 2, 20, "1700000000000");
        assert_eq!(
            request.query.iter().find(|(k, _)| k == "pageNo").unwrap().1,
            "2"
        );
        assert!(
            request
                .headers
                .iter()
                .any(|(k, v)| k == "sign" && !v.is_empty())
        );
        assert!(
            request
                .query
                .iter()
                .any(|(k, v)| k == "searchSwitch" && v.contains("song"))
        );
    }

    #[test]
    fn maps_nested_search_fixture() {
        let body: SearchResponse = serde_json::from_str(r#"{"code":"000000","songResultData":{"totalCount":"1","resultList":[[{"songId":"m1","copyrightId":"c1","name":"Song","album":"Album","singerList":[{"name":"A"}],"duration":123,"img3":"/cover.jpg"}]]}}"#).unwrap();
        let item = body
            .result
            .unwrap()
            .groups
            .into_iter()
            .flatten()
            .next()
            .unwrap();
        let song = map_search_song(item);
        assert_eq!(song.id, "m1");
        assert_eq!(song.artist, "A");
        assert_eq!(
            song.cover.as_deref(),
            Some("http://d.musicapp.migu.cn/cover.jpg")
        );
    }

    #[test]
    fn maps_comments_fixture_and_rejects_missing_cursor() {
        let body: CommentResponse = serde_json::from_str(r#"{"code":"000000","data":{"commentNums":"21","comments":[{"commentId":"c","commentInfo":"ok","commentTime":"2024-01-01T00:00:00Z","replyTotalCount":2,"user":{"userId":"u","nickName":"N"},"opNumItem":{"thumbNum":4}}]}}"#).unwrap();
        let page = map_comments(body, 1, 20, false, false).unwrap();
        assert_eq!(page.total, 21);
        assert_eq!(page.comments[0].liked_count, Some(4));
        let request = build_comments_request("song", 2, 20, Some("cursor"));
        assert!(
            request
                .query
                .iter()
                .any(|(key, value)| key == "commentId" && value == "cursor")
        );
    }

    #[test]
    fn playlist_search_fixture_maps_summary_and_pagination() {
        let body = serde_json::json!({
            "songListResultData": {
                "totalCount": "12",
                "result": [{"id": "p1", "name": "List", "img": "cover", "songnum": 3}]
            }
        });
        let result = parse_playlist_search_fixture(&body, 2, 10).unwrap();
        assert_eq!(result.total, 12);
        assert_eq!(result.page, 2);
        assert_eq!(result.playlists[0].id, "p1");
        assert_eq!(result.playlists[0].track_count, Some(3));
    }

    #[test]
    fn playlist_detail_and_album_fixture_keep_explicit_empty_lists() {
        let body = serde_json::json!({
            "data": {"songList": [{"songId": "s1", "songName": "Song", "singer": "A", "duration": 180}]}
        });
        let page = parse_playlist_detail_fixture(&body, "p1", 1, 50).unwrap();
        assert_eq!(page.songs[0].id, "s1");
        assert_eq!(page.info.unwrap().id, "p1");
        let album = parse_album_detail_fixture(&serde_json::json!({"songList": []}), "a1").unwrap();
        assert_eq!(album.id, "a1");
        assert!(album.songs.is_empty());
    }

    #[test]
    fn toplist_and_url_builders_validate_ids() {
        assert!(build_toplist_request("").is_err());
        assert!(build_album_detail_request("", 1).is_err());
        assert!(build_url_request("", "320k").is_err());
        let request = build_toplist_request("23604040").unwrap();
        assert!(
            request
                .query
                .iter()
                .any(|(key, value)| key == "columnId" && value == "23604040")
        );
    }
}
