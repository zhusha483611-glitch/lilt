//! KuGou lyrics provider.
//!
//! KuGou returns either a base64 encoded plain LRC/KRC body or an encrypted
//! KRC body.  Request signing follows the Android-filter endpoint used by the
//! current renderer implementation; all network calls go through the shared
//! HTTP boundary.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use flate2::read::ZlibDecoder;
use md5::{Digest, Md5};
use serde::Deserialize;
use std::io::Read;

use crate::error::{AppError, AppResult};
use crate::lyrics::parse::{LyricsResult, parse_krc, parse_lrc};
use crate::music_api::http::{HttpRequest, request_json};

const SONG_SEARCH_URL: &str = "http://complexsearch.kugou.com/v2/search/song";
const LYRIC_SEARCH_URL: &str = "https://lyrics.kugou.com/v1/search";
const LYRIC_DOWNLOAD_URL: &str = "http://lyrics.kugou.com/download";
const SIGN_SALT: &str = "LnT6xpN3khm36zse0QzvmgTZ3waWdRSA";
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const KRC_KEY: [u8; 16] = [
    0x40, 0x47, 0x61, 0x77, 0x5e, 0x32, 0x74, 0x47, 0x51, 0x36, 0x31, 0x2d, 0xce, 0xd2, 0x6e, 0x69,
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KugouLyricQuery {
    pub name: String,
    pub artist: String,
    pub hash: String,
    pub audio_id: Option<String>,
    pub duration_ms: u64,
}

impl KugouLyricQuery {
    pub fn new(
        name: impl Into<String>,
        artist: impl Into<String>,
        hash: impl Into<String>,
        audio_id: Option<String>,
        duration_ms: u64,
    ) -> AppResult<Self> {
        Ok(Self {
            name: name.into(),
            artist: artist.into(),
            hash: hash.into(),
            audio_id,
            duration_ms,
        })
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct KugouLyricCandidate {
    #[serde(deserialize_with = "deserialize_string")]
    pub id: String,
    #[serde(alias = "accesskey")]
    pub access_key: String,
    #[serde(default)]
    pub duration: u64,
    #[serde(default)]
    pub krctype: u8,
    #[serde(default)]
    pub contenttype: u8,
}

fn deserialize_string<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    value
        .as_str()
        .map(str::to_owned)
        .or_else(|| value.as_i64().map(|number| number.to_string()))
        .or_else(|| value.as_u64().map(|number| number.to_string()))
        .ok_or_else(|| serde::de::Error::custom("expected string or integer"))
}

#[derive(Debug, Deserialize)]
struct SearchResponse {
    #[serde(default)]
    status: i64,
    #[serde(default)]
    errcode: i64,
    #[serde(default)]
    error_code: i64,
    #[serde(default)]
    candidates: Vec<KugouLyricCandidate>,
}

#[derive(Debug, Deserialize)]
struct DownloadResponse {
    #[serde(default)]
    content: String,
    #[serde(default)]
    fmt: String,
    #[serde(default)]
    contenttype: u8,
}

#[derive(Debug, Deserialize)]
struct SongSearchResponse {
    #[serde(default)]
    error_code: i64,
    #[serde(default)]
    data: SongSearchData,
}

#[derive(Debug, Default, Deserialize)]
struct SongSearchData {
    #[serde(default)]
    total: serde_json::Value,
    #[serde(default)]
    lists: Vec<SongSearchItem>,
}

#[derive(Debug, Deserialize)]
struct SongSearchItem {
    #[serde(
        default,
        rename = "ID",
        deserialize_with = "deserialize_optional_string"
    )]
    id: Option<String>,
    #[serde(default, rename = "FileHash")]
    hash: String,
    #[serde(default, rename = "SongName")]
    name: String,
    #[serde(default, rename = "Duration")]
    duration: u64,
    #[serde(default, rename = "Singers")]
    singers: Vec<SongSearchSinger>,
}

#[derive(Debug, Deserialize)]
struct SongSearchSinger {
    #[serde(default)]
    name: String,
}

