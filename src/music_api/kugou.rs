//! KuGou's song comments API.
//!
//! The old renderer talks to the `m.comment.service.kugou.com` endpoint.  The
//! endpoint is intentionally kept here (rather than in a UI caller) so that
//! request signing and response normalisation are shared by desktop and web
//! callers.

use chrono::{DateTime, Utc};
use md5::{Digest, Md5};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::{AppError, AppResult};
use crate::model::catalog::{
    Album, AlbumDetail, PaginatedSongsResult, PlaylistDetail, PlaylistSortOption, PlaylistSummary,
    PlaylistTagGroup, PlaylistTagInfo, PlaylistTagItem, RecommendPlaylist, RecommendPlaylistPage,
    Toplist,
};
use crate::model::lyrics_comments::{SongComment, SongCommentPage, SongCommentUser};
use crate::model::song::{
    Artist, AudioQuality, LxQualityDetails, LxSongMeta, LxSongQualityMeta, LxSourcePlatform, Song,
    SongPlatform,
};
use crate::music_api::http::{HttpMethod, HttpRequest, request, request_json};

const COMMENTS_URL: &str = "http://m.comment.service.kugou.com/r/v1/rank";
const SIGN_KEY: &str = "OIlwieks28dk2k092lksi2UIkp";
const USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/107.0.0.0 Safari/537.36 Edg/107.0.1418.24";

// These are the public endpoints used by the legacy `kg` provider.  Keeping
// them as constants makes request construction deterministic and keeps the
// browser/native transport boundary in `music_api::http`.
pub const SEARCH_URL: &str = "https://songsearch.kugou.com/song_search_v2";
pub const URL_URL: &str = "https://www.kugou.com/yy/index.php?r=play/getdata";
pub const SONG_DETAILS_URL: &str = "http://gateway.kugou.com/v3/album_audio/audio";
pub const PLAYLIST_LIST_URL: &str = "http://www2.kugou.kugou.com/yueku/v9/special/getSpecial";
pub const PLAYLIST_SEARCH_URL: &str = "http://msearchretry.kugou.com/api/v3/search/special";
pub const PLAYLIST_DETAIL_URL: &str = "http://www2.kugou.kugou.com/yueku/v9/special/single";
pub const PLAYLIST_RECOMMEND_URL: &str =
    "http://everydayrec.service.kugou.com/guess_special_recommend";
pub const TOPLISTS_URL: &str = "http://mobilecdnbj.kugou.com/api/v5/rank/list";
pub const TOPLIST_SONGS_URL: &str = "http://mobilecdnbj.kugou.com/api/v3/rank/song";
pub const ALBUM_SEARCH_URL: &str = "http://mobilecdnbj.kugou.com/api/v3/search/album";
pub const ALBUM_SONGS_URL: &str = "http://mobiles.kugou.com/api/v3/album/song";
pub const ALBUM_INFO_URL: &str = "http://kmrserviceretry.kugou.com/container/v1/album";
pub const SINGER_SEARCH_URL: &str = "http://mobilecdnbj.kugou.com/api/v3/search/singer";
pub const SINGER_INFO_URL: &str = "http://mobilecdnbj.kugou.com/api/v3/singer/info";
pub const SINGER_SONGS_URL: &str = "http://mobilecdnbj.kugou.com/api/v3/singer/song";
const WEB_SIGN_KEY: &str = "NVPh5oo715z5DIWAeQlhMDsWXXQV4hwt";
const DETAILS_KEY: &str = "OIlwieks28dk2k092lksi2UIkp";
const DETAILS_FIELDS: &str =
    "album_info,author_name,audio_info,ori_audio_name,base,songname,classification";
const ALBUM_INFO_FIELDS: &str = "language,grade_count,intro,mix_intro,heat,category,sizable_cover,cover,album_name,type,quality,publish_company,grade,special_tag,author_name,publish_date,language_id,album_id,exclusive,is_publish,trans_param,authors,album_tag";

/// Parameters used by KuGou's comment endpoint. `hash` is the 32-character
/// audio hash returned by the song API, not the display song id.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KugouCommentRequest {
    pub hash: String,
    pub page: u64,
    pub limit: u64,
    pub hot: bool,
    pub client_time: u128,
}

impl KugouCommentRequest {
    pub fn new(hash: impl Into<String>, page: u64, limit: u64, hot: bool) -> AppResult<Self> {
        let hash = hash.into();
        if hash.is_empty() {
            return Err(AppError::InvalidInput(
                "KuGou comment hash is required".to_owned(),
            ));
        }
        if page == 0 || limit == 0 {
            return Err(AppError::InvalidInput(
                "KuGou comment page and limit must be positive".to_owned(),
            ));
        }
        Ok(Self::with_hash(hash, page, limit, hot))
    }

    fn with_hash(hash: String, page: u64, limit: u64, hot: bool) -> Self {
        Self {
            hash,
            page,
            limit,
            hot,
            client_time: now_millis(),
        }
    }
}

fn now_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_millis())
}

fn md5_hex(value: &str) -> String {
    format!("{:x}", Md5::digest(value.as_bytes()))
}

fn signed_query(request: &KugouCommentRequest) -> String {
    let values = [
        ("dfid", "0".to_owned()),
        ("mid", "16249512204336365674023395779019".to_owned()),
        ("clienttime", request.client_time.to_string()),
        ("uuid", "0".to_owned()),
        ("extdata", request.hash.clone()),
        ("appid", "1005".to_owned()),
        ("code", "fc4be23b4e972707f36b8a828a93ba8a".to_owned()),
        ("schash", request.hash.clone()),
        ("clientver", "11409".to_owned()),
        ("p", request.page.to_string()),
        ("clienttoken", String::new()),
        ("pagesize", request.limit.to_string()),
        ("ver", "10".to_owned()),
        ("kugouid", "0".to_owned()),
    ];
    let mut sign_parts = values
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>();
    sign_parts.sort();
    let signature = md5_hex(&format!("{SIGN_KEY}{}{SIGN_KEY}", sign_parts.join("")));
    let query = values
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join("&");
    format!("{query}&signature={signature}")
}

/// Build a deterministic request.  Tests and callers needing reproducible
/// signatures can provide an explicit millisecond timestamp.
pub fn build_comment_request_at(
    hash: &str,
    page: u64,
    limit: u64,
    hot: bool,
    client_time: u128,
) -> AppResult<HttpRequest> {
    let mut request = KugouCommentRequest::new(hash, page, limit, hot)?;
    request.client_time = client_time;
    let rank = if hot { "topliked" } else { "newest" };
    Ok(
        HttpRequest::get(format!("{COMMENTS_URL}/{rank}?{}", signed_query(&request)))
            .header("user-agent", USER_AGENT),
    )
}

pub fn build_comment_request(
    hash: &str,
    page: u64,
    limit: u64,
    hot: bool,
) -> AppResult<HttpRequest> {
    build_comment_request_at(hash, page, limit, hot, now_millis())
}

#[derive(Debug, Deserialize)]
struct CommentResponse {
    #[serde(default)]
    err_code: i64,
    #[serde(default)]
    count: u64,
    #[serde(default)]
    list: Vec<RawComment>,
}

#[derive(Debug, Deserialize)]
struct RawImage {
    #[serde(default)]
    url: String,
}

#[derive(Debug, Deserialize)]
struct RawMention {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
}

#[derive(Debug, Default, Deserialize)]
struct RawLike {
    #[serde(default)]
    likenum: u64,
}

#[derive(Debug, Deserialize)]
struct RawComment {
    #[serde(default)]
    id: serde_json::Value,
    #[serde(default)]
    content: String,
    #[serde(default)]
    pcontent: Option<String>,
    #[serde(default)]
    puser: Option<String>,
    #[serde(default)]
    puser_id: Option<serde_json::Value>,
    #[serde(default)]
    atlist: Option<Vec<RawMention>>,
    #[serde(default)]
    images: Option<Vec<RawImage>>,
    #[serde(default)]
    location: Option<String>,
    #[serde(default)]
    addtime: Option<f64>,
    #[serde(default)]
    user_name: Option<String>,
    #[serde(default)]
    user_pic: Option<String>,
    #[serde(default)]
    user_id: Option<serde_json::Value>,
    #[serde(default)]
    like: Option<RawLike>,
    #[serde(default)]
    reply_num: Option<u64>,
}

fn value_string(value: &serde_json::Value) -> String {
    value
        .as_str()
        .map(str::to_owned)
        .or_else(|| value.as_i64().map(|number| number.to_string()))
        .or_else(|| value.as_u64().map(|number| number.to_string()))
        .unwrap_or_default()
}

