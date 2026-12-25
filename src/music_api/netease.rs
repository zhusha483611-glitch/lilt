//! Netease public API: anonymous EAPI session and search.
//!
//! `lyrics::providers::netease` owns lyric fetching; this module exposes the
//! public search/detail surface used by the shared [`SearchProvider`] contract.
//! The anonymous session follows `src/services/lyricSource/netease.ts`:
//! register with the device username, hold the returned cookies, and encrypt
//! every EAPI request with [`crate::netease::crypto::eapi_encrypt`].

use base64::Engine;
use md5::{Digest, Md5};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::{AppError, AppResult};
use crate::model::catalog::PlaylistSummary;
use crate::model::song::{
    LxSongMeta, LxSongQualityMeta, LxSourcePlatform, Platform, Song, SongPlatform,
};
use crate::music_api::http::{HttpMethod, HttpRequest, request};
use crate::music_api::search::{ProviderPage, normalize_page};
use crate::netease::crypto::{eapi_decrypt, eapi_encrypt};

pub use crate::lyrics::providers::netease::fetch_lyrics;

const HOST: &str = "https://interface.music.163.com";
const APP_VER: &str = "3.1.3.203419";
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; WOW64) AppleWebKit/537.36 (KHTML, like Gecko) Safari/537.36 Chrome/91.0.4472.164 NeteaseMusicDesktop/3.1.3.203419";
const DEVICE_ID_XOR_KEY: &str = "3go8&$8*3*3h0k(2)2";
const SESSION_TTL_MS: f64 = 10.0 * 24.0 * 60.0 * 60.0 * 1000.0;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NeteaseAnonSession {
    pub cookie: String,
    pub device_id: String,
    pub client_sign: String,
    pub user_id: u64,
    pub init_at_ms: u64,
}

fn md5_base64(value: &str) -> String {
    base64::engine::general_purpose::STANDARD.encode(Md5::digest(value.as_bytes()))
}

/// Anonymous account username: XOR the device id with the legacy key, md5,
/// base64, then base64 the combined `"<device> <digest>"`.
pub fn build_anonymous_username(device_id: &str) -> String {
    let key = DEVICE_ID_XOR_KEY.as_bytes();
    let xored: Vec<u8> = device_id
        .bytes()
        .enumerate()
        .map(|(index, byte)| byte ^ key[index % key.len()])
        .collect();
    let digest = md5_base64(&String::from_utf8_lossy(&xored));
    base64::engine::general_purpose::STANDARD.encode(format!("{device_id} {digest}"))
}