fn md5_hex(value: &str) -> String {
    format!("{:x}", Md5::digest(value.as_bytes()))
}

fn deserialize_optional_string<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    value
        .as_str()
        .map(str::to_owned)
        .or_else(|| value.as_i64().map(|number| number.to_string()))
        .or_else(|| value.as_u64().map(|number| number.to_string()))
        .map(Some)
        .ok_or_else(|| serde::de::Error::custom("expected string or integer"))
}

pub fn signature_params(params: &[(String, String)], body: &str) -> String {
    let mut parts = params
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>();
    parts.sort();
    md5_hex(&format!("{SIGN_SALT}{}{body}{SIGN_SALT}", parts.join("")))
}

fn query_string(params: &[(String, String)]) -> String {
    params
        .iter()
        .map(|(key, value)| {
            format!(
                "{}={}",
                percent_encoding::utf8_percent_encode(key, percent_encoding::NON_ALPHANUMERIC),
                percent_encoding::utf8_percent_encode(value, percent_encoding::NON_ALPHANUMERIC)
            )
        })
        .collect::<Vec<_>>()
        .join("&")
}

fn search_params(query: &KugouLyricQuery) -> Vec<(String, String)> {
    vec![
        (
            "album_audio_id".to_owned(),
            query.audio_id.clone().unwrap_or_default(),
        ),
        ("appid".to_owned(), "3116".to_owned()),
        ("clientver".to_owned(), "11070".to_owned()),
        ("duration".to_owned(), query.duration_ms.to_string()),
        ("hash".to_owned(), query.hash.clone()),
        (
            "keyword".to_owned(),
            format!("{} - {}", query.artist, query.name)
                .trim()
                .to_owned(),
        ),
        ("lrctxt".to_owned(), "1".to_owned()),
        ("man".to_owned(), "no".to_owned()),
    ]
}

fn song_search_params(
    keyword: &str,
    page_size: u64,
    client_time: u64,
    mid: &str,
) -> Vec<(String, String)> {
    vec![
        ("appid".to_owned(), "3116".to_owned()),
        ("clienttime".to_owned(), client_time.to_string()),
        ("clientver".to_owned(), "11070".to_owned()),
        ("dfid".to_owned(), "-".to_owned()),
        ("iscorrection".to_owned(), "1".to_owned()),
        ("keyword".to_owned(), keyword.to_owned()),
        ("mid".to_owned(), mid.to_owned()),
        ("page".to_owned(), "1".to_owned()),
        ("pagesize".to_owned(), page_size.to_string()),
        ("platform".to_owned(), "AndroidFilter".to_owned()),
        ("token".to_owned(), String::new()),
        ("userid".to_owned(), "0".to_owned()),
        ("uuid".to_owned(), "-".to_owned()),
    ]
}

pub fn build_song_search_request_at(
    keyword: &str,
    page_size: u64,
    client_time: u64,
    mid: &str,
) -> HttpRequest {
    let params = song_search_params(keyword, page_size, client_time, mid);
    let signature = signature_params(&params, "");
    let mut url = format!("{SONG_SEARCH_URL}?{}", query_string(&params));
    url.push_str("&signature=");
    url.push_str(&signature);
    HttpRequest::get(url).header("x-router", "complexsearch.kugou.com")
}

pub fn build_lyric_search_request(query: &KugouLyricQuery) -> HttpRequest {
    let params = search_params(query);
    let signature = signature_params(&params, "");
    let mut url = format!("{LYRIC_SEARCH_URL}?{}", query_string(&params));
    url.push_str("&signature=");
    url.push_str(&signature);
    HttpRequest::get(url)
        .header("user-agent", USER_AGENT)
        .header("kg-rc", "1")
        .header("kg-thash", "expand_search_manager.cpp:852736169:451")
}