fn decode_entities(value: &str) -> String {
    value
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
}

fn replace_mentions(mut text: String, mentions: Option<&[RawMention]>) -> String {
    let Some(mentions) = mentions else {
        return decode_entities(&text);
    };
    for mention in mentions {
        text = text.replace(
            &format!("[at={}]", mention.id),
            &format!("@{} ", mention.name),
        );
    }
    decode_entities(&text)
}

fn date_format2(timestamp: Option<f64>) -> Option<String> {
    let millis = timestamp?;
    if !millis.is_finite() || millis <= 0.0 {
        return None;
    }
    let now = now_millis() as f64;
    let seconds = ((now - millis) / 1_000.0).floor() as i64;
    if seconds < 60 {
        return Some(format!("{}秒前", seconds.max(0)));
    }
    if seconds < 3_600 {
        return Some(format!("{}分钟前", seconds / 60));
    }
    if seconds < 86_400 {
        return Some(format!("{}小时前", seconds / 3_600));
    }
    DateTime::<Utc>::from_timestamp_millis(millis as i64)
        .map(|date| date.format("%Y-%m-%d").to_string())
}

fn map_comment(raw: &RawComment) -> SongComment {
    SongComment {
        id: value_string(&raw.id),
        root_id: None,
        text: replace_mentions(raw.content.clone(), raw.atlist.as_deref()),
        time: raw.addtime,
        time_str: date_format2(raw.addtime),
        location: raw.location.clone(),
        images: Some(
            raw.images
                .as_deref()
                .unwrap_or_default()
                .iter()
                .map(|image| image.url.clone())
                .filter(|url| !url.is_empty())
                .collect(),
        ),
        liked_count: raw.like.as_ref().map(|like| like.likenum),
        liked: None,
        reply_num: raw.reply_num,
        user: SongCommentUser {
            id: raw.user_id.as_ref().map(value_string),
            name: raw
                .user_name
                .clone()
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| "匿名用户".to_owned()),
            avatar: raw.user_pic.clone().filter(|avatar| !avatar.is_empty()),
        },
        reply: None,
    }
}

fn map_comments(raw: Vec<RawComment>) -> Vec<SongComment> {
    raw.into_iter()
        .map(|item| {
            let child = map_comment(&item);
            let Some(parent_text) = item.pcontent.filter(|text| !text.is_empty()) else {
                return child;
            };
            SongComment {
                id: value_string(&item.id),
                root_id: None,
                text: decode_entities(&parent_text),
                time: None,
                time_str: None,
                location: None,
                images: None,
                liked_count: None,
                liked: None,
                reply_num: None,
                user: SongCommentUser {
                    id: item.puser_id.as_ref().map(value_string),
                    name: item.puser.unwrap_or_else(|| "匿名用户".to_owned()),
                    avatar: None,
                },
                reply: Some(vec![child]),
            }
        })
        .collect()
}

fn map_page(response: CommentResponse, page: u64, limit: u64) -> AppResult<SongCommentPage> {
    if response.err_code != 0 {
        return Err(AppError::Platform(format!(
            "KuGou comments request failed with code {}",
            response.err_code
        )));
    }
    Ok(SongCommentPage {
        source: LxSourcePlatform::Kg,
        comments: map_comments(response.list),
        total: response.count,
        page,
        limit,
        max_page: response.count.div_ceil(limit).max(1),
    })
}

pub async fn fetch_comments(hash: &str, page: u64, limit: u64) -> AppResult<SongCommentPage> {
    fetch_comments_kind(hash, page, limit, false).await
}

pub async fn fetch_hot_comments(hash: &str, page: u64, limit: u64) -> AppResult<SongCommentPage> {
    fetch_comments_kind(hash, page, limit, true).await
}

async fn fetch_comments_kind(
    hash: &str,
    page: u64,
    limit: u64,
    hot: bool,
) -> AppResult<SongCommentPage> {
    let response: CommentResponse =
        request_json(build_comment_request(hash, page, limit, hot)?).await?;
    map_page(response, page, limit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_signed_newest_and_hot_requests() {
        let newest = build_comment_request_at("ABC", 2, 10, false, 1_700_000_000_000).unwrap();
        assert!(
            newest
                .url
                .starts_with("http://m.comment.service.kugou.com/r/v1/rank/newest?")
        );
        assert!(newest.url.contains("p=2"));
        assert!(newest.url.contains("pagesize=10"));
        assert!(newest.url.contains("extdata=ABC"));
        assert!(newest.url.contains("signature="));
        let hot = build_comment_request_at("ABC", 1, 20, true, 1_700_000_000_000).unwrap();
        assert!(hot.url.contains("/rank/topliked?"));
    }

    #[test]
    fn maps_comment_fixture_and_parent_reply() {
        let body = r#"{
          "err_code": 0, "count": 21,
          "list": [{
            "id": 7, "content": "hello [at=2] &amp;", "atlist": [{"id":"2","name":"A"}],
            "images": [{"url":"https://img"}], "location":"北京", "addtime": 1710000000000,
            "user_name":"u", "user_id": 3, "user_pic":"avatar", "like":{"likenum":4}, "reply_num":2,
            "pcontent":"parent", "puser":"p", "puser_id":9
          }]
        }"#;
        let response: CommentResponse = serde_json::from_str(body).unwrap();
        let page = map_page(response, 2, 20).unwrap();
        assert_eq!(page.source, LxSourcePlatform::Kg);
        assert_eq!(page.total, 21);
        assert_eq!(page.max_page, 2);
        assert_eq!(page.comments[0].text, "parent");
        assert_eq!(
            page.comments[0].reply.as_ref().unwrap()[0].text,
            "hello @A  &"
        );
        assert_eq!(page.comments[0].reply.as_ref().unwrap()[0].user.name, "u");
    }

    #[test]
    fn rejects_invalid_comment_paging() {
        assert!(KugouCommentRequest::new("hash", 0, 20, false).is_err());
        assert!(KugouCommentRequest::new("", 1, 20, false).is_err());
    }
}

// -------------------------------------------------------------------------
// Song URL, catalogue and detail APIs
// -------------------------------------------------------------------------