fn hex_string(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn build_client_sign() -> String {
    let mut random = [0u8; 8];
    fill_random(&mut random);
    let ascii: String = random
        .iter()
        .map(|byte| (b'A' + (byte % 26)) as char)
        .collect();
    let mut hex = [0u8; 32];
    fill_random(&mut hex);
    format!("00:00:00:00:00:00@@@{ascii}@@@@@@{}", hex_string(&hex))
}

pub fn build_device_id() -> String {
    let mut random = [0u8; 16];
    fill_random(&mut random);
    hex_string(&random)
}

#[cfg(not(target_arch = "wasm32"))]
fn fill_random(bytes: &mut [u8]) {
    let _ = getrandom::fill(bytes);
}

#[cfg(target_arch = "wasm32")]
fn fill_random(bytes: &mut [u8]) {
    for byte in bytes.iter_mut() {
        *byte = (js_sys::Math::random() * 256.0) as u8;
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn parse_set_cookies(headers: &[(String, String)], current: &str) -> String {
    let mut cookies: Vec<(String, String)> = current
        .split(';')
        .filter_map(|part| part.trim().split_once('='))
        .map(|(key, value)| (key.trim().to_owned(), value.trim().to_owned()))
        .collect();
    for (name, value) in headers {
        if !name.eq_ignore_ascii_case("set-cookie") {
            continue;
        }
        if let Some((key, value)) = value
            .split(';')
            .next()
            .and_then(|first| first.split_once('='))
        {
            let key = key.trim().to_owned();
            let value = value.trim().to_owned();
            if let Some(existing) = cookies.iter_mut().find(|(current, _)| *current == key) {
                existing.1 = value;
            } else {
                cookies.push((key, value));
            }
        }
    }
    cookies
        .into_iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join("; ")
}

fn eapi_header(session: &NeteaseAnonSession, request_id: String) -> String {
    let header = json!({
        "clientSign": session.client_sign,
        "osver": "Microsoft-Windows-10--build-19045-64bit",
        "deviceId": session.device_id,
        "os": "pc",
        "appver": APP_VER,
        "requestId": request_id,
    });
    header.to_string()
}

/// Build an encrypted EAPI request.  `path` is the `/eapi/...` path; the
/// encryption digest uses the `/api/...` equivalent like the legacy client.
pub fn build_eapi_request(
    path: &str,
    params: Value,
    session: &NeteaseAnonSession,
    request_id: String,
) -> AppResult<HttpRequest> {
    let mut params = params;
    if let Some(object) = params.as_object_mut() {
        object.insert(
            "header".to_owned(),
            Value::String(eapi_header(session, request_id)),
        );
        object.entry("e_r".to_owned()).or_insert(Value::Bool(true));
    }
    let params_text =
        serde_json::to_string(&params).map_err(|error| AppError::Parse(error.to_string()))?;
    let api_path = path.replacen("/eapi/", "/api/", 1);
    let body = format!("params={}", eapi_encrypt(&api_path, &params_text));
    let mut request = HttpRequest::new(HttpMethod::Post, format!("{HOST}{path}"))
        .header("user-agent", USER_AGENT)
        .header("referer", "https://music.163.com/")
        .header("accept", "*/*")
        .header("host", "interface.music.163.com")
        .header("content-type", "application/x-www-form-urlencoded")
        .body(body.into_bytes());
    if !session.cookie.is_empty() {
        request = request.header("cookie", session.cookie.clone());
    }
    Ok(request)
}

/// Register an anonymous Netease session, returning the cookies and identity.
pub async fn register_anonymous_session() -> AppResult<NeteaseAnonSession> {
    let device_id = build_device_id();
    let client_sign = build_client_sign();
    let session = NeteaseAnonSession {
        cookie: format!(
            "os=pc; deviceId={device_id}; osver=Microsoft-Windows-10--build-19045-64bit; clientSign={client_sign}; channel=netease; mode=MS-iCraft B760M WIFI; appver={APP_VER}"
        ),
        device_id,
        client_sign,
        user_id: 0,
        init_at_ms: now_ms(),
    };
    let username = build_anonymous_username(&session.device_id);
    let request = build_eapi_request(
        "/eapi/register/anonimous",
        json!({ "username": username, "e_r": true }),
        &session,
        now_ms().to_string(),
    )?;
    let response = request_json_response(request).await?;
    let cookie = parse_set_cookies(&response.0, &session.cookie);
    Ok(NeteaseAnonSession { cookie, ..session })
}

/// Decrypt an EAPI response body into JSON.
pub async fn send_eapi_request(
    path: &str,
    params: Value,
    session: &mut NeteaseAnonSession,
) -> AppResult<Value> {
    if session.cookie.is_empty()
        || now_ms().saturating_sub(session.init_at_ms) as f64 > SESSION_TTL_MS
    {
        *session = register_anonymous_session().await?;
    }
    let request = build_eapi_request(path, params, session, now_ms().to_string())?;
    let (_headers, body) = request_json_response(request).await?;
    let decoded = eapi_decrypt(&body).map_err(AppError::Parse)?;
    if decoded.contains("\"code\":301") || decoded.contains("\"code\":401") {
        session.cookie.clear();
    }
    serde_json::from_str(&decoded)
        .map_err(|error| AppError::Parse(format!("Invalid Netease eapi response: {error}")))
}

async fn request_json_response(
    http_request: HttpRequest,
) -> AppResult<(Vec<(String, String)>, Vec<u8>)> {
    let response = request(http_request).await?;
    Ok((response.headers, response.body))
}

#[derive(Deserialize)]
struct SearchResponse {
    #[serde(default)]
    code: i64,
    #[serde(default)]
    data: Option<SearchData>,
}

#[derive(Deserialize, Default)]
struct SearchData {
    #[serde(default, rename = "totalCount")]
    total_count: u64,
    #[serde(default)]
    resources: Vec<SearchResource>,
}

#[derive(Deserialize, Default)]
struct SearchResource {
    #[serde(default, rename = "baseInfo")]
    base_info: SearchBaseInfo,
}

#[derive(Deserialize, Default)]
struct SearchBaseInfo {
    #[serde(default, rename = "simpleSongData")]
    simple_song: Option<SimpleSong>,
}

#[derive(Deserialize, Default)]
struct SimpleSong {
    #[serde(default)]
    id: u64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    ar: Vec<SearchArtist>,
    #[serde(default)]
    al: SearchAlbum,
    #[serde(default)]
    dt: u64,
    #[serde(default)]
    privilege: SearchPrivilege,
}

#[derive(Deserialize, Default)]
struct SearchArtist {
    #[serde(default)]
    name: String,
}

#[derive(Deserialize, Default)]
struct SearchAlbum {
    #[serde(default)]
    id: u64,
    #[serde(default)]
    name: String,
    #[serde(default, rename = "picUrl")]
    pic_url: String,
}

#[derive(Deserialize, Default)]
struct SearchPrivilege {
    #[serde(default)]
    maxbr: u64,
    #[serde(default, rename = "maxBrLevel")]
    max_br_level: String,
}

fn map_simple_song(song: SimpleSong) -> Song {
    let artist = song
        .ar
        .iter()
        .map(|artist| artist.name.as_str())
        .filter(|name| !name.is_empty())
        .collect::<Vec<_>>()
        .join("、");
    let mut types = Vec::new();
    let push = |types: &mut Vec<LxSongQualityMeta>, quality| {
        types.push(LxSongQualityMeta {
            quality,
            size: None,
            hash: None,
        });
    };
    if song.privilege.max_br_level == "hires" {
        push(&mut types, crate::model::song::AudioQuality::Flac24Bit);
    }
    // Legacy `switch (maxbr)` intentionally falls through: 999000 also adds
    // 320k and 128k, 320000 also adds 128k.
    match song.privilege.maxbr {
        999_000 => {
            push(&mut types, crate::model::song::AudioQuality::Flac);
            push(&mut types, crate::model::song::AudioQuality::K320);
            push(&mut types, crate::model::song::AudioQuality::K128);
        }
        320_000 => {
            push(&mut types, crate::model::song::AudioQuality::K320);
            push(&mut types, crate::model::song::AudioQuality::K128);
        }
        192_000 | 128_000 => push(&mut types, crate::model::song::AudioQuality::K128),
        _ => {}
    }
    types.reverse();
    // Match the legacy order: [128k, 320k, flac, flac24bit].
    let mut ordered = Vec::new();
    for quality in [
        crate::model::song::AudioQuality::K128,
        crate::model::song::AudioQuality::K320,
        crate::model::song::AudioQuality::Flac,
        crate::model::song::AudioQuality::Flac24Bit,
    ] {
        if let Some(item) = types.iter().find(|item| item.quality == quality) {
            ordered.push(item.clone());
        }
    }
    Song {
        id: song.id.to_string(),
        name: song.name,
        artist,
        artists: None,
        album: song.al.name.clone(),
        album_id: (song.al.id != 0).then(|| song.al.id.to_string()),
        duration: (song.dt as f64) / 1000.0,
        cover: (!song.al.pic_url.is_empty()).then_some(song.al.pic_url.clone()),
        url: None,
        lrc: None,
        platform: SongPlatform::Netease,
        quality: None,
        lx: Some(LxSongMeta {
            source: LxSourcePlatform::Wy,
            songmid: Some(song.id.to_string()),
            song_id: Some(song.id.to_string()),
            album_id: (song.al.id != 0).then(|| song.al.id.to_string()),
            album_mid: None,
            str_media_mid: None,
            hash: None,
            copyright_id: None,
            lrc_url: None,
            mrc_url: None,
            trc_url: None,
            interval: None,
            album_name: Some(song.al.name),
            img: (!song.al.pic_url.is_empty()).then_some(song.al.pic_url),
            types: (!ordered.is_empty()).then_some(ordered),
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

/// Public Netease song search via an anonymous EAPI session.  The session is
/// created lazily per call; callers that already hold one should use
/// [`search_songs_with_session`].
pub async fn search_songs(keyword: &str, page: u64, limit: u64) -> AppResult<ProviderPage<Song>> {
    let mut session = NeteaseAnonSession::default();
    search_songs_with_session(keyword, page, limit, &mut session).await
}

#[derive(Clone, Debug, PartialEq)]
pub struct NeteasePlaylistSearchResult {
    pub playlists: Vec<PlaylistSummary>,
    pub total: u64,
    pub page: u64,
    pub limit: u64,
}

pub async fn search_playlists(
    keyword: &str,
    page: u64,
    limit: u64,
) -> AppResult<NeteasePlaylistSearchResult> {
    let page = page.max(1);
    let limit = limit.max(1);
    let mut session = NeteaseAnonSession::default();
    let body = send_eapi_request(
        "/eapi/cloudsearch/pc",
        json!({
            "s": keyword,
            "type": 1000,
            "limit": limit,
            "offset": limit.saturating_mul(page - 1),
            "total": page == 1,
        }),
        &mut session,
    )
    .await?;
    parse_playlist_search_fixture(&body, page, limit)
}

pub fn parse_playlist_search_fixture(
    body: &Value,
    page: u64,
    limit: u64,
) -> AppResult<NeteasePlaylistSearchResult> {
    let code = body.get("code").and_then(Value::as_i64).unwrap_or_default();
    if code != 200 {
        return Err(AppError::Platform(format!(
            "Netease playlist search failed with code {code}"
        )));
    }
    let result = body.get("result").unwrap_or(&Value::Null);
    let total = result
        .get("playlistCount")
        .or_else(|| result.get("total"))
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let playlists = result
        .get("playlists")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let id = item.get("id").and_then(Value::as_u64)?.to_string();
                    let name = item.get("name").and_then(Value::as_str)?.to_owned();
                    Some(PlaylistSummary {
                        id,
                        name,
                        creator: item
                            .pointer("/creator/nickname")
                            .and_then(Value::as_str)
                            .map(str::to_owned),
                        cover: item
                            .get("coverImgUrl")
                            .and_then(Value::as_str)
                            .map(str::to_owned),
                        track_count: item.get("trackCount").and_then(Value::as_u64),
                        play_count: item.get("playCount").and_then(Value::as_u64),
                        platform: Platform::Netease,
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    Ok(NeteasePlaylistSearchResult {
        playlists,
        total,
        page: page.max(1),
        limit: limit.max(1),
    })
}

pub async fn search_songs_with_session(
    keyword: &str,
    page: u64,
    limit: u64,
    session: &mut NeteaseAnonSession,
) -> AppResult<ProviderPage<Song>> {
    let page = page.max(1);
    let limit = limit.max(1);
    let offset = limit.saturating_mul(page - 1);
    let params = json!({
        "keyword": keyword,
        "needCorrect": "1",
        "channel": "typing",
        "offset": offset,
        "scene": "normal",
        "total": page == 1,
        "limit": limit,
    });
    let body = send_eapi_request("/eapi/search/song/list/page", params, session).await?;
    let response: SearchResponse = serde_json::from_value(body)
        .map_err(|error| AppError::Parse(format!("Invalid Netease search response: {error}")))?;
    if response.code != 200 {
        return Err(AppError::Platform(format!(
            "Netease search failed with code {}",
            response.code
        )));
    }
    let data = response.data.unwrap_or_default();
    let songs: Vec<Song> = data
        .resources
        .into_iter()
        .filter_map(|resource| resource.base_info.simple_song.map(map_simple_song))
        .collect();
    Ok(
        ProviderPage::new(songs, data.total_count, page, limit).with_all_page(
            (data.total_count > 0 && limit > 0).then(|| data.total_count.div_ceil(limit)),
        ),
    )
}

/// Parse a Netease search response fixture into a page (exposed for tests).
pub fn parse_search_fixture(body: &Value, page: u64, limit: u64) -> AppResult<ProviderPage<Song>> {
    let response: SearchResponse =
        serde_json::from_value(body.clone()).map_err(|error| AppError::Parse(error.to_string()))?;
    if response.code != 200 {
        return Err(AppError::Platform(format!(
            "Netease search failed with code {}",
            response.code
        )));
    }
    let data = response.data.unwrap_or_default();
    let songs: Vec<Song> = data
        .resources
        .into_iter()
        .filter_map(|resource| resource.base_info.simple_song.map(map_simple_song))
        .collect();
    let page = normalize_page(
        page,
        limit,
        ProviderPage::new(songs, data.total_count, page, limit),
    );
    Ok(ProviderPage::new(
        page.items, page.total, page.page, page.limit,
    ))
}

/// Expose a platform-typed helper for callers that only have `Platform`.
pub fn supports_public_search() -> bool {
    true
}

pub fn platform_name() -> &'static str {
    match Platform::Netease {
        Platform::Netease => "netease",
        _ => "netease",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anonymous_username_is_base64_of_device_and_digest() {
        let username = build_anonymous_username("0123456789abcdef0123456789abcdef");
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(username)
            .unwrap();
        let decoded = String::from_utf8(decoded).unwrap();
        let (device, digest) = decoded.split_once(' ').unwrap();
        assert_eq!(device, "0123456789abcdef0123456789abcdef");
        assert_eq!(digest.len(), 24);
    }

    #[test]
    fn eapi_request_encrypts_params_and_decrypts_back() {
        let session = NeteaseAnonSession {
            cookie: "MUSIC_U=token".to_owned(),
            device_id: "device".to_owned(),
            client_sign: "sign".to_owned(),
            user_id: 1,
            init_at_ms: 0,
        };
        let request = build_eapi_request(
            "/eapi/search/song/list/page",
            json!({"keyword": "hello", "limit": 10}),
            &session,
            "1".to_owned(),
        )
        .unwrap();
        assert_eq!(
            request.url,
            "https://interface.music.163.com/eapi/search/song/list/page"
        );
        assert_eq!(
            request
                .headers
                .iter()
                .find(|(name, _)| name == "cookie")
                .unwrap()
                .1,
            "MUSIC_U=token"
        );
        let body = String::from_utf8(request.body.unwrap()).unwrap();
        let encrypted = body.strip_prefix("params=").unwrap();
        let bytes: Vec<u8> = encrypted
            .as_bytes()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect();
        let decrypted = eapi_decrypt(&bytes).unwrap();
        assert!(decrypted.contains("/api/search/song/list/page"));
        assert!(decrypted.contains("hello"));
        assert!(decrypted.contains("clientSign"));
        assert!(decrypted.contains("e_r"));
    }

    #[test]
    fn search_fixture_maps_songs_and_total() {
        let body = json!({
            "code": 200,
            "data": {
                "totalCount": 41,
                "resources": [{
                    "baseInfo": {
                        "simpleSongData": {
                            "id": 123,
                            "name": "Song",
                            "ar": [{"id": 1, "name": "A"}, {"id": 2, "name": "B"}],
                            "al": {"id": 9, "name": "Album", "picUrl": "https://example.test/cover.jpg"},
                            "dt": 215000,
                            "privilege": {"maxbr": 320000, "maxBrLevel": "hires"}
                        }
                    }
                }]
            }
        });
        let page = parse_search_fixture(&body, 1, 20).unwrap();
        assert_eq!(page.total, 41);
        assert_eq!(page.items.len(), 1);
        let song = &page.items[0];
        assert_eq!(song.id, "123");
        assert_eq!(song.artist, "A、B");
        assert_eq!(song.album, "Album");
        assert_eq!(song.duration, 215.0);
        assert_eq!(song.platform, SongPlatform::Netease);
        let lx = song.lx.as_ref().unwrap();
        assert_eq!(lx.source, LxSourcePlatform::Wy);
        let types: Vec<_> = lx
            .types
            .as_ref()
            .unwrap()
            .iter()
            .map(|item| item.quality.clone())
            .collect();
        assert_eq!(
            types,
            vec![
                crate::model::song::AudioQuality::K128,
                crate::model::song::AudioQuality::K320,
                crate::model::song::AudioQuality::Flac24Bit,
            ]
        );
    }

    #[test]
    fn business_error_maps_to_platform_error() {
        let body = json!({"code": 301});
        assert!(matches!(
            parse_search_fixture(&body, 1, 20),
            Err(AppError::Platform(_))
        ));
    }
}