fn download_params(candidate: &KugouLyricCandidate) -> Vec<(String, String)> {
    vec![
        ("accesskey".to_owned(), candidate.access_key.clone()),
        ("appid".to_owned(), "3116".to_owned()),
        ("charset".to_owned(), "utf8".to_owned()),
        ("client".to_owned(), "mobi".to_owned()),
        ("clientver".to_owned(), "11070".to_owned()),
        (
            "fmt".to_owned(),
            if candidate.krctype == 1 && candidate.contenttype != 1 {
                "krc"
            } else {
                "lrc"
            }
            .to_owned(),
        ),
        ("id".to_owned(), candidate.id.clone()),
        ("ver".to_owned(), "1".to_owned()),
    ]
}

pub fn build_lyric_download_request(candidate: &KugouLyricCandidate) -> HttpRequest {
    let params = download_params(candidate);
    let signature = signature_params(&params, "");
    let mut url = format!("{LYRIC_DOWNLOAD_URL}?{}", query_string(&params));
    url.push_str("&signature=");
    url.push_str(&signature);
    HttpRequest::get(url)
        .header("user-agent", USER_AGENT)
        .header("kg-rc", "1")
        .header("kg-thash", "expand_search_manager.cpp:852736169:451")
}

fn response_is_error(response: &SearchResponse) -> bool {
    // KuGou uses both `status` and `error_code` depending on endpoint version;
    // zero is success and an omitted field is also treated as success.
    response.status >= 400 || response.errcode != 0 || response.error_code != 0
}

pub fn parse_search_response(body: &[u8]) -> AppResult<Vec<KugouLyricCandidate>> {
    let response: SearchResponse = serde_json::from_slice(body).map_err(|error| {
        AppError::Parse(format!("Invalid KuGou lyric search response: {error}"))
    })?;
    if response_is_error(&response) {
        return Ok(Vec::new());
    }
    Ok(response.candidates)
}

pub fn decode_krc_content(base64_content: &str, content_type: u8) -> AppResult<String> {
    if base64_content.is_empty() {
        return Ok(String::new());
    }
    let bytes = STANDARD
        .decode(base64_content)
        .map_err(|error| AppError::Parse(format!("Invalid KuGou lyric base64: {error}")))?;
    if content_type == 2 {
        return String::from_utf8(bytes).map_err(|error| AppError::Parse(error.to_string()));
    }
    if bytes.len() < 4 {
        return String::from_utf8(bytes).map_err(|error| AppError::Parse(error.to_string()));
    }
    let encrypted = bytes[4..]
        .iter()
        .enumerate()
        .map(|(index, byte)| byte ^ KRC_KEY[index % KRC_KEY.len()])
        .collect::<Vec<_>>();
    let mut plain = Vec::new();
    ZlibDecoder::new(encrypted.as_slice())
        .read_to_end(&mut plain)
        .map_err(|error| AppError::Parse(format!("Invalid KuGou KRC deflate payload: {error}")))?;
    String::from_utf8(plain).map_err(|error| AppError::Parse(error.to_string()))
}

fn decode_download_content(encoded: &str, format: &str, content_type: u8) -> AppResult<String> {
    if format.eq_ignore_ascii_case("krc") {
        return decode_krc_content(encoded, content_type);
    }
    let bytes = STANDARD
        .decode(encoded)
        .map_err(|error| AppError::Parse(format!("Invalid KuGou lyric base64: {error}")))?;
    String::from_utf8(bytes).map_err(|error| AppError::Parse(error.to_string()))
}

pub fn parse_download_response(body: &[u8]) -> AppResult<Option<LyricsResult>> {
    let response: DownloadResponse = serde_json::from_slice(body).map_err(|error| {
        AppError::Parse(format!("Invalid KuGou lyric download response: {error}"))
    })?;
    if response.content.is_empty() {
        return Ok(None);
    }
    let text = decode_download_content(&response.content, &response.fmt, response.contenttype)?;
    if text.trim().is_empty() {
        return Ok(None);
    }
    if response.fmt.eq_ignore_ascii_case("krc") {
        return Ok(Some(parse_krc(&text)));
    }
    Ok(parse_lrc(Some(&text), None, None, &[]))
}