/// A normalized page of KuGou songs.  The old provider returns the same shape
/// for search, rank, album and playlist song lists, so callers can share
/// pagination and empty-state handling.
#[derive(Clone, Debug, PartialEq)]
pub struct KugouSongPage {
    pub songs: Vec<Song>,
    pub total: u64,
    pub page: u64,
    pub limit: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KugouSongDetails {
    pub songs: Vec<Song>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KugouSingerPage {
    pub artists: Vec<Artist>,
    pub total: u64,
    pub page: u64,
    pub limit: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KugouSingerDetail {
    pub artist: Artist,
    pub songs: KugouSongPage,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KugouAlbumPage {
    pub albums: Vec<Album>,
    pub total: u64,
    pub page: u64,
    pub limit: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KugouPlaylistPage {
    pub playlists: Vec<RecommendPlaylist>,
    pub total: u64,
    pub page: u64,
    pub limit: u64,
    pub has_more: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KugouPlaylistSummaryPage {
    pub playlists: Vec<PlaylistSummary>,
    pub total: u64,
    pub page: u64,
    pub limit: u64,
}

fn required_id(value: &str, label: &str) -> AppResult<String> {
    let value = value.trim();
    if value.is_empty() {
        return Err(AppError::InvalidInput(format!("KuGou {label} is required")));
    }
    Ok(value.to_owned())
}

fn valid_page(page: u64, limit: u64) -> AppResult<(u64, u64)> {
    if page == 0 || limit == 0 {
        return Err(AppError::InvalidInput(
            "KuGou page and limit must be positive".to_owned(),
        ));
    }
    Ok((page, limit))
}

fn value_text(value: &Value) -> String {
    value
        .as_str()
        .map(str::to_owned)
        .or_else(|| value.as_i64().map(|number| number.to_string()))
        .or_else(|| value.as_u64().map(|number| number.to_string()))
        .unwrap_or_default()
}

fn value_u64_any(value: &Value) -> u64 {
    value
        .as_u64()
        .or_else(|| value.as_i64().and_then(|number| u64::try_from(number).ok()))
        .or_else(|| {
            value
                .as_f64()
                .filter(|number| *number >= 0.0)
                .map(|number| number as u64)
        })
        .or_else(|| value.as_str().and_then(|text| text.trim().parse().ok()))
        .unwrap_or(0)
}

fn decode_name(value: &str) -> String {
    value
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
}

fn normalize_cover(value: &str, size: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    let value = value.replace("{size}", size);
    if value.starts_with("//") {
        return Some(format!("https:{value}"));
    }
    Some(value)
}

fn duration_seconds(value: &Value) -> f64 {
    let value = value_text(value);
    if value.is_empty() {
        return 0.0;
    }
    if value.contains(':') {
        return value.split(':').fold(0.0, |total, part| {
            total * 60.0 + part.parse::<f64>().unwrap_or(0.0)
        });
    }
    let value = value.parse::<f64>().unwrap_or(0.0);
    // KuGou search/rank responses use seconds; the gateway/album APIs use ms.
    if value > 1_000.0 {
        value / 1_000.0
    } else {
        value
    }
}

fn size_text(value: &Value) -> Option<String> {
    let number = value_u64_any(value);
    if number == 0 {
        return None;
    }
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut amount = number as f64;
    let mut unit = 0;
    while amount >= 1024.0 && unit < units.len() - 1 {
        amount /= 1024.0;
        unit += 1;
    }
    Some(if unit == 0 {
        format!("{}{}", number, units[unit])
    } else {
        format!("{amount:.1}{}", units[unit])
    })
}

fn first_value<'a>(value: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().find_map(|key| value.get(*key))
}

fn map_quality_details(
    song_info: &Value,
) -> (Vec<LxSongQualityMeta>, BTreeMap<String, LxQualityDetails>) {
    let entries = [
        (
            &["filesize", "FileSize"] as &[&str],
            AudioQuality::K128,
            &["hash", "FileHash"] as &[&str],
        ),
        (
            &["filesize_320", "HQFileSize"] as &[&str],
            AudioQuality::K320,
            &["hash_320", "HQFileHash"] as &[&str],
        ),
        (
            &["filesize_flac", "SQFileSize"] as &[&str],
            AudioQuality::Flac,
            &["hash_flac", "SQFileHash"] as &[&str],
        ),
        (
            &["filesize_high", "ResFileSize"] as &[&str],
            AudioQuality::Flac24Bit,
            &["hash_high", "ResFileHash"] as &[&str],
        ),
    ];
    let mut types = Vec::new();
    let mut details = BTreeMap::new();
    for (size_key, quality, hash_key) in entries {
        let size = first_value(song_info, size_key).filter(|value| value_u64_any(value) > 0);
        let hash = first_value(song_info, hash_key)
            .map(value_text)
            .filter(|hash| !hash.is_empty());
        let Some(meta) = (size.is_some() || hash.is_some()).then(|| LxSongQualityMeta {
            quality: quality.clone(),
            size: size.and_then(size_text),
            hash,
        }) else {
            continue;
        };
        let key = serde_json::to_string(&quality)
            .unwrap_or_default()
            .trim_matches('"')
            .to_owned();
        details.insert(
            key,
            LxQualityDetails {
                size: meta.size.clone(),
                hash: meta.hash.clone(),
            },
        );
        types.push(meta);
    }
    (types, details)
}

fn map_song_object(item: &Value, fallback_hash: &str) -> Option<Song> {
    let audio = item.get("audio_info").unwrap_or(item);
    let album_info = item.get("album_info").unwrap_or(&Value::Null);
    let hash = first_value(audio, &["hash", "FileHash"])
        .map(value_text)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| fallback_hash.to_owned());
    let id = audio
        .get("audio_id")
        .map(value_text)
        .filter(|value| !value.is_empty())
        .or_else(|| {
            first_value(item, &["audio_id", "Audioid", "ID"])
                .map(value_text)
                .filter(|value| !value.is_empty())
        })
        .unwrap_or_else(|| hash.clone());
    if hash.is_empty() && id.is_empty() {
        return None;
    }
    let artist = item
        .get("author_name")
        .or_else(|| item.get("singername"))
        .or_else(|| item.get("singer"))
        .map(value_text)
        .or_else(|| {
            item.get("Singers").and_then(|singers| {
                singers.as_array().map(|singers| {
                    singers
                        .iter()
                        .filter_map(|singer| singer.get("name").map(value_text))
                        .filter(|name| !name.is_empty())
                        .collect::<Vec<_>>()
                        .join("、")
                })
            })
        })
        .unwrap_or_default();
    let name = item
        .get("songname")
        .or_else(|| item.get("song_name"))
        .or_else(|| item.get("name"))
        .or_else(|| item.get("SongName"))
        .map(value_text)
        .unwrap_or_default();
    let album = album_info
        .get("album_name")
        .or_else(|| item.get("album_name"))
        .or_else(|| item.get("albumname"))
        .or_else(|| item.get("album"))
        .or_else(|| item.get("AlbumName"))
        .map(value_text)
        .unwrap_or_default();
    let album_id = album_info
        .get("album_id")
        .or_else(|| item.get("album_id"))
        .or_else(|| item.get("albumid"))
        .or_else(|| item.get("AlbumID"))
        .map(value_text)
        .filter(|value| !value.is_empty());
    let cover = album_info
        .get("sizable_cover")
        .or_else(|| album_info.get("cover"))
        .or_else(|| item.get("imgurl"))
        .map(value_text)
        .and_then(|value| normalize_cover(&value, "400"));
    let (types, details) = map_quality_details(audio);
    let interval = audio
        .get("timelength")
        .or_else(|| item.get("duration"))
        .or_else(|| item.get("Duration"))
        .map(value_text);
    let duration = interval
        .as_deref()
        .map(|value| duration_seconds(&Value::String(value.to_owned())))
        .unwrap_or(0.0);
    Some(Song {
        id: id.clone(),
        name: decode_name(&name),
        artist: decode_name(&artist),
        artists: None,
        album: decode_name(&album),
        album_id: album_id.clone(),
        duration,
        cover: cover.clone(),
        url: None,
        lrc: None,
        platform: SongPlatform::Kugou,
        quality: None,
        lx: Some(LxSongMeta {
            source: LxSourcePlatform::Kg,
            songmid: Some(id),
            song_id: audio.get("audio_id").map(value_text),
            album_id,
            album_mid: None,
            str_media_mid: None,
            hash: (!hash.is_empty()).then_some(hash),
            copyright_id: None,
            lrc_url: None,
            mrc_url: None,
            trc_url: None,
            interval,
            album_name: (!album.is_empty()).then_some(decode_name(&album)),
            img: cover,
            types: (!types.is_empty()).then_some(types),
            quality_details: (!details.is_empty()).then_some(details),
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

fn extract_items(value: &Value) -> Vec<Value> {
    if let Some(array) = value.as_array() {
        return array
            .iter()
            .flat_map(|item| {
                if item.is_array() {
                    extract_items(item)
                } else {
                    vec![item.clone()]
                }
            })
            .collect();
    }
    for key in ["data", "info", "list", "lists", "result"] {
        if let Some(value) = value.get(key) {
            let items = extract_items(value);
            if !items.is_empty() {
                return items;
            }
        }
    }
    Vec::new()
}

fn json_body(body: &[u8], endpoint: &str) -> AppResult<Value> {
    serde_json::from_slice(body)
        .map_err(|error| AppError::Parse(format!("Invalid KuGou {endpoint} response: {error}")))
}

fn response_code(body: &Value) -> Option<i64> {
    ["errcode", "err_code", "error_code", "code"]
        .iter()
        .find_map(|key| body.get(*key).map(value_u64_any).map(|value| value as i64))
}

fn ensure_success(body: &Value, endpoint: &str) -> AppResult<()> {
    if let Some(code) = response_code(body)
        && code != 0
        && code != 200
        && code != 20000
    {
        return Err(AppError::Platform(format!(
            "KuGou {endpoint} request failed with code {code}"
        )));
    }
    if body
        .get("status")
        .is_some_and(|status| value_u64_any(status) == 0)
        && body.get("data").is_some()
    {
        return Err(AppError::Platform(format!(
            "KuGou {endpoint} request returned an unsuccessful status"
        )));
    }
    Ok(())
}

fn web_signature(params: &[(String, String)], body: &str) -> String {
    let mut values = params
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>();
    values.sort();
    md5_hex(&format!(
        "{WEB_SIGN_KEY}{}{body}{WEB_SIGN_KEY}",
        values.join("")
    ))
}

/// Build KuGou's public play URL request.  The quality is selected by the hash
/// supplied by the caller (the hash for each quality is returned in `Song.lx`);
/// it is retained as a query field for compatibility with old callers.
pub fn build_url_request(hash: &str, quality: Option<&str>) -> AppResult<HttpRequest> {
    let hash = required_id(hash, "song hash")?;
    if let Some(quality) = quality
        && !matches!(quality, "128k" | "320k" | "flac" | "flac24bit" | "ape")
    {
        return Err(AppError::InvalidInput(format!(
            "KuGou quality {quality} is not supported"
        )));
    }
    let mut request = HttpRequest::get(URL_URL)
        .query("hash", &hash)
        .query("mid", "0")
        .header("user-agent", USER_AGENT)
        .header("referer", "https://www.kugou.com/");
    if let Some(quality) = quality {
        request = request.query("quality", quality);
    }
    Ok(request)
}

pub fn parse_url_response(body: &[u8]) -> AppResult<Option<String>> {
    let body = json_body(body, "URL")?;
    ensure_success(&body, "URL")?;
    let data = body.get("data").unwrap_or(&body);
    let url = data
        .get("play_url")
        .or_else(|| data.get("url"))
        .or_else(|| data.get("playUrl"))
        .map(value_text)
        .filter(|value| !value.is_empty());
    Ok(url)
}

pub async fn fetch_url(hash: &str, quality: Option<&str>) -> AppResult<Option<String>> {
    let response = request(build_url_request(hash, quality)?).await?;
    parse_url_response(&response.body)
}

/// Alias used by playback callers that still use the LX naming.
pub async fn get_music_url(hash: &str, quality: Option<&str>) -> AppResult<Option<String>> {
    fetch_url(hash, quality).await
}

fn details_body(hashes: &[String], client_time: u64) -> Value {
    json!({
        "area_code": "1",
        "show_privilege": 1,
        "show_album_info": "1",
        "is_publish": "",
        "appid": 1005,
        "clientver": 11451,
        "mid": "1",
        "dfid": "-",
        "clienttime": client_time,
        "key": DETAILS_KEY,
        "fields": DETAILS_FIELDS,
        "data": hashes.iter().map(|hash| json!({"hash": hash})).collect::<Vec<_>>(),
    })
}

pub fn build_song_details_request_at(
    hashes: &[String],
    client_time: u64,
) -> AppResult<HttpRequest> {
    if hashes.is_empty() || hashes.iter().any(|hash| hash.trim().is_empty()) {
        return Err(AppError::InvalidInput(
            "KuGou song details require at least one hash".to_owned(),
        ));
    }
    if hashes.len() > 100 {
        return Err(AppError::InvalidInput(
            "KuGou song details accept at most 100 hashes".to_owned(),
        ));
    }
    HttpRequest::new(HttpMethod::Post, SONG_DETAILS_URL)
        .header("kg-thash", "13a3164")
        .header("kg-rc", "1")
        .header("kg-fake", "0")
        .header("kg-rf", "00869891")
        .header(
            "user-agent",
            "Android712-AndroidPhone-11451-376-0-FeeCacheUpdate-wifi",
        )
        .header("x-router", "kmr.service.kugou.com")
        .body_json(&details_body(hashes, client_time))
}

pub fn build_song_details_request(hashes: &[String]) -> AppResult<HttpRequest> {
    let client_time = now_millis().min(u64::MAX as u128) as u64;
    build_song_details_request_at(hashes, client_time)
}

/// Singular convenience builder matching the other platform modules.
pub fn build_details_request(hash: &str) -> AppResult<HttpRequest> {
    build_song_details_request(&[required_id(hash, "song hash")?])
}

pub fn parse_song_details_response(body: &[u8]) -> AppResult<Vec<Song>> {
    let body = json_body(body, "song details")?;
    ensure_success(&body, "song details")?;
    let items = extract_items(&body);
    Ok(items
        .iter()
        .filter_map(|item| map_song_object(item, ""))
        .collect())
}

pub fn build_legacy_url_request(hash: &str, duration_ms: u64) -> AppResult<HttpRequest> {
    let hash = required_id(hash, "song hash")?;
    Ok(HttpRequest::get("http://trackercdn.kugou.com/i/v2/")
        .query("cmd", "23")
        .query("pid", "6")
        .query("hash", &hash)
        .query("key", md5_hex(&format!("{}{}6kgcloud", hash, duration_ms)))
        .query("behavior", "play")
        .query("module", "collection")
        .query("appid", "1005")
        .query("version", "9108")
        .query("vip", "1"))
}

pub async fn fetch_song_details(hashes: &[String]) -> AppResult<KugouSongDetails> {
    let response = request(build_song_details_request(hashes)?).await?;
    Ok(KugouSongDetails {
        songs: parse_song_details_response(&response.body)?,
    })
}

pub async fn details(hash: &str) -> AppResult<KugouSongDetails> {
    fetch_song_details(&[required_id(hash, "song hash")?]).await
}

fn search_request_params(keyword: &str, page: u64, limit: u64) -> Vec<(String, String)> {
    vec![
        ("keyword".to_owned(), keyword.to_owned()),
        ("page".to_owned(), page.to_string()),
        ("pagesize".to_owned(), limit.to_string()),
        ("userid".to_owned(), "0".to_owned()),
        ("clientver".to_owned(), String::new()),
        ("platform".to_owned(), "WebFilter".to_owned()),
        ("filter".to_owned(), "2".to_owned()),
        ("iscorrection".to_owned(), "1".to_owned()),
        ("privilege_filter".to_owned(), "0".to_owned()),
        ("area_code".to_owned(), "1".to_owned()),
    ]
}

pub fn build_search_request(keyword: &str, page: u64, limit: u64) -> AppResult<HttpRequest> {
    let keyword = required_id(keyword, "search keyword")?;
    let (page, limit) = valid_page(page, limit)?;
    let params = search_request_params(&keyword, page, limit);
    Ok(HttpRequest::get(SEARCH_URL)
        .query("keyword", keyword)
        .query("page", page.to_string())
        .query("pagesize", limit.to_string())
        .query("userid", "0")
        .query("clientver", "")
        .query("platform", "WebFilter")
        .query("filter", "2")
        .query("iscorrection", "1")
        .query("privilege_filter", "0")
        .query("area_code", "1")
        .header("user-agent", USER_AGENT)
        .header("x-kugou-signature", web_signature(&params, "")))
}

pub fn parse_search_response(body: &[u8], page: u64, limit: u64) -> AppResult<KugouSongPage> {
    let body = json_body(body, "song search")?;
    ensure_success(&body, "song search")?;
    let data = body.get("data").unwrap_or(&body);
    let total = data.get("total").map(value_u64_any).unwrap_or(0);
    let items = data.get("lists").map(extract_items).unwrap_or_default();
    let songs = items
        .iter()
        .filter_map(|item| {
            let hash = item.get("FileHash").map(value_text).unwrap_or_default();
            let mut song = map_song_object(item, &hash)?;
            if song.name.is_empty() {
                song.name = decode_name(&item.get("SongName").map(value_text).unwrap_or_default());
            }
            Some(song)
        })
        .collect();
    Ok(KugouSongPage {
        songs,
        total,
        page,
        limit,
    })
}

pub async fn search(keyword: &str, page: u64, limit: u64) -> AppResult<KugouSongPage> {
    let (page, limit) = valid_page(page, limit)?;
    // The lyric provider already owns the signed AndroidFilter search used for
    // fallback lyric lookup.  The public music endpoint is kept here for the
    // catalogue path, where its richer quality fields are needed.
    let response = request(build_search_request(keyword, page, limit)?).await?;
    parse_search_response(&response.body, page, limit)
}

fn playlist_list_url(sort_id: &str, tag_id: &str, page: u64) -> String {
    format!("{PLAYLIST_LIST_URL}?is_ajax=1&cdn=cdn&t={sort_id}&c={tag_id}&p={page}")
}

pub fn build_playlist_list_request(
    sort_id: &str,
    tag_id: &str,
    page: u64,
) -> AppResult<HttpRequest> {
    let sort_id = required_id(sort_id, "playlist sort")?;
    let page = page.max(1);
    Ok(
        HttpRequest::get(playlist_list_url(&sort_id, tag_id, page))
            .header("user-agent", USER_AGENT),
    )
}

pub fn build_playlist_tags_request() -> HttpRequest {
    HttpRequest::get(format!("{PLAYLIST_LIST_URL}?is_smarty=1&")).header("user-agent", USER_AGENT)
}

pub fn build_playlist_info_request(tag_id: &str) -> HttpRequest {
    let url = if tag_id.trim().is_empty() {
        format!("{PLAYLIST_LIST_URL}?is_smarty=1&")
    } else {
        format!("{PLAYLIST_LIST_URL}?is_smarty=1&cdn=cdn&t=5&c={tag_id}")
    };
    HttpRequest::get(url).header("user-agent", USER_AGENT)
}

pub fn build_playlist_detail_request(id: &str) -> AppResult<HttpRequest> {
    let id = required_id(id, "playlist id")?
        .trim_start_matches("id_")
        .trim_start_matches("special/single/")
        .trim_end_matches(".html")
        .to_owned();
    if !id.chars().all(|value| value.is_ascii_digit()) {
        return Err(AppError::InvalidInput(
            "KuGou playlist id must be numeric".to_owned(),
        ));
    }
    Ok(
        HttpRequest::get(format!("{PLAYLIST_DETAIL_URL}/{id}-5-9999.html"))
            .header("user-agent", USER_AGENT),
    )
}

fn play_count(value: &Value) -> Option<u64> {
    if value.is_null() {
        return None;
    }
    let text = value_text(value);
    if text.is_empty() {
        return None;
    }
    let text = text.trim();
    let multiplier = if text.ends_with('亿') {
        100_000_000.0
    } else if text.ends_with('万') {
        10_000.0
    } else {
        1.0
    };
    let number = text.trim_end_matches(['亿', '万']).parse::<f64>().ok()?;
    Some((number * multiplier) as u64)
}

fn map_playlist_item(item: &Value) -> RecommendPlaylist {
    let id = item
        .get("id")
        .or_else(|| item.get("specialid"))
        .or_else(|| item.get("special_id"))
        .map(value_text)
        .unwrap_or_default();
    let cover = item
        .get("img")
        .or_else(|| item.get("imgurl"))
        .map(value_text)
        .and_then(|value| normalize_cover(&value, "240"))
        .unwrap_or_default();
    RecommendPlaylist {
        id: id.trim_start_matches("id_").to_owned(),
        name: decode_name(
            &item
                .get("name")
                .or_else(|| item.get("specialname"))
                .map(value_text)
                .unwrap_or_default(),
        ),
        cover,
        play_count: item
            .get("play_count")
            .or_else(|| item.get("playcount"))
            .or_else(|| item.get("total_play_count"))
            .and_then(play_count),
        description: item
            .get("desc")
            .or_else(|| item.get("intro"))
            .map(value_text)
            .filter(|value| !value.is_empty()),
        platform: crate::model::song::Platform::Kugou,
    }
}

fn map_playlist_summary(item: &Value) -> PlaylistSummary {
    let playlist = map_playlist_item(item);
    PlaylistSummary {
        id: playlist.id,
        name: playlist.name,
        creator: item
            .get("author")
            .or_else(|| item.get("nickname"))
            .map(value_text)
            .filter(|value| !value.is_empty()),
        cover: (!playlist.cover.is_empty()).then_some(playlist.cover),
        track_count: item
            .get("total")
            .or_else(|| item.get("songcount"))
            .map(value_u64_any),
        play_count: playlist.play_count,
        platform: crate::model::song::Platform::Kugou,
    }
}

pub fn parse_playlist_list_response(
    body: &[u8],
    page: u64,
    limit: u64,
) -> AppResult<KugouPlaylistPage> {
    let body = json_body(body, "playlist list")?;
    ensure_success(&body, "playlist list")?;
    let data = body.get("data").unwrap_or(&body);
    let items = data
        .get("special_db")
        .or_else(|| data.get("info"))
        .map(extract_items)
        .unwrap_or_default();
    let total = data
        .get("params")
        .and_then(|params| params.get("total"))
        .map(value_u64_any)
        .or_else(|| data.get("total").map(value_u64_any))
        .unwrap_or(items.len() as u64);
    let playlists = items.iter().map(map_playlist_item).collect::<Vec<_>>();
    Ok(KugouPlaylistPage {
        has_more: page.saturating_mul(limit) < total
            || (total == 0 && playlists.len() as u64 >= limit),
        playlists,
        total,
        page,
        limit,
    })
}

pub fn parse_playlist_tags_response(body: &[u8]) -> AppResult<PlaylistTagInfo> {
    let body = json_body(body, "playlist tags")?;
    ensure_success(&body, "playlist tags")?;
    let data = body.get("data").unwrap_or(&body);
    let hot_tag = data
        .get("hotTag")
        .map(extract_items)
        .unwrap_or_default()
        .iter()
        .map(|item| PlaylistTagItem {
            id: item
                .get("special_id")
                .or_else(|| item.get("id"))
                .map(value_text)
                .unwrap_or_default(),
            name: item
                .get("special_name")
                .or_else(|| item.get("name"))
                .map(value_text)
                .unwrap_or_default(),
            parent_id: None,
            parent_name: None,
            platform: crate::model::song::Platform::Kugou,
        })
        .collect();
    let mut tags = Vec::new();
    if let Some(groups) = data.get("tagids").and_then(Value::as_object) {
        for (name, value) in groups {
            let list = value
                .get("data")
                .map(extract_items)
                .unwrap_or_default()
                .iter()
                .map(|item| PlaylistTagItem {
                    id: item.get("id").map(value_text).unwrap_or_default(),
                    name: item.get("name").map(value_text).unwrap_or_default(),
                    parent_id: item
                        .get("parent_id")
                        .map(value_text)
                        .filter(|value| !value.is_empty()),
                    parent_name: item
                        .get("pname")
                        .or_else(|| item.get("parent_name"))
                        .map(value_text)
                        .filter(|value| !value.is_empty()),
                    platform: crate::model::song::Platform::Kugou,
                })
                .collect();
            tags.push(PlaylistTagGroup {
                name: name.to_owned(),
                list,
            });
        }
    }
    Ok(PlaylistTagInfo {
        hot_tag,
        tags,
        platform: crate::model::song::Platform::Kugou,
    })
}

pub async fn playlist_tags() -> AppResult<PlaylistTagInfo> {
    let response = request(build_playlist_tags_request()).await?;
    parse_playlist_tags_response(&response.body)
}

pub fn playlist_sort_options() -> Vec<PlaylistSortOption> {
    [
        ("5", "推荐"),
        ("6", "最热"),
        ("7", "最新"),
        ("3", "热藏"),
        ("8", "飙升"),
    ]
    .into_iter()
    .map(|(id, name)| PlaylistSortOption {
        id: id.to_owned(),
        name: name.to_owned(),
    })
    .collect()
}

pub async fn recommend_playlists(
    sort_id: &str,
    tag_id: &str,
    page: u64,
    limit: u64,
) -> AppResult<KugouPlaylistPage> {
    let (page, limit) = valid_page(page, limit)?;
    let response = request(build_playlist_list_request(sort_id, tag_id, page)?).await?;
    parse_playlist_list_response(&response.body, page, limit)
}

pub fn build_recommend_playlists_request() -> AppResult<HttpRequest> {
    let body = json!({
        "appid": 1001,
        "clienttime": 1566798337219_u64,
        "clientver": 8275,
        "key": "f1f93580115bb106680d2375f8032d96",
        "mid": "21511157a05844bd085308bc76ef3343",
        "platform": "pc",
        "userid": "262643156",
        "return_min": 6,
        "return_max": 15,
    });
    HttpRequest::new(HttpMethod::Post, PLAYLIST_RECOMMEND_URL)
        .header("user-agent", "KuGou2012-8275-web_browser_event_handler")
        .body_json(&body)
}

pub fn parse_recommend_playlists_response(body: &[u8]) -> AppResult<Vec<RecommendPlaylist>> {
    let body = json_body(body, "recommend playlists")?;
    ensure_success(&body, "recommend playlists")?;
    let data = body.get("data").map(extract_items).unwrap_or_default();
    Ok(data.iter().map(map_playlist_item).collect())
}

pub async fn fetch_recommend_playlists() -> AppResult<Vec<RecommendPlaylist>> {
    let response = request(build_recommend_playlists_request()?).await?;
    parse_recommend_playlists_response(&response.body)
}

pub async fn playlist_list(
    sort_id: &str,
    tag_id: &str,
    page: u64,
    limit: u64,
) -> AppResult<KugouPlaylistPage> {
    recommend_playlists(sort_id, tag_id, page, limit).await
}

pub fn build_playlist_search_request(
    keyword: &str,
    page: u64,
    limit: u64,
) -> AppResult<HttpRequest> {
    let keyword = required_id(keyword, "playlist search keyword")?;
    let (page, limit) = valid_page(page, limit)?;
    Ok(HttpRequest::get(PLAYLIST_SEARCH_URL)
        .query("version", "7910")
        .query("keyword", keyword)
        .query("pagesize", limit.to_string())
        .query("filter", "0")
        .query("page", page.to_string())
        .query("showtype", "10")
        .query("sver", "2")
        .header("user-agent", USER_AGENT))
}

pub fn parse_playlist_search_response(
    body: &[u8],
    page: u64,
    limit: u64,
) -> AppResult<KugouPlaylistPage> {
    let body = json_body(body, "playlist search")?;
    ensure_success(&body, "playlist search")?;
    let data = body.get("data").unwrap_or(&body);
    let items = data.get("info").map(extract_items).unwrap_or_default();
    let playlists = items.iter().map(map_playlist_item).collect::<Vec<_>>();
    let total = data
        .get("total")
        .map(value_u64_any)
        .unwrap_or(playlists.len() as u64);
    Ok(KugouPlaylistPage {
        has_more: page.saturating_mul(limit) < total
            || (total == 0 && playlists.len() as u64 >= limit),
        playlists,
        total,
        page,
        limit,
    })
}

pub async fn search_playlists(
    keyword: &str,
    page: u64,
    limit: u64,
) -> AppResult<KugouPlaylistPage> {
    let (page, limit) = valid_page(page, limit)?;
    let response = request(build_playlist_search_request(keyword, page, limit)?).await?;
    parse_playlist_search_response(&response.body, page, limit)
}

pub fn parse_playlist_summary_search_response(
    body: &[u8],
    page: u64,
    limit: u64,
) -> AppResult<KugouPlaylistSummaryPage> {
    let body = json_body(body, "playlist search")?;
    ensure_success(&body, "playlist search")?;
    let data = body.get("data").unwrap_or(&body);
    let items = data.get("info").map(extract_items).unwrap_or_default();
    let playlists = items.iter().map(map_playlist_summary).collect::<Vec<_>>();
    let total = data
        .get("total")
        .map(value_u64_any)
        .unwrap_or(playlists.len() as u64);
    Ok(KugouPlaylistSummaryPage {
        playlists,
        total,
        page,
        limit,
    })
}

pub async fn search_playlist_summaries(
    keyword: &str,
    page: u64,
    limit: u64,
) -> AppResult<KugouPlaylistSummaryPage> {
    let (page, limit) = valid_page(page, limit)?;
    let response = request(build_playlist_search_request(keyword, page, limit)?).await?;
    parse_playlist_summary_search_response(&response.body, page, limit)
}

fn parse_html_playlist_detail(html: &str, id: &str) -> AppResult<PlaylistDetail> {
    let list_start = html
        .find("global.data = ")
        .ok_or_else(|| AppError::Parse("KuGou playlist detail has no song list".to_owned()))?;
    let list_start = list_start + "global.data = ".len();
    let list_end = html[list_start..]
        .find("];")
        .map(|offset| list_start + offset + 1)
        .ok_or_else(|| AppError::Parse("KuGou playlist detail list is malformed".to_owned()))?;
    let list: Value = serde_json::from_str(&html[list_start..list_end])
        .map_err(|error| AppError::Parse(format!("KuGou playlist song list: {error}")))?;
    let songs = extract_items(&list)
        .iter()
        .filter_map(|item| map_song_object(item, ""))
        .collect::<Vec<_>>();
    let (name, cover) = html
        .find("global = {")
        .and_then(|start| {
            let chunk = &html[start..html[start..].find("};")? + start + 2];
            let name = chunk
                .split("name:")
                .nth(1)
                .and_then(|value| value.split('"').nth(1))
                .unwrap_or_default();
            let cover = chunk
                .split("pic:")
                .nth(1)
                .and_then(|value| value.split('"').nth(1))
                .unwrap_or_default();
            Some((decode_name(name), normalize_cover(cover, "240")))
        })
        .unwrap_or_else(|| ("未知歌单".to_owned(), None));
    let description = html
        .split("pc_specail_text pc_singer_tab_content")
        .nth(1)
        .and_then(|value| value.split("</div>").next())
        .map(|value| {
            value
                .trim_start_matches(|ch: char| ch != '>')
                .trim_start_matches('>')
        })
        .map(decode_name)
        .unwrap_or_default();
    Ok(PlaylistDetail {
        id: id.to_owned(),
        name,
        description,
        cover: cover.unwrap_or_default(),
        author: String::new(),
        play_count: None,
        songs,
        platform: crate::model::song::Platform::Kugou,
    })
}

pub fn parse_playlist_detail_response(body: &[u8], id: &str) -> AppResult<PlaylistDetail> {
    let html = String::from_utf8(body.to_vec())
        .map_err(|error| AppError::Parse(format!("KuGou playlist detail is not UTF-8: {error}")))?;
    parse_html_playlist_detail(&html, id)
}

pub async fn playlist_detail(id: &str, _page: u64) -> AppResult<Option<PlaylistDetail>> {
    let id = required_id(id, "playlist id")?;
    let response = request(build_playlist_detail_request(&id)?).await?;
    parse_playlist_detail_response(&response.body, &id).map(Some)
}

pub fn build_toplists_request() -> HttpRequest {
    HttpRequest::get(TOPLISTS_URL)
        .query("version", "9108")
        .query("plat", "0")
        .query("showtype", "2")
        .query("parentid", "0")
        .query("apiver", "6")
        .query("area_code", "1")
        .query("withsong", "1")
        .header("user-agent", USER_AGENT)
}

pub fn parse_toplists_response(body: &[u8]) -> AppResult<Vec<Toplist>> {
    let body = json_body(body, "toplists")?;
    ensure_success(&body, "toplists")?;
    let list = body
        .get("data")
        .and_then(|data| data.get("info"))
        .map(extract_items)
        .unwrap_or_default();
    Ok(list
        .iter()
        .filter(|item| item.get("isvol").map(value_u64_any).unwrap_or(1) == 1)
        .filter_map(|item| {
            let id = item.get("rankid").map(value_text).unwrap_or_default();
            if id.is_empty() {
                return None;
            }
            Some(Toplist {
                id,
                name: decode_name(&item.get("rankname").map(value_text).unwrap_or_default()),
                description: item
                    .get("intro")
                    .map(value_text)
                    .filter(|value| !value.is_empty()),
                cover: [
                    "img_9",
                    "img_cover",
                    "imgurl",
                    "banner_9",
                    "banner7url",
                    "bannerurl",
                    "base_img",
                ]
                .iter()
                .find_map(|key| {
                    item.get(*key)
                        .map(value_text)
                        .and_then(|value| normalize_cover(&value, "240"))
                }),
                update_time: None,
                platform: crate::model::song::Platform::Kugou,
            })
        })
        .collect())
}

pub async fn toplists() -> AppResult<Vec<Toplist>> {
    let response = request(build_toplists_request()).await?;
    parse_toplists_response(&response.body)
}

pub fn build_toplist_songs_request(id: &str, page: u64, limit: u64) -> AppResult<HttpRequest> {
    let id = required_id(id, "toplist id")?;
    let id = id.trim_start_matches("kg__").to_owned();
    let (page, limit) = valid_page(page, limit)?;
    Ok(HttpRequest::get(TOPLIST_SONGS_URL)
        .query("version", "9108")
        .query("ranktype", "1")
        .query("plat", "0")
        .query("pagesize", limit.to_string())
        .query("area_code", "1")
        .query("page", page.to_string())
        .query("rankid", id)
        .query("with_res_tag", "0")
        .query("show_portrait_mv", "1")
        .header("user-agent", USER_AGENT))
}

pub fn parse_toplist_songs_response(
    body: &[u8],
    page: u64,
    limit: u64,
) -> AppResult<KugouSongPage> {
    let body = json_body(body, "toplist songs")?;
    ensure_success(&body, "toplist songs")?;
    let data = body.get("data").unwrap_or(&body);
    let items = data.get("info").map(extract_items).unwrap_or_default();
    let songs = items
        .iter()
        .filter_map(|item| map_song_object(item, ""))
        .collect::<Vec<_>>();
    Ok(KugouSongPage {
        total: data
            .get("total")
            .map(value_u64_any)
            .unwrap_or(songs.len() as u64),
        songs,
        page,
        limit,
    })
}

pub async fn toplist_songs(id: &str, page: u64, limit: u64) -> AppResult<KugouSongPage> {
    let (page, limit) = valid_page(page, limit)?;
    let response = request(build_toplist_songs_request(id, page, limit)?).await?;
    parse_toplist_songs_response(&response.body, page, limit)
}

pub fn build_album_search_request(keyword: &str, page: u64, limit: u64) -> AppResult<HttpRequest> {
    let keyword = required_id(keyword, "album search keyword")?;
    let (page, limit) = valid_page(page, limit)?;
    Ok(HttpRequest::get(ALBUM_SEARCH_URL)
        .query("keyword", keyword)
        .query("page", page.to_string())
        .query("pagesize", limit.to_string())
        .query("showtype", "10")
        .query("plat", "2")
        .query("version", "7910")
        .query("sver", "5")
        .header("user-agent", USER_AGENT))
}

pub fn parse_album_search_response(
    body: &[u8],
    page: u64,
    limit: u64,
) -> AppResult<KugouAlbumPage> {
    let body = json_body(body, "album search")?;
    ensure_success(&body, "album search")?;
    let data = body.get("data").unwrap_or(&body);
    let items = data.get("info").map(extract_items).unwrap_or_default();
    let albums = items
        .iter()
        .map(|item| Album {
            id: item.get("albumid").map(value_text).unwrap_or_default(),
            name: decode_name(&item.get("albumname").map(value_text).unwrap_or_default()),
            artist: decode_name(&item.get("singername").map(value_text).unwrap_or_default()),
            artist_id: item
                .get("singerid")
                .map(value_text)
                .filter(|value| !value.is_empty()),
            cover: item
                .get("imgurl")
                .map(value_text)
                .and_then(|value| normalize_cover(&value, "400")),
            release_date: item
                .get("publishdate")
                .map(value_text)
                .filter(|value| !value.is_empty()),
            songs: None,
            platform: crate::model::song::Platform::Kugou,
        })
        .collect::<Vec<_>>();
    Ok(KugouAlbumPage {
        total: data
            .get("total")
            .map(value_u64_any)
            .unwrap_or(albums.len() as u64),
        albums,
        page,
        limit,
    })
}

pub async fn search_albums(keyword: &str, page: u64, limit: u64) -> AppResult<KugouAlbumPage> {
    let (page, limit) = valid_page(page, limit)?;
    let response = request(build_album_search_request(keyword, page, limit)?).await?;
    parse_album_search_response(&response.body, page, limit)
}

fn album_info_body(id: &str, client_time: u64) -> Value {
    json!({
        "appid": 1005,
        "clienttime": client_time,
        "clientver": 11589,
        "data": [{"album_id": id}],
        "fields": ALBUM_INFO_FIELDS,
        "isBuy": 0,
        "key": "e6f3306ff7e2afb494e89fbbda0becbf",
        "mid": "22945702112173152889429073101964063697",
        "show_album_tag": 0,
    })
}

pub fn build_album_info_request_at(id: &str, client_time: u64) -> AppResult<HttpRequest> {
    let id = required_id(id, "album id")?;
    HttpRequest::new(HttpMethod::Post, ALBUM_INFO_URL)
        .query("dfid", "1tT5He3kxrNC4D29ad1MMb6F")
        .query("mid", "22945702112173152889429073101964063697")
        .query("userid", "0")
        .query("appid", "1005")
        .query("clientver", "11589")
        .header("user-agent", USER_AGENT)
        .body_json(&album_info_body(&id, client_time))
}

pub fn build_album_info_request(id: &str) -> AppResult<HttpRequest> {
    build_album_info_request_at(id, now_millis().min(u64::MAX as u128) as u64)
}

pub fn build_album_songs_request(id: &str, page: u64, limit: u64) -> AppResult<HttpRequest> {
    let id = required_id(id, "album id")?;
    let (page, limit) = valid_page(page, limit)?;
    Ok(HttpRequest::get(ALBUM_SONGS_URL)
        .query("version", "9108")
        .query("albumid", id)
        .query("plat", "0")
        .query("pagesize", limit.to_string())
        .query("area_code", "0")
        .query("page", page.to_string())
        .query("with_res_tag", "0")
        .header("user-agent", USER_AGENT))
}

pub fn parse_album_info_response(body: &[u8]) -> AppResult<Option<Album>> {
    let body = json_body(body, "album info")?;
    ensure_success(&body, "album info")?;
    let item = extract_items(&body).into_iter().next();
    Ok(item.map(|item| Album {
        id: item.get("album_id").map(value_text).unwrap_or_default(),
        name: decode_name(&item.get("album_name").map(value_text).unwrap_or_default()),
        artist: decode_name(&item.get("author_name").map(value_text).unwrap_or_default()),
        artist_id: None,
        cover: item
            .get("sizable_cover")
            .or_else(|| item.get("cover"))
            .map(value_text)
            .and_then(|value| normalize_cover(&value, "400")),
        release_date: item.get("publish_date").map(value_text),
        songs: None,
        platform: crate::model::song::Platform::Kugou,
    }))
}

pub fn parse_album_songs_response(body: &[u8], page: u64, limit: u64) -> AppResult<KugouSongPage> {
    let body = json_body(body, "album songs")?;
    ensure_success(&body, "album songs")?;
    let data = body.get("data").unwrap_or(&body);
    let items = data.get("info").map(extract_items).unwrap_or_default();
    let songs = items
        .iter()
        .filter_map(|item| map_song_object(item, ""))
        .collect::<Vec<_>>();
    Ok(KugouSongPage {
        total: data
            .get("total")
            .map(value_u64_any)
            .unwrap_or(songs.len() as u64),
        songs,
        page,
        limit,
    })
}

pub async fn album_detail(id: &str, page: u64, limit: u64) -> AppResult<Option<AlbumDetail>> {
    let id = required_id(id, "album id")?;
    let (page, limit) = valid_page(page, limit)?;
    let info_response = request(build_album_info_request(&id)?).await?;
    let album = parse_album_info_response(&info_response.body)?;
    let songs_response = request(build_album_songs_request(&id, page, limit)?).await?;
    let songs = parse_album_songs_response(&songs_response.body, page, limit)?.songs;
    let Some(album) = album else {
        return Ok(None);
    };
    Ok(Some(AlbumDetail {
        id: if album.id.is_empty() { id } else { album.id },
        name: album.name,
        artist: album.artist,
        artist_id: album.artist_id,
        cover: album.cover,
        release_date: album.release_date,
        description: None,
        songs,
        platform: crate::model::song::Platform::Kugou,
    }))
}

pub fn build_singer_search_request(keyword: &str, page: u64, limit: u64) -> AppResult<HttpRequest> {
    let keyword = required_id(keyword, "singer search keyword")?;
    let (page, limit) = valid_page(page, limit)?;
    Ok(HttpRequest::get(SINGER_SEARCH_URL)
        .query("keyword", keyword)
        .query("page", page.to_string())
        .query("pagesize", limit.to_string())
        .query("showtype", "2")
        .query("plat", "0")
        .query("version", "9108")
        .query("sver", "5")
        .header("user-agent", USER_AGENT))
}

pub fn build_singer_info_request(id: &str) -> AppResult<HttpRequest> {
    let id = required_id(id, "singer id")?;
    Ok(HttpRequest::get(SINGER_INFO_URL)
        .query("singerid", id)
        .query("version", "9108")
        .query("plat", "0")
        .header("user-agent", USER_AGENT))
}

pub fn build_singer_songs_request(id: &str, page: u64, limit: u64) -> AppResult<HttpRequest> {
    let id = required_id(id, "singer id")?;
    let (page, limit) = valid_page(page, limit)?;
    Ok(HttpRequest::get(SINGER_SONGS_URL)
        .query("version", "9108")
        .query("plat", "0")
        .query("pagesize", limit.to_string())
        .query("area_code", "1")
        .query("page", page.to_string())
        .query("singerid", id)
        .query("with_res_tag", "0")
        .header("user-agent", USER_AGENT))
}

fn map_artist(item: &Value) -> Artist {
    Artist {
        id: item
            .get("singerid")
            .or_else(|| item.get("singer_id"))
            .or_else(|| item.get("id"))
            .map(value_text)
            .unwrap_or_default(),
        name: decode_name(
            &item
                .get("singername")
                .or_else(|| item.get("singer_name"))
                .or_else(|| item.get("name"))
                .map(value_text)
                .unwrap_or_default(),
        ),
        avatar: item
            .get("imgurl")
            .or_else(|| item.get("img"))
            .or_else(|| item.get("avatar"))
            .map(value_text)
            .and_then(|value| normalize_cover(&value, "240")),
        platform: crate::model::song::Platform::Kugou,
    }
}

pub fn parse_singer_search_response(
    body: &[u8],
    page: u64,
    limit: u64,
) -> AppResult<KugouSingerPage> {
    let body = json_body(body, "singer search")?;
    ensure_success(&body, "singer search")?;
    let data = body.get("data").unwrap_or(&body);
    let items = data.get("info").map(extract_items).unwrap_or_default();
    let artists = items.iter().map(map_artist).collect::<Vec<_>>();
    Ok(KugouSingerPage {
        total: data
            .get("total")
            .map(value_u64_any)
            .unwrap_or(artists.len() as u64),
        artists,
        page,
        limit,
    })
}

pub fn parse_singer_songs_response(body: &[u8], page: u64, limit: u64) -> AppResult<KugouSongPage> {
    let body = json_body(body, "singer songs")?;
    ensure_success(&body, "singer songs")?;
    let data = body.get("data").unwrap_or(&body);
    let items = data.get("info").map(extract_items).unwrap_or_default();
    let songs = items
        .iter()
        .filter_map(|item| map_song_object(item, ""))
        .collect::<Vec<_>>();
    Ok(KugouSongPage {
        total: data
            .get("total")
            .map(value_u64_any)
            .unwrap_or(songs.len() as u64),
        songs,
        page,
        limit,
    })
}

pub async fn search_singers(keyword: &str, page: u64, limit: u64) -> AppResult<KugouSingerPage> {
    let (page, limit) = valid_page(page, limit)?;
    let response = request(build_singer_search_request(keyword, page, limit)?).await?;
    parse_singer_search_response(&response.body, page, limit)
}

pub async fn singer_songs(id: &str, page: u64, limit: u64) -> AppResult<KugouSongPage> {
    let (page, limit) = valid_page(page, limit)?;
    let response = request(build_singer_songs_request(id, page, limit)?).await?;
    parse_singer_songs_response(&response.body, page, limit)
}

pub async fn singer_detail(
    id: &str,
    page: u64,
    limit: u64,
) -> AppResult<Option<KugouSingerDetail>> {
    let id = required_id(id, "singer id")?;
    let info_response = request(build_singer_info_request(&id)?).await?;
    let info_body = json_body(&info_response.body, "singer info")?;
    ensure_success(&info_body, "singer info")?;
    let artist = info_body
        .get("data")
        .map(map_artist)
        .or_else(|| Some(map_artist(&info_body)))
        .filter(|artist| !artist.id.is_empty() || !artist.name.is_empty());
    let Some(artist) = artist else {
        return Ok(None);
    };
    Ok(Some(KugouSingerDetail {
        artist,
        songs: singer_songs(&id, page, limit).await?,
    }))
}

/// KuGou's web API does not expose MV playback through this provider.  Keep
/// this explicit so callers can distinguish an unsupported feature from an
/// empty result or a transport failure.
pub fn fetch_mv(_id: &str) -> AppResult<String> {
    Err(AppError::Platform("KuGou MV is not supported".to_owned()))
}

pub fn toplist_detail_url(id: &str) -> AppResult<String> {
    let id = required_id(id, "toplist id")?;
    let id = id.trim_start_matches("kg__");
    if !id.chars().all(|value| value.is_ascii_digit()) {
        return Err(AppError::InvalidInput(
            "KuGou toplist id must be numeric".to_owned(),
        ));
    }
    Ok(format!("https://www.kugou.com/yy/rank/home/1-{id}.html"))
}

pub fn playlist_detail_url(id: &str) -> AppResult<String> {
    let id = required_id(id, "playlist id")?;
    if id.starts_with("http://") || id.starts_with("https://") {
        return Ok(id);
    }
    let id = id.trim_start_matches("id_");
    if !id.chars().all(|value| value.is_ascii_digit()) {
        return Err(AppError::InvalidInput(
            "KuGou playlist id must be numeric".to_owned(),
        ));
    }
    Ok(format!("https://www.kugou.com/yy/special/single/{id}.html"))
}

pub fn song_detail_url(hash: &str, album_id: Option<&str>) -> AppResult<String> {
    let hash = required_id(hash, "song hash")?;
    let mut url = format!("https://www.kugou.com/song/#hash={hash}");
    if let Some(album_id) = album_id.filter(|value| !value.trim().is_empty()) {
        url.push_str("&album_id=");
        url.push_str(album_id);
    }
    Ok(url)
}

pub async fn album_songs(id: &str, page: u64, limit: u64) -> AppResult<KugouSongPage> {
    let (page, limit) = valid_page(page, limit)?;
    let response = request(build_album_songs_request(id, page, limit)?).await?;
    parse_album_songs_response(&response.body, page, limit)
}

pub fn playlist_page_to_catalog(page: KugouPlaylistPage) -> RecommendPlaylistPage {
    RecommendPlaylistPage {
        playlists: page.playlists,
        total: page.total,
        page: page.page,
        limit: page.limit,
        has_more: page.has_more,
    }
}

pub fn song_page_to_catalog(page: KugouSongPage) -> PaginatedSongsResult {
    PaginatedSongsResult {
        has_more: page.total > 0 && page.page.saturating_mul(page.limit) < page.total,
        songs: page.songs,
        total: page.total,
        page: page.page,
        limit: page.limit,
        info: None,
    }
}

pub fn playlist_summary(item: &Value) -> PlaylistSummary {
    map_playlist_summary(item)
}

pub fn unsupported_playlist_search() -> AppResult<Vec<PlaylistSummary>> {
    Err(AppError::Platform(
        "KuGou playlist search is available through the playlist endpoint, not song search"
            .to_owned(),
    ))
}

#[cfg(test)]
mod catalogue_tests {
    use super::*;

    #[test]
    fn url_request_and_fixture_cover_empty_and_error() {
        let request = build_url_request("ABC", Some("flac")).unwrap();
        assert_eq!(request.url, URL_URL);
        assert!(
            request
                .query
                .iter()
                .any(|(key, value)| key == "hash" && value == "ABC")
        );
        assert!(
            request
                .query
                .iter()
                .any(|(key, value)| key == "quality" && value == "flac")
        );
        assert_eq!(
            parse_url_response(br#"{"status":1,"data":{"play_url":"https://cdn/a.mp3"}}"#).unwrap(),
            Some("https://cdn/a.mp3".to_owned())
        );
        assert_eq!(
            parse_url_response(br#"{"status":1,"data":{"play_url":""}}"#).unwrap(),
            None
        );
        assert!(
            parse_url_response(br#"{"status":1,"data":{}}"#)
                .unwrap()
                .is_none()
        );
        assert!(matches!(
            parse_url_response(br#"{"status":0,"data":{}}"#),
            Err(AppError::Platform(_))
        ));
    }

    #[test]
    fn details_fixture_maps_quality_and_nested_audio() {
        let body = br#"[{"audio_info":{"audio_id":"42","hash":"ABC","timelength":"192000","filesize":"1024","hash_320":"HQ","filesize_320":"2048"},"author_name":"Singer","songname":"Song","album_info":{"album_id":"9","album_name":"Album","sizable_cover":"https://img/{size}.jpg"}}]"#;
        let songs = parse_song_details_response(body).unwrap();
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].duration, 192.0);
        assert_eq!(songs[0].lx.as_ref().unwrap().hash.as_deref(), Some("ABC"));
        assert_eq!(
            songs[0].lx.as_ref().unwrap().types.as_ref().unwrap().len(),
            2
        );
        assert_eq!(songs[0].cover.as_deref(), Some("https://img/400.jpg"));
    }

    #[test]
    fn playlist_toplist_album_and_singer_fixtures_map_pages() {
        let playlist_fixture = r#"{"status":1,"data":{"params":{"total":21},"special_db":[{"specialid":7,"specialname":"Mix","imgurl":"https://img/{size}.jpg","songcount":2,"playcount":"1.2万"}]}}"#;
        let playlists = parse_playlist_list_response(playlist_fixture.as_bytes(), 2, 10).unwrap();
        assert_eq!(playlists.total, 21);
        assert_eq!(playlists.playlists[0].id, "7");
        assert_eq!(playlists.playlists[0].play_count, Some(12_000));
        assert!(playlists.has_more);
        let ranks = parse_toplist_songs_response(br#"{"errcode":0,"data":{"total":1,"info":[{"audio_id":"1","hash":"H","songname":"S","singername":"A","duration":90}]}}"#, 1, 100).unwrap();
        assert_eq!(ranks.songs[0].name, "S");
        let albums = parse_album_search_response(br#"{"errcode":0,"data":{"total":1,"info":[{"albumid":9,"albumname":"A","singername":"S","imgurl":"//img/{size}.jpg"}]}}"#, 1, 20).unwrap();
        assert_eq!(
            albums.albums[0].cover.as_deref(),
            Some("https://img/400.jpg")
        );
        let singers = parse_singer_search_response(br#"{"errcode":0,"data":{"total":1,"info":[{"singerid":3,"singername":"N","imgurl":"https://img/a.jpg"}]}}"#, 1, 20).unwrap();
        assert_eq!(singers.artists[0].id, "3");
    }

    #[test]
    fn unsupported_mv_and_invalid_paging_are_explicit() {
        assert!(matches!(fetch_mv("1"), Err(AppError::Platform(_))));
        assert!(build_toplist_songs_request("", 1, 20).is_err());
        assert!(build_album_search_request("x", 0, 20).is_err());
        assert!(build_url_request("x", Some("hires")).is_err());
    }
}