/// Candidate returned by the KuGou song search endpoint.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KugouSongMatch {
    pub name: String,
    pub artist: String,
    pub hash: String,
    pub audio_id: Option<String>,
    pub duration_ms: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KugouSongSearchResult {
    pub songs: Vec<crate::model::song::Song>,
    pub total: u64,
}

/// Search songs through `complexsearch.kugou.com/v2/search/song`.
pub async fn search_songs(
    keyword: &str,
    page: u64,
    limit: u64,
) -> AppResult<KugouSongSearchResult> {
    let page = page.max(1);
    let limit = limit.max(1);
    let client_time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs());
    let mid = md5_hex(&format!("{}{}", client_time, keyword));
    // `build_song_search_request_at` uses page 1 on the wire; the legacy
    // client also only requests the first page through this endpoint.
    let request = build_kugou_song_search_request(keyword, page, limit, client_time, &mid);
    let response: SongSearchResponse = request_json(request).await?;
    if response.error_code != 0 {
        return Err(AppError::Platform(format!(
            "KuGou search failed with error_code {}",
            response.error_code
        )));
    }
    let total_value = &response.data.total;
    let total = total_value
        .as_u64()
        .or_else(|| total_value.as_str().and_then(|value| value.parse().ok()))
        .unwrap_or(response.data.lists.len() as u64);
    let songs = response
        .data
        .lists
        .into_iter()
        .filter(|item| !item.hash.is_empty())
        .map(kugou_item_to_song)
        .collect();
    Ok(KugouSongSearchResult { songs, total })
}

fn build_kugou_song_search_request(
    keyword: &str,
    page: u64,
    page_size: u64,
    client_time: u64,
    mid: &str,
) -> HttpRequest {
    let mut params = song_search_params(keyword, page_size, client_time, mid);
    for (name, value) in &mut params {
        if name == "page" {
            *value = page.to_string();
        }
    }
    let signature = signature_params(&params, "");
    let mut url = format!("{SONG_SEARCH_URL}?{}", query_string(&params));
    url.push_str("&signature=");
    url.push_str(&signature);
    HttpRequest::get(url).header("x-router", "complexsearch.kugou.com")
}

fn kugou_item_to_song(item: SongSearchItem) -> crate::model::song::Song {
    let artist = item
        .singers
        .iter()
        .map(|singer| singer.name.as_str())
        .filter(|name| !name.is_empty())
        .collect::<Vec<_>>()
        .join("、");
    crate::model::song::Song {
        id: item.hash.clone(),
        name: item.name,
        artist,
        artists: None,
        album: String::new(),
        album_id: None,
        duration: (item.duration as f64),
        cover: None,
        url: None,
        lrc: None,
        platform: crate::model::song::SongPlatform::Kugou,
        quality: None,
        lx: Some(crate::model::song::LxSongMeta {
            source: crate::model::song::LxSourcePlatform::Kg,
            songmid: None,
            song_id: item.id,
            album_id: None,
            album_mid: None,
            str_media_mid: None,
            hash: Some(item.hash),
            copyright_id: None,
            lrc_url: None,
            mrc_url: None,
            trc_url: None,
            interval: None,
            album_name: None,
            img: None,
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

pub async fn fetch_lyrics(query: &KugouLyricQuery) -> AppResult<Option<LyricsResult>> {
    let mut candidate = None;
    if !query.hash.is_empty() {
        let search: SearchResponse = request_json(build_lyric_search_request(query)).await?;
        if !response_is_error(&search) {
            candidate = search.candidates.into_iter().next();
        }
    }
    if candidate.is_none() {
        let keyword = format!("{} {}", query.name, query.artist).trim().to_owned();
        if keyword.is_empty() {
            return Ok(None);
        }
        let client_time = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |duration| duration.as_secs());
        let mid = md5_hex(&format!("{}{}", client_time, query.name));
        let response: SongSearchResponse = request_json(build_song_search_request_at(
            &keyword,
            10,
            client_time,
            &mid,
        ))
        .await?;
        if response.error_code != 0 {
            return Ok(None);
        }
        let Some(song) = response
            .data
            .lists
            .into_iter()
            .find(|song| !song.hash.is_empty())
        else {
            return Ok(None);
        };
        let fallback_query = KugouLyricQuery {
            name: song.name,
            artist: song
                .singers
                .iter()
                .map(|singer| singer.name.as_str())
                .filter(|name| !name.is_empty())
                .collect::<Vec<_>>()
                .join("/"),
            hash: song.hash,
            audio_id: song.id,
            duration_ms: song.duration.saturating_mul(1_000),
        };
        let fallback_search: SearchResponse =
            request_json(build_lyric_search_request(&fallback_query)).await?;
        if !response_is_error(&fallback_search) {
            candidate = fallback_search.candidates.into_iter().next();
        }
    }
    let Some(candidate) = candidate else {
        return Ok(None);
    };
    let download: DownloadResponse = request_json(build_lyric_download_request(&candidate)).await?;
    if download.content.is_empty() {
        return Ok(None);
    }
    let text = decode_download_content(&download.content, &download.fmt, download.contenttype)?;
    if text.trim().is_empty() {
        return Ok(None);
    }
    if download.fmt.eq_ignore_ascii_case("krc") {
        return Ok(Some(parse_krc(&text)));
    }
    Ok(parse_lrc(Some(&text), None, None, &[]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn query() -> KugouLyricQuery {
        KugouLyricQuery::new(
            "Song",
            "Artist",
            "abcdef0123456789abcdef0123456789",
            Some("123".to_owned()),
            201_000,
        )
        .unwrap()
    }

    #[test]
    fn signed_search_request_contains_renderer_parameters() {
        let request = build_lyric_search_request(&query());
        assert!(
            request
                .url
                .starts_with("https://lyrics.kugou.com/v1/search?")
        );
        assert!(request.url.contains("appid=3116"));
        assert!(request.url.contains("clientver=11070"));
        assert!(
            request
                .url
                .contains("hash=abcdef0123456789abcdef0123456789")
        );
        assert!(request.url.contains("signature="));
    }

    #[test]
    fn decrypts_krc_fixture_and_parses_words() {
        let plain = b"[ar:Artist]\n[1000,1000]<0,500,0>Hel<500,500,0>lo";
        let mut encoder =
            flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(plain).unwrap();
        let compressed = encoder.finish().unwrap();
        let encrypted = compressed
            .iter()
            .enumerate()
            .map(|(index, byte)| byte ^ KRC_KEY[index % KRC_KEY.len()])
            .collect::<Vec<_>>();
        let mut payload = vec![0, 0, 0, 0];
        payload.extend(encrypted);
        let encoded = STANDARD.encode(payload);
        let result = parse_krc(&decode_krc_content(&encoded, 0).unwrap());
        assert_eq!(result.tags.get("ar"), Some(&"Artist".to_owned()));
        assert_eq!(result.original[0].words.len(), 2);
    }

    #[test]
    fn maps_lrc_download_fixture_and_handles_empty_content() {
        let lrc = STANDARD.encode("[00:01.00]hello");
        let body = serde_json::json!({"fmt":"lrc", "content":lrc, "contenttype":2});
        let result = parse_download_response(body.to_string().as_bytes()).unwrap();
        assert_eq!(result.unwrap().original[0].words[0].text, "hello");
        let empty = br#"{"fmt":"lrc","content":""}"#;
        assert!(parse_download_response(empty).unwrap().is_none());
    }

    #[test]
    fn parses_search_error_as_empty_candidates() {
        let body = br#"{"status":200,"error_code":0,"candidates":[]}"#;
        assert!(parse_search_response(body).unwrap().is_empty());
        let error = br#"{"status":500,"error_code":500}"#;
        assert!(parse_search_response(error).unwrap().is_empty());
    }
}
