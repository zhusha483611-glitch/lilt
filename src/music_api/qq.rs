//! QQ Music (Tencent) HTTP requests and response mapping.
//!
//! The endpoint payloads intentionally mirror the public QQ Music web client.  Keeping
//! request construction separate from transport makes the provider easy to fixture-test.

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::model::catalog::{
    AlbumDetail, PaginatedSongsResult, PlaylistDetail, PlaylistSummary, RecommendPlaylist,
    RecommendPlaylistPage, Toplist,
};
use crate::model::lyrics_comments::{SongComment, SongCommentPage, SongCommentUser};
use crate::model::song::{
    AudioQuality, LxQualityDetails, LxSongMeta, LxSongQualityMeta, LxSourcePlatform, Platform,
    Song, SongPlatform,
};
use crate::music_api::http::{HttpMethod, HttpRequest, request_json};

pub const FCG_URL: &str = "https://u.y.qq.com/cgi-bin/musicu.fcg";
pub const LEGACY_LYRIC_URL: &str = "https://c.y.qq.com/lyric/fcgi-bin/fcg_query_lyric_new.fcg";
pub const COMMENTS_URL: &str = "http://c.y.qq.com/base/fcgi-bin/fcg_global_comment_h5.fcg";
const PLAYLIST_SEARCH_URL: &str = "http://c.y.qq.com/soso/fcgi-bin/client_music_search_songlist";
const PLAYLIST_DETAIL_URL: &str = "http://c.y.qq.com/qzone/fcg-bin/fcg_ucc_getcdinfo_byids_cp.fcg";
const ALBUM_DETAIL_URL: &str = "https://i.y.qq.com/v8/fcg-bin/fcg_v8_album_info_cp.fcg";
const URL_REQUEST_MODULE: &str = "vkey.GetVkeyServer";
const SINGER_DETAIL_MODULE: &str = "music.web_singer_info_svr";

const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; WOW64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/86.0.4240.198 Safari/537.36";
const COMMENTS_USER_AGENT: &str =
    "Mozilla/5.0 (compatible; MSIE 9.0; Windows NT 6.1; WOW64; Trident/5.0)";
const COMM_CT: &str = "19";
const COMM_CV: &str = "1859";

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct QqSearchMatch {
    pub id: String,
    pub mid: String,
    pub title: String,
    pub album: String,
    pub artist: String,
    pub duration: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct QqSongDetail {
    pub id: String,
    pub mid: String,
    pub title: String,
    pub album: String,
    pub artist: String,
    pub duration: u64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct QqLyricsPayload {
    pub lyric: String,
    pub trans: String,
    pub roma: String,
}

/// A QQ playlist search page in the same units as the other catalogue
/// providers.  `page` is one-based and `limit` is the requested page size.
#[derive(Clone, Debug, PartialEq)]
pub struct QqPlaylistSearchResult {
    pub playlists: Vec<PlaylistSummary>,
    pub total: u64,
    pub page: u64,
    pub limit: u64,
}

/// A singer returned by QQ's public search endpoint.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QqSinger {
    pub id: String,
    pub name: String,
    pub avatar: Option<String>,
    pub song_count: Option<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QqSingerSearchResult {
    pub singers: Vec<QqSinger>,
    pub total: u64,
    pub page: u64,
    pub limit: u64,
}

/// Direct URL result used by the provider URL adapter.  It is deliberately
/// local to this module so the HTTP contract can evolve independently of the
/// playback resolver's backend trait.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QqProviderUrl {
    pub url: String,
    pub quality: Option<AudioQuality>,
}

pub type ProviderUrl = QqProviderUrl;

#[derive(Serialize)]
struct Comm<'a> {
    ct: &'a str,
    cv: &'a str,
    uin: &'a str,
}

#[derive(Serialize)]
struct SearchParam<'a> {
    search_id: String,
    remoteplace: &'static str,
    query: &'a str,
    search_type: u8,
    num_per_page: u64,
    page_num: u64,
    highlight: u8,
    nqc_flag: u8,
    page_id: u8,
    grp: u8,
}

#[derive(Serialize)]
struct SearchRequest<'a> {
    comm: Comm<'a>,
    req_0: SearchReq<'a>,
}

#[derive(Serialize)]
struct SearchReq<'a> {
    method: &'static str,
    module: &'static str,
    param: SearchParam<'a>,
}

#[derive(Serialize)]
struct DetailRequest<'a> {
    comm: Comm<'a>,
    req: DetailReq<'a>,
}

#[derive(Serialize)]
struct DetailReq<'a> {
    module: &'static str,
    method: &'static str,
    param: DetailParam<'a>,
}

#[derive(Serialize)]
struct DetailParam<'a> {
    song_type: u8,
    song_mid: &'a str,
}

#[derive(Serialize)]
struct LyricsRequest<'a> {
    comm: Comm<'a>,
    req_0: LyricsReq,
}

#[derive(Serialize)]
struct LyricsReq {
    method: &'static str,
    module: &'static str,
    param: LyricsParam,
}

#[derive(Serialize)]
struct LyricsParam {
    #[serde(rename = "songID")]
    song_id: u64,
    #[serde(rename = "songName")]
    song_name: String,
    #[serde(rename = "albumName")]
    album_name: String,
    #[serde(rename = "singerName")]
    singer_name: String,
    format: &'static str,
    crypt: u8,
    qrc: u8,
    trans: u8,
    roma: u8,
    cv: u64,
    ct: u64,
    lrc_t: u8,
    qrc_t: u8,
    roma_t: u8,
    trans_t: u8,
    #[serde(rename = "type")]
    lyric_type: i8,
    interval: u64,
}

#[derive(Serialize)]
struct HotCommentsRequest<'a> {
    comm: HotComm,
    req: HotCommentsReq<'a>,
}

#[derive(Serialize)]
struct HotComm {
    cv: u64,
    ct: u64,
    format: &'static str,
    #[serde(rename = "inCharset")]
    in_charset: &'static str,
    #[serde(rename = "outCharset")]
    out_charset: &'static str,
    notice: u8,
    platform: &'static str,
    #[serde(rename = "needNewCode")]
    need_new_code: u8,
    uin: u64,
}

#[derive(Serialize)]
struct HotCommentsReq<'a> {
    module: &'static str,
    method: &'static str,
    param: HotCommentsParam<'a>,
}

#[derive(Serialize)]
struct HotCommentsParam<'a> {
    #[serde(rename = "BizType")]
    biz_type: u8,
    #[serde(rename = "BizId")]
    biz_id: &'a str,
    #[serde(rename = "LastCommentSeqNo")]
    last_comment_seq_no: &'static str,
    #[serde(rename = "PageSize")]
    page_size: u64,
    #[serde(rename = "PageNum")]
    page_num: u64,
    #[serde(rename = "HotType")]
    hot_type: u8,
    #[serde(rename = "WithAirborne")]
    with_airborne: u8,
    #[serde(rename = "PicEnable")]
    pic_enable: u8,
}

fn fcg_headers() -> Vec<(String, String)> {
    vec![
        ("content-type".to_owned(), "application/json".to_owned()),
        ("referer".to_owned(), "https://y.qq.com".to_owned()),
        ("user-agent".to_owned(), USER_AGENT.to_owned()),
    ]
}

fn validate_page(page: u64, limit: u64) -> AppResult<()> {
    if page == 0 {
        return Err(AppError::InvalidInput(
            "QQ comment page must be at least 1".to_owned(),
        ));
    }
    if limit == 0 {
        return Err(AppError::InvalidInput(
            "QQ comment limit must be greater than 0".to_owned(),
        ));
    }
    Ok(())
}

fn valid_song_id(song_id: &str) -> AppResult<u64> {
    let normalized = song_id.trim();
    if normalized.is_empty() || !normalized.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(AppError::InvalidInput(
            "QQ song ID must be numeric".to_owned(),
        ));
    }
    normalized
        .parse::<u64>()
        .map_err(|error| AppError::InvalidInput(error.to_string()))
}

fn base64_text(value: &str) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(value.as_bytes())
}

pub fn build_search_request(keyword: &str, page: u64, limit: u64) -> AppResult<HttpRequest> {
    if keyword.trim().is_empty() {
        return Err(AppError::InvalidInput(
            "QQ search keyword cannot be empty".to_owned(),
        ));
    }
    validate_page(page, limit)?;
    let body = SearchRequest {
        comm: Comm {
            ct: COMM_CT,
            cv: COMM_CV,
            uin: "0",
        },
        req_0: SearchReq {
            method: "DoSearchForQQMusicLite",
            module: "music.search.SearchCgiService",
            param: SearchParam {
                search_id: format!("{}{}", chrono::Utc::now().timestamp_millis(), page),
                remoteplace: "search.android.keyboard",
                query: keyword,
                search_type: 0,
                num_per_page: limit,
                page_num: page,
                highlight: 0,
                nqc_flag: 0,
                page_id: 1,
                grp: 1,
            },
        },
    };
    let mut request = HttpRequest::new(HttpMethod::Post, FCG_URL).body_json(&body)?;
    for (name, value) in fcg_headers() {
        request = request.header(name, value);
    }
    Ok(request)
}

pub fn build_song_detail_request(songmid: &str) -> AppResult<HttpRequest> {
    if songmid.trim().is_empty() {
        return Err(AppError::InvalidInput(
            "QQ song mid cannot be empty".to_owned(),
        ));
    }
    let body = DetailRequest {
        comm: Comm {
            ct: COMM_CT,
            cv: COMM_CV,
            uin: "0",
        },
        req: DetailReq {
            module: "music.pf_song_detail_svr",
            method: "get_song_detail_yqq",
            param: DetailParam {
                song_type: 0,
                song_mid: songmid,
            },
        },
    };
    let mut request = HttpRequest::new(HttpMethod::Post, FCG_URL).body_json(&body)?;
    for (name, value) in fcg_headers() {
        request = request.header(name, value);
    }
    Ok(request)
}

pub fn build_lyric_request(
    song_id: &str,
    title: &str,
    album: &str,
    artist: &str,
    duration_sec: u64,
) -> AppResult<HttpRequest> {
    let song_id = valid_song_id(song_id)?;
    let body = LyricsRequest {
        comm: Comm {
            ct: COMM_CT,
            cv: COMM_CV,
            uin: "0",
        },
        req_0: LyricsReq {
            method: "GetPlayLyricInfo",
            module: "music.musichallSong.PlayLyricInfo",
            param: LyricsParam {
                song_id,
                song_name: base64_text(title),
                album_name: base64_text(album),
                singer_name: base64_text(artist),
                format: "json",
                crypt: 1,
                qrc: 1,
                trans: 1,
                roma: 1,
                cv: 1873,
                ct: 19,
                lrc_t: 0,
                qrc_t: 0,
                roma_t: 0,
                trans_t: 0,
                lyric_type: -1,
                interval: duration_sec,
            },
        },
    };
    let mut request = HttpRequest::new(HttpMethod::Post, FCG_URL).body_json(&body)?;
    for (name, value) in fcg_headers() {
        request = request.header(name, value);
    }
    Ok(request)
}

pub fn build_legacy_lyric_request(songmid: &str) -> AppResult<HttpRequest> {
    if songmid.trim().is_empty() {
        return Err(AppError::InvalidInput(
            "QQ song mid cannot be empty".to_owned(),
        ));
    }
    Ok(HttpRequest::new(HttpMethod::Get, LEGACY_LYRIC_URL)
        .query("songmid", songmid)
        .query("g_tk", "5381")
        .query("loginUin", "0")
        .query("hostUin", "0")
        .query("format", "json")
        .query("inCharset", "utf8")
        .query("outCharset", "utf-8")
        .query("platform", "yqq")
        .header("referer", "https://y.qq.com/portal/player.html")
        .header("user-agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36"))
}

pub fn build_comments_request(song_id: &str, page: u64, limit: u64) -> AppResult<HttpRequest> {
    valid_song_id(song_id)?;
    validate_page(page, limit)?;
    let mut form = url::form_urlencoded::Serializer::new(String::new());
    form.append_pair("uin", "0");
    form.append_pair("format", "json");
    form.append_pair("cid", "205360772");
    form.append_pair("reqtype", "2");
    form.append_pair("biztype", "1");
    form.append_pair("topid", song_id);
    form.append_pair("cmd", "8");
    form.append_pair("needmusiccrit", "1");
    form.append_pair("pagenum", &(page - 1).to_string());
    form.append_pair("pagesize", &limit.to_string());
    Ok(HttpRequest::new(HttpMethod::Post, COMMENTS_URL)
        .header("content-type", "application/x-www-form-urlencoded")
        .header("user-agent", COMMENTS_USER_AGENT)
        .body(form.finish().into_bytes()))
}

pub fn build_hot_comments_request(song_id: &str, page: u64, limit: u64) -> AppResult<HttpRequest> {
    valid_song_id(song_id)?;
    validate_page(page, limit)?;
    let body = HotCommentsRequest {
        comm: HotComm {
            cv: 4_747_474,
            ct: 24,
            format: "json",
            in_charset: "utf-8",
            out_charset: "utf-8",
            notice: 0,
            platform: "yqq.json",
            need_new_code: 1,
            uin: 0,
        },
        req: HotCommentsReq {
            module: "music.globalComment.CommentRead",
            method: "GetHotCommentList",
            param: HotCommentsParam {
                biz_type: 1,
                biz_id: song_id,
                last_comment_seq_no: "",
                page_size: limit,
                page_num: page - 1,
                hot_type: 1,
                with_airborne: 0,
                pic_enable: 1,
            },
        },
    };
    let mut request = HttpRequest::new(HttpMethod::Post, FCG_URL).body_json(&body)?;
    request = request
        .header("user-agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/113.0.0.0 Safari/537.36 Edg/113.0.0.0")
        .header("referer", "https://y.qq.com/")
        .header("origin", "https://y.qq.com");
    Ok(request)
}

fn validate_catalog_page(page: u64, limit: u64) -> AppResult<()> {
    if page == 0 {
        return Err(AppError::InvalidInput(
            "QQ catalogue page must be at least 1".to_owned(),
        ));
    }
    if limit == 0 {
        return Err(AppError::InvalidInput(
            "QQ catalogue limit must be greater than 0".to_owned(),
        ));
    }
    Ok(())
}

/// Build QQ's legacy playlist-search request.  The endpoint uses a zero-based
/// `page_no`, while the public API remains one-based.
pub fn build_playlist_search_request(
    keyword: &str,
    page: u64,
    limit: u64,
) -> AppResult<HttpRequest> {
    if keyword.trim().is_empty() {
        return Err(AppError::InvalidInput(
            "QQ playlist search keyword cannot be empty".to_owned(),
        ));
    }
    validate_catalog_page(page, limit)?;
    Ok(HttpRequest::get(PLAYLIST_SEARCH_URL)
        .query("page_no", (page - 1).to_string())
        .query("num_per_page", limit.to_string())
        .query("format", "json")
        .query("query", keyword)
        .query("remoteplace", "txt.yqq.playlist")
        .query("inCharset", "utf8")
        .query("outCharset", "utf-8")
        .header("referer", "http://y.qq.com/portal/search.html")
        .header("user-agent", USER_AGENT.to_owned()))
}

/// Build a playlist detail request.  QQ returns the complete song list in one
/// response; [`playlist_detail_page`] applies the stable page slice locally.
pub fn build_playlist_detail_request(id: &str) -> AppResult<HttpRequest> {
    let id = id.trim();
    if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(AppError::InvalidInput(
            "QQ playlist ID must be numeric".to_owned(),
        ));
    }
    Ok(HttpRequest::get(PLAYLIST_DETAIL_URL)
        .query("type", "1")
        .query("json", "1")
        .query("utf8", "1")
        .query("onlysong", "0")
        .query("new_format", "1")
        .query("disstid", id)
        .query("loginUin", "0")
        .query("hostUin", "0")
        .query("format", "json")
        .query("inCharset", "utf8")
        .query("outCharset", "utf-8")
        .query("notice", "0")
        .query("platform", "yqq.json")
        .query("needNewCode", "0")
        .header("origin", "https://y.qq.com")
        .header(
            "referer",
            format!("https://y.qq.com/n/yqq/playsquare/{id}.html"),
        )
        .header("user-agent", USER_AGENT.to_owned()))
}

/// Build the QQ playlist plaza request.  Supplying a tag uses the category
/// endpoint; an empty tag uses the all-playlists endpoint.
pub fn build_recommend_playlists_request(
    sort_id: &str,
    tag_id: &str,
    page: u64,
    limit: u64,
) -> AppResult<HttpRequest> {
    validate_catalog_page(page, limit)?;
    let body = if tag_id.trim().is_empty() {
        serde_json::json!({
            "comm": {"cv": 1602, "ct": 20},
            "playlist": {
                "method": "get_playlist_by_tag",
                "module": "playlist.PlayListPlazaServer",
                "param": {
                    "id": 10000000,
                    "sin": limit.saturating_mul(page - 1),
                    "size": limit,
                    "order": if sort_id.trim().is_empty() { "5" } else { sort_id },
                    "cur_page": page
                }
            }
        })
    } else {
        let id = tag_id
            .parse::<u64>()
            .map_err(|_| AppError::InvalidInput("QQ playlist tag ID must be numeric".to_owned()))?;
        serde_json::json!({
            "comm": {"cv": 1602, "ct": 20},
            "playlist": {
                "method": "get_category_content",
                "module": "playlist.PlayListCategoryServer",
                "param": {
                    "titleid": id,
                    "caller": "0",
                    "category_id": id,
                    "size": limit,
                    "page": page - 1,
                    "use_page": 1
                }
            }
        })
    };
    let encoded =
        serde_json::to_string(&body).map_err(|error| AppError::Parse(error.to_string()))?;
    Ok(HttpRequest::get(FCG_URL)
        .query("loginUin", "0")
        .query("hostUin", "0")
        .query("format", "json")
        .query("inCharset", "utf-8")
        .query("outCharset", "utf-8")
        .query("notice", "0")
        .query("platform", "wk_v15.json")
        .query("needNewCode", "0")
        .query("data", encoded)
        .header("referer", "https://y.qq.com/")
        .header("user-agent", USER_AGENT.to_owned()))
}

/// Request the current QQ chart catalogue.  QQ's chart page intentionally
/// excludes the MV chart in the parser below.
pub fn build_toplists_request() -> HttpRequest {
    HttpRequest::get("https://c.y.qq.com/v8/fcg-bin/fcg_myqq_toplist.fcg")
        .query("g_tk", "1928093487")
        .query("inCharset", "utf-8")
        .query("outCharset", "utf-8")
        .query("notice", "0")
        .query("format", "json")
        .query("uin", "0")
        .query("needNewCode", "1")
        .query("platform", "h5")
        .header("referer", "https://y.qq.com/")
        .header("user-agent", USER_AGENT.to_owned())
}

/// Build a chart-detail request.  `period` is obtained from QQ's chart page;
/// an empty period is accepted by the endpoint and is useful for fixtures.
pub fn build_toplist_request(id: &str, period: &str, limit: u64) -> AppResult<HttpRequest> {
    let id = id.trim().strip_prefix("tx__").unwrap_or(id.trim());
    if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(AppError::InvalidInput(
            "QQ toplist ID must be numeric".to_owned(),
        ));
    }
    if limit == 0 {
        return Err(AppError::InvalidInput(
            "QQ toplist limit must be greater than 0".to_owned(),
        ));
    }
    let body = serde_json::json!({
        "comm": {"uin": 0, "format": "json", "ct": 20, "cv": 1859},
        "toplist": {
            "module": "musicToplist.ToplistInfoServer",
            "method": "GetDetail",
            "param": {"topid": id.parse::<u64>().unwrap_or_default(), "num": limit, "period": period}
        }
    });
    let mut request = HttpRequest::new(HttpMethod::Post, FCG_URL).body_json(&body)?;
    request = request
        .header("referer", "https://y.qq.com/")
        .header("user-agent", USER_AGENT.to_owned());
    Ok(request)
}

/// Build a singer-detail request.  QQ returns both singer metadata and a song
/// list from this single module.
pub fn build_singer_detail_request(
    singermid: &str,
    page: u64,
    limit: u64,
) -> AppResult<HttpRequest> {
    if singermid.trim().is_empty() {
        return Err(AppError::InvalidInput(
            "QQ singer mid cannot be empty".to_owned(),
        ));
    }
    validate_catalog_page(page, limit)?;
    let body = serde_json::json!({
        "comm": {"ct": 19, "cv": 1859, "uin": "0"},
        "singer": {
            "module": SINGER_DETAIL_MODULE,
            "method": "get_singer_detail_info",
            "param": {
                "singermid": singermid,
                "sort": 5,
                "sin": limit.saturating_mul(page - 1),
                "num": limit
            }
        }
    });
    let mut request = HttpRequest::new(HttpMethod::Post, FCG_URL).body_json(&body)?;
    request = request
        .header("referer", "https://y.qq.com/")
        .header("user-agent", USER_AGENT.to_owned());
    Ok(request)
}

/// Build the public QQ album detail request.  Both numeric album IDs and
/// album mids are accepted by the legacy endpoint.
pub fn build_album_detail_request(id: &str) -> AppResult<HttpRequest> {
    let id = id.trim();
    if id.is_empty() {
        return Err(AppError::InvalidInput(
            "QQ album ID cannot be empty".to_owned(),
        ));
    }
    let key = if id.bytes().all(|byte| byte.is_ascii_digit()) {
        "albumid"
    } else {
        "albummid"
    };
    Ok(HttpRequest::get(ALBUM_DETAIL_URL)
        .query(key, id)
        .header("referer", "https://y.qq.com/")
        .header("user-agent", USER_AGENT.to_owned()))
}

fn qq_song_mid(song: &Song) -> Option<String> {
    song.lx
        .as_ref()
        .and_then(|meta| meta.songmid.clone())
        .or_else(|| (!song.id.trim().is_empty()).then(|| song.id.trim().to_owned()))
}

fn qq_media_mid(song: &Song) -> Option<String> {
    song.lx
        .as_ref()
        .and_then(|meta| meta.str_media_mid.clone())
        .filter(|value| !value.trim().is_empty())
}

fn qq_quality_filename(song: &Song, quality: &AudioQuality) -> AppResult<(String, &'static str)> {
    let media_mid = qq_media_mid(song).or_else(|| qq_song_mid(song));
    let media_mid =
        media_mid.ok_or_else(|| AppError::InvalidInput("QQ song mid is unavailable".to_owned()))?;
    let (prefix, extension) = match quality {
        AudioQuality::K128 => ("M500", "mp3"),
        AudioQuality::K320 => ("M800", "mp3"),
        AudioQuality::Flac => ("F000", "flac"),
        AudioQuality::Flac24Bit | AudioQuality::Hires => ("RS01", "flac"),
        AudioQuality::Atmos | AudioQuality::Master => {
            return Err(AppError::Platform(
                "QQ does not support this audio quality".to_owned(),
            ));
        }
    };
    Ok((format!("{prefix}{media_mid}.{extension}"), extension))
}

/// Build QQ's vkey request for a concrete song and quality.
pub fn build_url_request(song: &Song, quality: &AudioQuality) -> AppResult<HttpRequest> {
    let songmid = qq_song_mid(song)
        .ok_or_else(|| AppError::InvalidInput("QQ song mid is unavailable".to_owned()))?;
    let (filename, extension) = qq_quality_filename(song, quality)?;
    let body = serde_json::json!({
        "comm": {"uin": 0, "format": "json", "ct": 24, "cv": 0},
        "req_0": {
            "module": URL_REQUEST_MODULE,
            "method": "CgiGetVkey",
            "param": {
                "guid": "10000",
                "songmid": [songmid],
                "songtype": [0],
                "uin": "0",
                "loginflag": 1,
                "platform": "20",
                "filename": [filename],
                "filetype": [extension]
            }
        }
    });
    let mut request = HttpRequest::new(HttpMethod::Post, FCG_URL).body_json(&body)?;
    request = request
        .header("referer", "https://y.qq.com/")
        .header("origin", "https://y.qq.com")
        .header("user-agent", USER_AGENT.to_owned());
    Ok(request)
}

#[derive(Deserialize)]
struct Wrapper<T> {
    #[serde(default)]
    req_0: Option<Module<T>>,
    #[serde(default)]
    req: Option<Module<T>>,
    #[serde(default)]
    code: i64,
}

#[derive(Deserialize)]
struct Module<T> {
    #[serde(default)]
    code: i64,
    #[serde(default)]
    data: Option<T>,
}

#[derive(Deserialize, Default)]
struct SearchData {
    #[serde(default)]
    body: Option<SearchBody>,
}

#[derive(Deserialize)]
struct SearchBody {
    #[serde(default, rename = "item_song")]
    item_song: Vec<SearchItem>,
}

#[derive(Deserialize)]
struct SearchItem {
    #[serde(default)]
    mid: String,
    #[serde(default)]
    id: serde_json::Value,
    #[serde(default)]
    title: String,
    #[serde(default)]
    singer: Vec<NameValue>,
    #[serde(default)]
    album: Option<NameValue>,
    #[serde(default)]
    interval: u64,
}

#[derive(Deserialize)]
struct NameValue {
    #[serde(default)]
    name: String,
}

#[derive(Deserialize, Default)]
struct DetailData {
    #[serde(default)]
    track_info: Option<DetailTrack>,
}

#[derive(Deserialize)]
struct DetailTrack {
    #[serde(default)]
    mid: String,
    #[serde(default)]
    id: serde_json::Value,
    #[serde(default)]
    title: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    interval: u64,
    #[serde(default)]
    singer: Vec<NameValue>,
    #[serde(default)]
    album: Option<NameValue>,
}

#[derive(Deserialize, Default)]
struct CatalogSong {
    #[serde(default, alias = "songmid")]
    mid: String,
    #[serde(default, alias = "songid")]
    id: serde_json::Value,
    #[serde(default, alias = "songname", alias = "name")]
    title: String,
    #[serde(default)]
    interval: u64,
    #[serde(default)]
    singer: Vec<CatalogSinger>,
    #[serde(default)]
    album: Option<CatalogAlbum>,
    #[serde(default)]
    file: CatalogFile,
}

#[derive(Deserialize, Default)]
struct CatalogSinger {
    #[serde(default)]
    mid: String,
    #[serde(default)]
    name: String,
}

#[derive(Deserialize, Default)]
struct CatalogAlbum {
    #[serde(default)]
    mid: String,
    #[serde(default)]
    name: String,
}

#[derive(Deserialize, Default)]
struct CatalogFile {
    #[serde(default)]
    media_mid: String,
    #[serde(default)]
    size_128mp3: u64,
    #[serde(default)]
    size_320mp3: u64,
    #[serde(default)]
    size_flac: u64,
    #[serde(default)]
    size_hires: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QqSingerDetail {
    pub singer: QqSinger,
    pub songs: Vec<Song>,
    pub total: u64,
    pub page: u64,
    pub limit: u64,
}

#[derive(Deserialize, Default)]
struct LyricsData {
    #[serde(default)]
    lyric: Option<String>,
    #[serde(default)]
    trans: Option<String>,
    #[serde(default)]
    roma: Option<String>,
}

#[derive(Deserialize)]
struct LegacyLyricsResponse {
    #[serde(default)]
    code: i64,
    #[serde(default)]
    retcode: i64,
    #[serde(default)]
    lyric: Option<String>,
    #[serde(default)]
    trans: Option<String>,
    #[serde(default)]
    roma: Option<String>,
}

pub async fn search(keyword: &str, page: u64, limit: u64) -> AppResult<Vec<QqSearchMatch>> {
    let response: Wrapper<SearchData> =
        request_json(build_search_request(keyword, page, limit)?).await?;
    let module = response.req_0.or(response.req);
    if response.code != 0 || module.as_ref().is_some_and(|item| item.code != 0) {
        return Err(AppError::Platform("QQ search request failed".to_owned()));
    }
    Ok(module
        .and_then(|item| item.data)
        .and_then(|data| data.body)
        .map(|body| {
            body.item_song
                .into_iter()
                .map(|item| QqSearchMatch {
                    id: value_string(item.id),
                    mid: item.mid,
                    title: item.title,
                    album: item.album.map(|album| album.name).unwrap_or_default(),
                    artist: join_names(item.singer),
                    duration: item.interval.saturating_mul(1_000),
                })
                .collect()
        })
        .unwrap_or_default())
}

fn parse_catalog_song(item: CatalogSong) -> Option<Song> {
    let id = value_string(item.id);
    let mid = if item.mid.is_empty() {
        id.clone()
    } else {
        item.mid
    };
    if id.is_empty() && mid.is_empty() {
        return None;
    }
    let artist = item
        .singer
        .iter()
        .map(|singer| singer.name.trim())
        .filter(|name| !name.is_empty())
        .collect::<Vec<_>>()
        .join("、");
    let album_mid = item
        .album
        .as_ref()
        .map(|album| album.mid.clone())
        .filter(|mid| !mid.is_empty());
    let album_name = item
        .album
        .as_ref()
        .map(|album| album.name.clone())
        .unwrap_or_default();
    let cover = album_mid
        .as_deref()
        .filter(|mid| !mid.is_empty() && *mid != "空")
        .map(|mid| format!("https://y.gtimg.cn/music/photo_new/T002R500x500M000{mid}.jpg"))
        .or_else(|| {
            item.singer.first().map(|singer| {
                format!(
                    "https://y.gtimg.cn/music/photo_new/T001R500x500M000{}.jpg",
                    singer.mid
                )
            })
        });
    let mut types = Vec::new();
    let mut details = std::collections::BTreeMap::new();
    let add_quality = |types: &mut Vec<LxSongQualityMeta>,
                       details: &mut std::collections::BTreeMap<String, LxQualityDetails>,
                       quality: AudioQuality,
                       key: &str,
                       size: u64| {
        if size == 0 {
            return;
        }
        let value = size.to_string();
        types.push(LxSongQualityMeta {
            quality,
            size: Some(value.clone()),
            hash: None,
        });
        details.insert(
            key.to_owned(),
            LxQualityDetails {
                size: Some(value),
                hash: None,
            },
        );
    };
    add_quality(
        &mut types,
        &mut details,
        AudioQuality::K128,
        "128k",
        item.file.size_128mp3,
    );
    add_quality(
        &mut types,
        &mut details,
        AudioQuality::K320,
        "320k",
        item.file.size_320mp3,
    );
    add_quality(
        &mut types,
        &mut details,
        AudioQuality::Flac,
        "flac",
        item.file.size_flac,
    );
    add_quality(
        &mut types,
        &mut details,
        AudioQuality::Flac24Bit,
        "flac24bit",
        item.file.size_hires,
    );
    let songmid = (!mid.is_empty()).then_some(mid.clone());
    Some(Song {
        id: if id.is_empty() {
            mid.clone()
        } else {
            id.clone()
        },
        name: item.title,
        artist,
        artists: None,
        album: album_name.clone(),
        album_id: album_mid.clone(),
        duration: item.interval as f64,
        cover: cover.clone(),
        url: None,
        lrc: None,
        platform: SongPlatform::Qq,
        quality: None,
        lx: Some(LxSongMeta {
            source: LxSourcePlatform::Tx,
            songmid,
            song_id: (!id.is_empty()).then_some(id),
            album_id: album_mid.clone(),
            album_mid,
            str_media_mid: (!item.file.media_mid.is_empty()).then_some(item.file.media_mid),
            hash: None,
            copyright_id: None,
            lrc_url: None,
            mrc_url: None,
            trc_url: None,
            interval: Some(item.interval.to_string()),
            album_name: (!album_name.is_empty()).then_some(album_name),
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

fn parse_playlist_summary(value: &serde_json::Value) -> PlaylistSummary {
    let id = value
        .get("dissid")
        .or_else(|| value.get("tid"))
        .map(|value| value_string(value.clone()))
        .unwrap_or_default();
    let creator = value
        .get("creator")
        .and_then(|creator| creator.get("name").or_else(|| creator.get("nick")))
        .or_else(|| value.get("creator_name"))
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .filter(|name| !name.is_empty());
    PlaylistSummary {
        id,
        name: value
            .get("dissname")
            .or_else(|| value.get("title"))
            .or_else(|| value.get("name"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        creator,
        cover: value
            .get("imgurl")
            .or_else(|| value.get("cover_url_medium"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned),
        track_count: value
            .get("song_count")
            .or_else(|| value.get("total"))
            .and_then(value_u64),
        play_count: value
            .get("listennum")
            .or_else(|| value.get("access_num"))
            .and_then(value_u64),
        platform: Platform::Qq,
    }
}

fn value_u64(value: &serde_json::Value) -> Option<u64> {
    value
        .as_u64()
        .or_else(|| value.as_i64().and_then(|number| u64::try_from(number).ok()))
        .or_else(|| value.as_str().and_then(|text| text.parse::<u64>().ok()))
}

fn playlist_summary_list(data: &serde_json::Value) -> Vec<PlaylistSummary> {
    data.get("list")
        .or_else(|| data.pointer("/data/list"))
        .and_then(serde_json::Value::as_array)
        .map(|items| items.iter().map(parse_playlist_summary).collect())
        .unwrap_or_default()
}

fn parse_playlist_songs(value: &serde_json::Value) -> Vec<Song> {
    let list = value
        .pointer("/cdlist/0/songlist")
        .or_else(|| value.pointer("/data/cdlist/0/songlist"))
        .or_else(|| value.get("songlist"));
    list.and_then(serde_json::Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| serde_json::from_value::<CatalogSong>(item.clone()).ok())
                .filter_map(parse_catalog_song)
                .collect()
        })
        .unwrap_or_default()
}

fn playlist_info(value: &serde_json::Value, id: &str, songs: &[Song]) -> PlaylistDetail {
    let cdlist = value.pointer("/cdlist/0").unwrap_or(value);
    PlaylistDetail {
        id: id.to_owned(),
        name: cdlist
            .get("dissname")
            .or_else(|| cdlist.get("name"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("未知歌单")
            .to_owned(),
        description: cdlist
            .get("desc")
            .or_else(|| cdlist.get("introduction"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        cover: cdlist
            .get("logo")
            .or_else(|| cdlist.get("cover_url_medium"))
            .and_then(serde_json::Value::as_str)
            .or_else(|| songs.first().and_then(|song| song.cover.as_deref()))
            .unwrap_or_default()
            .to_owned(),
        author: cdlist
            .get("nickname")
            .or_else(|| cdlist.get("creator"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        play_count: cdlist.get("visitnum").and_then(value_u64),
        songs: songs.to_vec(),
        platform: Platform::Qq,
    }
}

fn parse_toplists(value: &serde_json::Value) -> Vec<Toplist> {
    value
        .pointer("/data/topList")
        .or_else(|| value.pointer("/topList"))
        .and_then(serde_json::Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let id = item.get("id").and_then(value_u64)?;
                    if id == 201 {
                        return None;
                    }
                    let mut name = item
                        .get("topTitle")
                        .or_else(|| item.get("name"))
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or_default()
                        .to_owned();
                    if let Some(stripped) = name.strip_prefix("巅峰榜·") {
                        name = stripped.to_owned();
                    }
                    if !name.ends_with('榜') {
                        name.push('榜');
                    }
                    Some(Toplist {
                        id: id.to_string(),
                        name,
                        description: None,
                        cover: item
                            .get("picUrl")
                            .and_then(serde_json::Value::as_str)
                            .map(str::to_owned),
                        update_time: None,
                        platform: Platform::Qq,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn parse_toplist_songs(value: &serde_json::Value) -> Vec<Song> {
    value
        .pointer("/toplist/data/songInfoList")
        .or_else(|| value.pointer("/data/songInfoList"))
        .and_then(serde_json::Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| serde_json::from_value::<CatalogSong>(item.clone()).ok())
                .filter_map(parse_catalog_song)
                .collect()
        })
        .unwrap_or_default()
}

/// Parse the legacy playlist-search response without touching the network.
pub fn parse_playlist_search_response(
    value: &serde_json::Value,
    page: u64,
    limit: u64,
) -> AppResult<QqPlaylistSearchResult> {
    validate_catalog_page(page, limit)?;
    if value.get("code").and_then(serde_json::Value::as_i64) != Some(0) {
        return Err(AppError::Platform(
            "QQ playlist search request failed".to_owned(),
        ));
    }
    let data = value.get("data").unwrap_or(value);
    let playlists = playlist_summary_list(data);
    let total = data
        .get("sum")
        .and_then(value_u64)
        .unwrap_or(playlists.len() as u64);
    Ok(QqPlaylistSearchResult {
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
) -> AppResult<QqPlaylistSearchResult> {
    let body: serde_json::Value =
        request_json(build_playlist_search_request(keyword, page, limit)?).await?;
    parse_playlist_search_response(&body, page, limit)
}

/// Parse and map QQ playlist metadata and all songs.  Missing `cdlist` is an
/// explicit not-found (`None`) rather than a fabricated empty playlist.
pub fn parse_playlist_detail_response(
    value: &serde_json::Value,
    id: &str,
) -> AppResult<Option<PlaylistDetail>> {
    if value.get("code").and_then(serde_json::Value::as_i64) != Some(0) {
        return Err(AppError::Platform(
            "QQ playlist detail request failed".to_owned(),
        ));
    }
    let Some(cdlist) = value
        .get("cdlist")
        .and_then(serde_json::Value::as_array)
        .and_then(|items| items.first())
    else {
        return Ok(None);
    };
    let songs = parse_playlist_songs(value);
    Ok(Some(playlist_info(cdlist, id, &songs)))
}

pub async fn playlist_detail(id: &str) -> AppResult<Option<PlaylistDetail>> {
    let body: serde_json::Value = request_json(build_playlist_detail_request(id)?).await?;
    parse_playlist_detail_response(&body, id.trim())
}

pub fn parse_playlist_detail_page_response(
    value: &serde_json::Value,
    id: &str,
    page: u64,
    limit: u64,
) -> AppResult<PaginatedSongsResult> {
    validate_catalog_page(page, limit)?;
    let Some(detail) = parse_playlist_detail_response(value, id)? else {
        return Err(AppError::Platform("QQ playlist was not found".to_owned()));
    };
    let total = detail.songs.len() as u64;
    let start = limit.saturating_mul(page - 1) as usize;
    let songs = detail
        .songs
        .into_iter()
        .skip(start)
        .take(limit as usize)
        .collect::<Vec<_>>();
    Ok(PaginatedSongsResult {
        songs,
        total,
        page,
        limit,
        has_more: page.saturating_mul(limit) < total,
        info: Some(PlaylistDetail {
            songs: Vec::new(),
            ..detail
        }),
    })
}

pub async fn playlist_detail_page(
    id: &str,
    page: u64,
    limit: u64,
) -> AppResult<PaginatedSongsResult> {
    let body: serde_json::Value = request_json(build_playlist_detail_request(id)?).await?;
    parse_playlist_detail_page_response(&body, id.trim(), page, limit)
}

pub fn parse_toplists_response(value: &serde_json::Value) -> AppResult<Vec<Toplist>> {
    if value.get("code").and_then(serde_json::Value::as_i64) != Some(0) {
        return Err(AppError::Platform("QQ toplist request failed".to_owned()));
    }
    Ok(parse_toplists(value))
}

pub async fn toplists() -> AppResult<Vec<Toplist>> {
    let body: serde_json::Value = request_json(build_toplists_request()).await?;
    parse_toplists_response(&body)
}

pub fn parse_toplist_page_response(
    value: &serde_json::Value,
    id: &str,
    page: u64,
    limit: u64,
) -> AppResult<PaginatedSongsResult> {
    validate_catalog_page(page, limit)?;
    if value.get("code").and_then(serde_json::Value::as_i64) != Some(0) {
        return Err(AppError::Platform("QQ toplist request failed".to_owned()));
    }
    let songs = parse_toplist_songs(value);
    let total = value
        .pointer("/toplist/data/totalSongNum")
        .or_else(|| value.pointer("/toplist/data/songInfoList"))
        .and_then(|value| {
            value_u64(value).or_else(|| value.as_array().map(|items| items.len() as u64))
        })
        .unwrap_or(songs.len() as u64);
    let start = limit.saturating_mul(page - 1) as usize;
    Ok(PaginatedSongsResult {
        songs: songs.into_iter().skip(start).take(limit as usize).collect(),
        total,
        page,
        limit,
        has_more: page.saturating_mul(limit) < total,
        info: Some(PlaylistDetail {
            id: id.to_owned(),
            name: String::new(),
            description: String::new(),
            cover: String::new(),
            author: String::new(),
            play_count: None,
            songs: Vec::new(),
            platform: Platform::Qq,
        }),
    })
}

/// Resolve QQ's current chart period from the public chart page.  QQ embeds
/// it in `data-tid=".../<id>" data-date="..."` attributes.
pub async fn toplist_period(id: &str) -> AppResult<String> {
    let id = id.trim().strip_prefix("tx__").unwrap_or(id.trim());
    if id.is_empty() {
        return Err(AppError::InvalidInput(
            "QQ toplist ID cannot be empty".to_owned(),
        ));
    }
    let html = crate::music_api::http::request_text(
        HttpRequest::get("https://c.y.qq.com/node/pc/wk_v15/top.html")
            .header("user-agent", USER_AGENT.to_owned()),
    )
    .await?;
    let marker = format!("data-tid=\"/{id}");
    let Some(start) = html.find(&marker) else {
        return Err(AppError::Parse("QQ toplist period is missing".to_owned()));
    };
    let tail = &html[start + marker.len()..];
    let Some(date_marker) = tail.find("data-date=\"") else {
        return Err(AppError::Parse("QQ toplist period is missing".to_owned()));
    };
    let period = &tail[date_marker + 11..];
    let Some(end) = period.find('"') else {
        return Err(AppError::Parse("QQ toplist period is malformed".to_owned()));
    };
    let value = &period[..end];
    (!value.is_empty())
        .then_some(value.to_owned())
        .ok_or_else(|| AppError::Parse("QQ toplist period is empty".to_owned()))
}

pub async fn toplist_page(id: &str, page: u64, limit: u64) -> AppResult<PaginatedSongsResult> {
    validate_catalog_page(page, limit)?;
    let period = toplist_period(id).await?;
    let body: serde_json::Value =
        request_json(build_toplist_request(id, &period, limit * page)?).await?;
    parse_toplist_page_response(&body, id, page, limit)
}

fn recommend_playlist(value: &serde_json::Value) -> RecommendPlaylist {
    RecommendPlaylist {
        id: value
            .get("tid")
            .or_else(|| value.get("dissid"))
            .or_else(|| value.get("id"))
            .map(|value| value_string(value.clone()))
            .unwrap_or_default(),
        name: value
            .get("title")
            .or_else(|| value.get("dissname"))
            .or_else(|| value.get("name"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        cover: value
            .get("cover_url_medium")
            .or_else(|| value.get("imgurl"))
            .or_else(|| value.get("cover"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        play_count: value
            .get("access_num")
            .or_else(|| value.get("play_count"))
            .and_then(value_u64),
        description: value
            .get("desc")
            .or_else(|| value.get("introduction"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned),
        platform: Platform::Qq,
    }
}

pub fn parse_recommend_playlists_response(
    value: &serde_json::Value,
    page: u64,
    limit: u64,
) -> AppResult<RecommendPlaylistPage> {
    validate_catalog_page(page, limit)?;
    if value.get("code").and_then(serde_json::Value::as_i64) != Some(0) {
        return Err(AppError::Platform(
            "QQ recommend playlists request failed".to_owned(),
        ));
    }
    let data = value
        .pointer("/playlist/data")
        .or_else(|| value.get("data"))
        .unwrap_or(value);
    let items = data
        .pointer("/v_playlist")
        .or_else(|| data.pointer("/content/v_item"))
        .and_then(serde_json::Value::as_array)
        .map(|items| items.iter().map(recommend_playlist).collect::<Vec<_>>())
        .unwrap_or_default();
    let total = data
        .get("total")
        .or_else(|| data.get("total_cnt"))
        .and_then(value_u64)
        .unwrap_or(items.len() as u64);
    Ok(RecommendPlaylistPage {
        playlists: items,
        total,
        page,
        limit,
        has_more: page.saturating_mul(limit) < total,
    })
}

pub async fn recommend_playlists(
    sort_id: &str,
    tag_id: &str,
    page: u64,
    limit: u64,
) -> AppResult<RecommendPlaylistPage> {
    let body: serde_json::Value = request_json(build_recommend_playlists_request(
        sort_id, tag_id, page, limit,
    )?)
    .await?;
    parse_recommend_playlists_response(&body, page, limit)
}

pub fn build_singer_search_request(keyword: &str, page: u64, limit: u64) -> AppResult<HttpRequest> {
    if keyword.trim().is_empty() {
        return Err(AppError::InvalidInput(
            "QQ singer search keyword cannot be empty".to_owned(),
        ));
    }
    validate_catalog_page(page, limit)?;
    let body = serde_json::json!({
        "comm": {"ct": "11", "cv": "14090508", "v": "14090508", "tmeAppID": "qqmusic", "phonetype": "EBG-AN10", "devicelevel": "50", "os_ver": "12", "uid": "0", "nettype": "1020"},
        "req": {
            "module": "music.search.SearchCgiService",
            "method": "DoSearchForQQMusicMobile",
            "param": {"search_type": 3, "query": keyword, "page_num": page, "num_per_page": limit, "highlight": 0, "nqc_flag": 0, "multi_zhida": 0, "cat": 2, "grp": 1, "sin": 0, "sem": 0}
        }
    });
    let mut request = HttpRequest::new(HttpMethod::Post, FCG_URL).body_json(&body)?;
    request = request
        .header("user-agent", "QQMusic 14090508(android 12)")
        .header("referer", "https://y.qq.com/");
    Ok(request)
}

pub fn parse_singer_search_response(
    value: &serde_json::Value,
    page: u64,
    limit: u64,
) -> AppResult<QqSingerSearchResult> {
    validate_catalog_page(page, limit)?;
    if value.get("code").and_then(serde_json::Value::as_i64) != Some(0)
        || value
            .pointer("/req/code")
            .and_then(serde_json::Value::as_i64)
            != Some(0)
    {
        return Err(AppError::Platform(
            "QQ singer search request failed".to_owned(),
        ));
    }
    let data = value.pointer("/req/data").unwrap_or(value);
    let singers = data
        .pointer("/body/item_singer")
        .or_else(|| data.pointer("/body/singer"))
        .and_then(serde_json::Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let id = item
                        .get("singer_mid")
                        .or_else(|| item.get("mid"))
                        .map(|value| value_string(value.clone()))
                        .unwrap_or_default();
                    let name = item
                        .get("singer_name")
                        .or_else(|| item.get("name"))
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or_default()
                        .to_owned();
                    if id.is_empty() && name.is_empty() {
                        return None;
                    }
                    Some(QqSinger {
                        id,
                        name,
                        avatar: item
                            .get("singer_pic")
                            .or_else(|| item.get("pic"))
                            .and_then(serde_json::Value::as_str)
                            .map(str::to_owned),
                        song_count: item
                            .get("song_num")
                            .or_else(|| item.get("song_count"))
                            .and_then(value_u64),
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let total = data
        .pointer("/meta/estimate_sum")
        .and_then(value_u64)
        .unwrap_or(singers.len() as u64);
    Ok(QqSingerSearchResult {
        singers,
        total,
        page,
        limit,
    })
}

pub async fn search_singers(
    keyword: &str,
    page: u64,
    limit: u64,
) -> AppResult<QqSingerSearchResult> {
    let body: serde_json::Value =
        request_json(build_singer_search_request(keyword, page, limit)?).await?;
    parse_singer_search_response(&body, page, limit)
}

pub fn parse_singer_detail_response(
    value: &serde_json::Value,
    singermid: &str,
    page: u64,
    limit: u64,
) -> AppResult<QqSingerDetail> {
    validate_catalog_page(page, limit)?;
    if value.get("code").and_then(serde_json::Value::as_i64) != Some(0) {
        return Err(AppError::Platform(
            "QQ singer detail request failed".to_owned(),
        ));
    }
    let data = value
        .pointer("/singer/data")
        .or_else(|| value.get("data"))
        .unwrap_or(value);
    let info = data
        .get("singer_info")
        .or_else(|| data.get("singer"))
        .unwrap_or(data);
    let singer = QqSinger {
        id: info
            .get("singermid")
            .or_else(|| info.get("mid"))
            .map(|value| value_string(value.clone()))
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| singermid.to_owned()),
        name: info
            .get("singername")
            .or_else(|| info.get("name"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        avatar: info
            .get("pic")
            .or_else(|| info.get("singer_pic"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned),
        song_count: info
            .get("songnum")
            .or_else(|| info.get("song_count"))
            .and_then(value_u64),
    };
    let raw_songs = data
        .get("songlist")
        .or_else(|| data.get("list"))
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    let songs = raw_songs
        .into_iter()
        .filter_map(|item| serde_json::from_value::<CatalogSong>(item).ok())
        .filter_map(parse_catalog_song)
        .collect::<Vec<_>>();
    let total = data
        .get("total_song_num")
        .or_else(|| data.get("total"))
        .and_then(value_u64)
        .unwrap_or(songs.len() as u64);
    Ok(QqSingerDetail {
        singer,
        songs,
        total,
        page,
        limit,
    })
}

pub async fn singer_detail(singermid: &str, page: u64, limit: u64) -> AppResult<QqSingerDetail> {
    let body: serde_json::Value =
        request_json(build_singer_detail_request(singermid, page, limit)?).await?;
    parse_singer_detail_response(&body, singermid, page, limit)
}

pub fn parse_album_detail_response(
    value: &serde_json::Value,
    id: &str,
) -> AppResult<Option<AlbumDetail>> {
    if value.get("code").and_then(serde_json::Value::as_i64) != Some(0) {
        return Err(AppError::Platform(
            "QQ album detail request failed".to_owned(),
        ));
    }
    let Some(data) = value.get("data") else {
        return Ok(None);
    };
    let album_mid = data
        .get("mid")
        .and_then(serde_json::Value::as_str)
        .filter(|value| !value.is_empty())
        .unwrap_or(id);
    let raw_songs = data
        .get("list")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    let songs = raw_songs
        .into_iter()
        .filter_map(|item| serde_json::from_value::<CatalogSong>(item).ok())
        .filter_map(parse_catalog_song)
        .collect::<Vec<_>>();
    let cover = format!("https://y.gtimg.cn/music/photo_new/T002R500x500M000{album_mid}.jpg");
    let artist = data
        .get("singername")
        .and_then(serde_json::Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .or_else(|| songs.first().map(|song| song.artist.clone()))
        .unwrap_or_default();
    let detail = AlbumDetail {
        id: album_mid.to_owned(),
        name: data
            .get("name")
            .and_then(serde_json::Value::as_str)
            .filter(|value| !value.is_empty())
            .unwrap_or("未知专辑")
            .to_owned(),
        artist,
        artist_id: data
            .get("singermid")
            .map(|value| value_string(value.clone()))
            .filter(|value| !value.is_empty()),
        cover: Some(cover),
        release_date: data
            .get("a_date")
            .or_else(|| data.get("publictime"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned),
        description: data
            .get("desc")
            .and_then(serde_json::Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned),
        songs,
        platform: Platform::Qq,
    };
    Ok(Some(detail))
}

pub async fn album_detail(id: &str) -> AppResult<Option<AlbumDetail>> {
    let body: serde_json::Value = request_json(build_album_detail_request(id)?).await?;
    parse_album_detail_response(&body, id.trim())
}

fn url_from_vkey_response(value: &serde_json::Value, filename: &str) -> Option<String> {
    let item = value
        .pointer("/req_0/data/midurlinfo/0")
        .or_else(|| value.pointer("/req/data/midurlinfo/0"))
        .or_else(|| value.pointer("/data/midurlinfo/0"))?;
    let purl = item
        .get("purl")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    if !purl.is_empty() {
        return Some(if purl.starts_with("http") {
            purl.to_owned()
        } else {
            format!("https://ws.stream.qqmusic.qq.com/{purl}")
        });
    }
    let vkey = item
        .get("vkey")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    (!vkey.is_empty()).then(|| {
        format!("https://ws.stream.qqmusic.qq.com/{filename}?vkey={vkey}&guid=10000&fromtag=66")
    })
}

pub async fn fetch_url(song: &Song, quality: &AudioQuality) -> AppResult<QqProviderUrl> {
    let (_, extension) = qq_quality_filename(song, quality)?;
    let request = build_url_request(song, quality)?;
    let filename = request
        .body
        .as_deref()
        .and_then(|body| serde_json::from_slice::<serde_json::Value>(body).ok())
        .and_then(|body| {
            body.pointer("/req_0/param/filename/0")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        })
        .ok_or_else(|| AppError::Parse(format!("QQ {extension} URL filename is missing")))?;
    let body: serde_json::Value = request_json(request).await?;
    parse_url_response(&body, &filename)
}

pub fn parse_url_response(body: &serde_json::Value, filename: &str) -> AppResult<QqProviderUrl> {
    if body.get("code").and_then(serde_json::Value::as_i64) != Some(0)
        || body
            .pointer("/req_0/code")
            .and_then(serde_json::Value::as_i64)
            .is_some_and(|code| code != 0)
    {
        return Err(AppError::Platform("QQ song URL request failed".to_owned()));
    }
    let url = url_from_vkey_response(body, filename)
        .ok_or_else(|| AppError::Platform("QQ song URL is unavailable".to_owned()))?;
    Ok(QqProviderUrl { url, quality: None })
}

pub async fn song_detail(songmid: &str) -> AppResult<Option<QqSongDetail>> {
    let response: Wrapper<DetailData> = request_json(build_song_detail_request(songmid)?).await?;
    let module = response.req.or(response.req_0);
    if response.code != 0 || module.as_ref().is_some_and(|item| item.code != 0) {
        return Err(AppError::Platform(
            "QQ song detail request failed".to_owned(),
        ));
    }
    Ok(module
        .and_then(|item| item.data)
        .and_then(|data| data.track_info)
        .map(|track| QqSongDetail {
            id: value_string(track.id),
            mid: if track.mid.is_empty() {
                songmid.to_owned()
            } else {
                track.mid
            },
            title: if track.title.is_empty() {
                track.name
            } else {
                track.title
            },
            album: track.album.map(|album| album.name).unwrap_or_default(),
            artist: join_names(track.singer),
            duration: track.interval,
        })
        .filter(|track| !track.id.is_empty() && track.id.bytes().all(|byte| byte.is_ascii_digit())))
}

pub async fn lyric_payload(
    song_id: &str,
    title: &str,
    album: &str,
    artist: &str,
    duration_sec: u64,
) -> AppResult<Option<QqLyricsPayload>> {
    let response: Wrapper<LyricsData> = request_json(build_lyric_request(
        song_id,
        title,
        album,
        artist,
        duration_sec,
    )?)
    .await?;
    let module = response.req_0.or(response.req);
    if response.code != 0 || module.as_ref().is_some_and(|item| item.code != 0) {
        return Err(AppError::Platform("QQ lyric request failed".to_owned()));
    }
    Ok(module.and_then(|item| item.data).and_then(|data| {
        let lyric = data.lyric.unwrap_or_default();
        if lyric.is_empty() {
            return None;
        }
        Some(QqLyricsPayload {
            lyric,
            trans: data.trans.unwrap_or_default(),
            roma: data.roma.unwrap_or_default(),
        })
    }))
}

pub async fn legacy_lyric(songmid: &str) -> AppResult<Option<QqLyricsPayload>> {
    let response: LegacyLyricsResponse = request_json(build_legacy_lyric_request(songmid)?).await?;
    if response.code != 0 && response.retcode != 0 {
        return Ok(None);
    }
    let lyric = response.lyric.unwrap_or_default();
    if lyric.is_empty() {
        return Ok(None);
    }
    Ok(Some(QqLyricsPayload {
        lyric: decode_base64_text(&lyric),
        trans: response
            .trans
            .map(|value| decode_base64_text(&value))
            .unwrap_or_default(),
        roma: response
            .roma
            .map(|value| decode_base64_text(&value))
            .unwrap_or_default(),
    }))
}

#[derive(Deserialize)]
struct NormalCommentsResponse {
    #[serde(default)]
    code: i64,
    #[serde(default)]
    comment: Option<NormalCommentsData>,
}

#[derive(Deserialize)]
struct NormalCommentsData {
    #[serde(default)]
    commentlist: Vec<NormalComment>,
    #[serde(default)]
    commenttotal: u64,
}

#[derive(Clone, Deserialize)]
struct NormalComment {
    #[serde(default)]
    rootcommentid: serde_json::Value,
    #[serde(default)]
    commentid: serde_json::Value,
    #[serde(default)]
    rootcommentcontent: String,
    #[serde(default)]
    rootcommentnick: String,
    #[serde(default)]
    avatarurl: Option<String>,
    #[serde(default)]
    encrypt_rootcommentuin: Option<String>,
    #[serde(default)]
    praisenum: Option<u64>,
    #[serde(default)]
    time: serde_json::Value,
    #[serde(default)]
    middlecommentcontent: Vec<NormalReply>,
}

#[derive(Clone, Deserialize)]
struct NormalReply {
    #[serde(default)]
    subcommentid: serde_json::Value,
    #[serde(default)]
    subcommentcontent: String,
    #[serde(default)]
    replynick: String,
    #[serde(default)]
    avatarurl: Option<String>,
    #[serde(default)]
    encrypt_replyuin: Option<String>,
    #[serde(default)]
    praisenum: Option<u64>,
}

#[derive(Deserialize)]
struct HotCommentsResponse {
    #[serde(default)]
    code: i64,
    #[serde(default)]
    req: Option<HotCommentsModule>,
}

#[derive(Deserialize)]
struct HotCommentsModule {
    #[serde(default)]
    code: i64,
    #[serde(default)]
    data: Option<HotCommentsData>,
}

#[derive(Deserialize)]
struct HotCommentsData {
    #[serde(default, rename = "CommentList")]
    comment_list: Option<HotCommentsList>,
}

#[derive(Deserialize)]
struct HotCommentsList {
    #[serde(default, rename = "Comments")]
    comments: Vec<HotComment>,
    #[serde(default, rename = "Total")]
    total: u64,
}

#[derive(Deserialize)]
struct HotComment {
    #[serde(default, rename = "SeqNo")]
    seq_no: serde_json::Value,
    #[serde(default, rename = "CmId")]
    cm_id: serde_json::Value,
    #[serde(default, rename = "Content")]
    content: String,
    #[serde(default, rename = "PubTime")]
    pub_time: serde_json::Value,
    #[serde(default, rename = "Nick")]
    nick: String,
    #[serde(default, rename = "Pic")]
    pic: Option<String>,
    #[serde(default, rename = "Avatar")]
    avatar: Option<String>,
    #[serde(default, rename = "Location")]
    location: Option<String>,
    #[serde(default, rename = "EncryptUin")]
    encrypt_uin: Option<String>,
    #[serde(default, rename = "PraiseNum")]
    praise_num: Option<u64>,
    #[serde(default, rename = "SubComments")]
    sub_comments: Vec<HotComment>,
}

pub async fn comments(song_id: &str, page: u64, limit: u64) -> AppResult<SongCommentPage> {
    let response: NormalCommentsResponse =
        request_json(build_comments_request(song_id, page, limit)?).await?;
    if response.code != 0 {
        return Err(AppError::Platform("QQ comments request failed".to_owned()));
    }
    let data = response.comment.unwrap_or(NormalCommentsData {
        commentlist: Vec::new(),
        commenttotal: 0,
    });
    Ok(SongCommentPage {
        source: LxSourcePlatform::Tx,
        comments: data.commentlist.into_iter().map(normal_comment).collect(),
        total: data.commenttotal,
        page,
        limit,
        max_page: page_count(data.commenttotal, limit),
    })
}

pub async fn hot_comments(song_id: &str, page: u64, limit: u64) -> AppResult<SongCommentPage> {
    let response: HotCommentsResponse =
        request_json(build_hot_comments_request(song_id, page, limit)?).await?;
    let module = response
        .req
        .ok_or_else(|| AppError::Platform("QQ hot comments response is missing req".to_owned()))?;
    if response.code != 0 || module.code != 0 {
        return Err(AppError::Platform(
            "QQ hot comments request failed".to_owned(),
        ));
    }
    let list = module
        .data
        .and_then(|data| data.comment_list)
        .unwrap_or(HotCommentsList {
            comments: Vec::new(),
            total: 0,
        });
    Ok(SongCommentPage {
        source: LxSourcePlatform::Tx,
        comments: list.comments.into_iter().map(hot_comment).collect(),
        total: list.total,
        page,
        limit,
        max_page: page_count(list.total, limit),
    })
}

fn value_string(value: serde_json::Value) -> String {
    value
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| value.to_string().trim_matches('"').to_owned())
}

fn join_names(names: Vec<NameValue>) -> String {
    names
        .into_iter()
        .map(|item| item.name)
        .filter(|name| !name.is_empty())
        .collect::<Vec<_>>()
        .join("/")
}

fn page_count(total: u64, limit: u64) -> u64 {
    total.div_ceil(limit).max(1)
}

fn decode_base64_text(value: &str) -> String {
    use base64::Engine;
    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(value) else {
        return String::new();
    };
    String::from_utf8_lossy(&bytes).into_owned()
}

fn normal_comment(item: NormalComment) -> SongComment {
    let id = format!(
        "{}_{}",
        value_string(item.rootcommentid.clone()),
        value_string(item.commentid.clone())
    );
    let root_id = value_string(item.rootcommentid.clone());
    let comment_id = value_string(item.commentid.clone());
    let is_root = root_id == comment_id;
    let mut replies = item.middlecommentcontent;
    let mut avatar = item.avatarurl;
    let mut liked_count = item.praisenum;
    if !replies.is_empty() {
        replies[0].avatarurl = avatar.take();
        replies[0].praisenum = liked_count.take();
        replies.reverse();
    }
    SongComment {
        id,
        root_id: Some(value_string(item.rootcommentid)),
        text: replace_emoji(&item.rootcommentcontent).replace("\\n", "\n"),
        time: is_root.then(|| unix_time_millis(&item.time)).flatten(),
        time_str: is_root
            .then(|| unix_time_millis(&item.time))
            .flatten()
            .and_then(relative_time),
        location: None,
        images: None,
        liked_count,
        liked: None,
        reply_num: None,
        user: SongCommentUser {
            id: item.encrypt_rootcommentuin,
            name: item
                .rootcommentnick
                .strip_prefix('@')
                .unwrap_or(&item.rootcommentnick)
                .to_owned(),
            avatar,
        },
        reply: Some(
            replies
                .into_iter()
                .map(|reply| normal_reply(reply, &root_id, &comment_id, &item.time))
                .collect(),
        ),
    }
}

fn normal_reply(
    item: NormalReply,
    root_id: &str,
    comment_id: &str,
    comment_time: &serde_json::Value,
) -> SongComment {
    let subcomment_id = value_string(item.subcommentid);
    let time = (subcomment_id == comment_id)
        .then(|| unix_time_millis(comment_time))
        .flatten();
    SongComment {
        id: format!("sub_{root_id}_{subcomment_id}"),
        root_id: None,
        text: replace_emoji(&item.subcommentcontent).replace("\\n", "\n"),
        time,
        time_str: time.and_then(relative_time),
        location: None,
        images: None,
        liked_count: item.praisenum,
        liked: None,
        reply_num: None,
        user: SongCommentUser {
            id: item.encrypt_replyuin,
            name: item
                .replynick
                .strip_prefix('@')
                .unwrap_or(&item.replynick)
                .to_owned(),
            avatar: item.avatarurl,
        },
        reply: None,
    }
}

fn hot_comment(item: HotComment) -> SongComment {
    let root_id = value_string(item.seq_no.clone());
    let id = format!("{}_{}", root_id, value_string(item.cm_id.clone()));
    let time = unix_time_millis(&item.pub_time);
    SongComment {
        id,
        root_id: Some(root_id),
        text: replace_emoji(&item.content).replace("\\n", "\n"),
        time,
        time_str: time.and_then(relative_time),
        location: item.location.filter(|value| !value.is_empty()),
        images: item
            .pic
            .filter(|value| !value.is_empty())
            .map(|value| vec![value]),
        liked_count: item.praise_num,
        liked: None,
        reply_num: None,
        user: SongCommentUser {
            id: item.encrypt_uin,
            name: item.nick,
            avatar: item.avatar,
        },
        reply: Some(item.sub_comments.into_iter().map(hot_comment).collect()),
    }
}

fn unix_time_millis(value: &serde_json::Value) -> Option<f64> {
    let number = value
        .as_f64()
        .or_else(|| value.as_str()?.parse::<f64>().ok())?;
    if number < 1_000_000_000.0 {
        return None;
    }
    Some(if number >= 1_000_000_000_000.0 {
        number
    } else {
        number * 1_000.0
    })
}

fn relative_time(time: f64) -> Option<String> {
    if time <= 0.0 {
        return None;
    }
    let now = chrono::Utc::now().timestamp_millis() as f64;
    let seconds = ((now - time) / 1_000.0).trunc() as i64;
    if seconds < 60 {
        return Some(format!("{}秒前", seconds.max(0)));
    }
    if seconds < 3_600 {
        return Some(format!("{}分钟前", seconds / 60));
    }
    if seconds < 86_400 {
        return Some(format!("{}小时前", seconds / 3_600));
    }
    {
        use chrono::TimeZone;
        chrono::Local
            .timestamp_millis_opt(time as i64)
            .single()
            .map(|value| value.format("%Y-%m-%d").to_string())
    }
}

fn replace_emoji(value: &str) -> String {
    const EMOJIS: &[(&str, &str)] = &[
        ("e400846", "😘"),
        ("e400874", "😴"),
        ("e400825", "😃"),
        ("e400847", "😙"),
        ("e400835", "😍"),
        ("e400873", "😳"),
        ("e400836", "😎"),
        ("e400867", "😭"),
        ("e400832", "😊"),
        ("e400837", "😏"),
        ("e400875", "😫"),
        ("e400831", "😉"),
        ("e400855", "😡"),
        ("e400823", "😄"),
        ("e400862", "😨"),
        ("e400844", "😖"),
        ("e400841", "😓"),
        ("e400830", "😈"),
        ("e400828", "😆"),
        ("e400833", "😋"),
        ("e400822", "😀"),
        ("e400843", "😕"),
        ("e400829", "😇"),
        ("e400824", "😂"),
        ("e400834", "😌"),
        ("e400877", "😷"),
        ("e400132", "🍉"),
        ("e400181", "🍺"),
        ("e401067", "☕️"),
        ("e400186", "🥧"),
        ("e400343", "🐷"),
        ("e400116", "🌹"),
        ("e400126", "🍃"),
        ("e400613", "💋"),
        ("e401236", "❤️"),
        ("e400622", "💔"),
        ("e400637", "💣"),
        ("e400643", "💩"),
        ("e400773", "🔪"),
        ("e400102", "🌛"),
        ("e401328", "🌞"),
        ("e400420", "👏"),
        ("e400914", "🙌"),
        ("e400408", "👍"),
        ("e400414", "👎"),
        ("e401121", "✋"),
        ("e400396", "👋"),
        ("e400384", "👉"),
        ("e401115", "✊"),
        ("e400402", "👌"),
        ("e400905", "🙈"),
        ("e400906", "🙉"),
        ("e400907", "🙊"),
        ("e400562", "👻"),
        ("e400932", "🙏"),
        ("e400644", "💪"),
        ("e400611", "💉"),
        ("e400185", "🎁"),
        ("e400655", "💰"),
        ("e400325", "🐥"),
        ("e400612", "💊"),
        ("e400198", "🎉"),
        ("e401685", "⚡️"),
        ("e400631", "💝"),
        ("e400768", "🔥"),
        ("e400432", "👑"),
    ];
    let mut output = String::new();
    let mut rest = value;
    while let Some(start) = rest.find("[em]e") {
        output.push_str(&rest[..start]);
        let Some(end_offset) = rest[start..].find("[/em]") else {
            output.push_str(rest);
            rest = "";
            break;
        };
        let end = start + end_offset + 5;
        let code = &rest[start + 4..start + end_offset];
        if let Some((_, emoji)) = EMOJIS.iter().find(|(key, _)| *key == code) {
            output.push_str(emoji);
        }
        rest = &rest[end..];
    }
    if !rest.is_empty() {
        output.push_str(rest);
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lyric_request_encodes_metadata_and_exact_flags() {
        let request = build_lyric_request("123", "Song", "Album", "Artist", 211).unwrap();
        let body = String::from_utf8(request.body.unwrap()).unwrap();
        assert!(body.contains("\"songID\":123"));
        assert!(body.contains("\"songName\":\"U29uZw==\""));
        assert!(body.contains("\"qrc\":1"));
        assert!(body.contains("\"interval\":211"));
    }

    #[test]
    fn comment_requests_use_zero_based_page_numbers() {
        let request = build_comments_request("123", 2, 20).unwrap();
        let body = String::from_utf8(request.body.unwrap()).unwrap();
        assert!(body.contains("pagenum=1"));
        let request = build_hot_comments_request("123", 2, 20).unwrap();
        let body = String::from_utf8(request.body.unwrap()).unwrap();
        assert!(body.contains("\"PageNum\":1"));
    }

    #[test]
    fn normal_comment_mapping_preserves_replies_and_emojis() {
        let comment: NormalComment = serde_json::from_value(serde_json::json!({
            "rootcommentid": "1", "commentid": "1", "rootcommentcontent": "hi [em]e400824[/em]\\nthere",
            "rootcommentnick": "@Alice", "time": 1700000000, "praisenum": 2,
            "middlecommentcontent": [{"subcommentid":"2", "subcommentcontent":"reply", "replynick":"@Bob"}]
        })).unwrap();
        let mapped = normal_comment(comment);
        assert_eq!(mapped.user.name, "Alice");
        assert_eq!(mapped.text, "hi 😂\nthere");
        assert_eq!(mapped.reply.unwrap()[0].user.name, "Bob");
        assert_eq!(mapped.liked_count, None);
    }

    #[test]
    fn playlist_search_fixture_maps_summary_and_total() {
        let body = serde_json::json!({
            "code": 0,
            "data": {
                "sum": 7,
                "list": [{
                    "dissid": 42,
                    "dissname": "精选歌单",
                    "creator": {"name": "Alice"},
                    "imgurl": "https://example.test/cover.jpg",
                    "song_count": 12,
                    "listennum": 345
                }]
            }
        });
        let result = parse_playlist_search_response(&body, 2, 20).unwrap();
        assert_eq!(result.total, 7);
        assert_eq!(result.page, 2);
        assert_eq!(result.playlists[0].id, "42");
        assert_eq!(result.playlists[0].creator.as_deref(), Some("Alice"));
    }

    #[test]
    fn playlist_detail_fixture_maps_song_page_and_metadata() {
        let body = serde_json::json!({
            "code": 0,
            "cdlist": [{
                "dissname": "Mix",
                "desc": "说明",
                "logo": "https://example.test/mix.jpg",
                "nickname": "Alice",
                "visitnum": 19,
                "songlist": [{
                    "id": 9,
                    "mid": "mid9",
                    "title": "Song",
                    "interval": 215,
                    "singer": [{"mid": "a", "name": "Artist"}],
                    "album": {"mid": "alb", "name": "Album"},
                    "file": {"media_mid": "media9", "size_320mp3": 1234}
                }]
            }]
        });
        let result = parse_playlist_detail_page_response(&body, "42", 1, 20).unwrap();
        assert_eq!(result.total, 1);
        assert_eq!(result.info.as_ref().unwrap().name, "Mix");
        assert_eq!(result.songs[0].id, "9");
        assert_eq!(
            result.songs[0].lx.as_ref().unwrap().songmid.as_deref(),
            Some("mid9")
        );
    }

    #[test]
    fn toplist_fixture_excludes_mv_and_maps_song_total() {
        let boards = serde_json::json!({
            "code": 0,
            "data": {"topList": [
                {"id": 4, "topTitle": "巅峰榜·流行指数"},
                {"id": 201, "topTitle": "MV榜"}
            ]}
        });
        let lists = parse_toplists_response(&boards).unwrap();
        assert_eq!(lists.len(), 1);
        assert_eq!(lists[0].name, "流行指数榜");
        let detail = serde_json::json!({
            "code": 0,
            "toplist": {"data": {"totalSongNum": 1, "songInfoList": [{
                "id": 8, "mid": "m8", "title": "Song", "interval": 180,
                "singer": [{"name": "Artist"}], "album": {"mid": "a8", "name": "Album"}
            }]}}
        });
        let page = parse_toplist_page_response(&detail, "4", 1, 20).unwrap();
        assert_eq!(page.total, 1);
        assert_eq!(page.songs[0].name, "Song");
    }

    #[test]
    fn request_builders_preserve_public_pagination_and_quality() {
        let search = build_playlist_search_request("hello world", 3, 12).unwrap();
        let url = search.final_url().unwrap();
        assert!(url.contains("page_no=2"));
        assert!(url.contains("num_per_page=12"));
        let song = Song {
            id: "song".to_owned(),
            name: "Song".to_owned(),
            artist: "Artist".to_owned(),
            artists: None,
            album: "Album".to_owned(),
            album_id: None,
            duration: 1.0,
            cover: None,
            url: None,
            lrc: None,
            platform: SongPlatform::Qq,
            quality: None,
            lx: Some(LxSongMeta {
                source: LxSourcePlatform::Tx,
                songmid: Some("mid".to_owned()),
                song_id: None,
                album_id: None,
                album_mid: None,
                str_media_mid: Some("media".to_owned()),
                hash: None,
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
        };
        let request = build_url_request(&song, &AudioQuality::K320).unwrap();
        let body = String::from_utf8(request.body.unwrap()).unwrap();
        assert!(body.contains("M800media.mp3"));
        assert!(body.contains("\"songmid\":[\"mid\"]"));
    }

    #[test]
    fn url_vkey_fixture_maps_purl_and_missing_url() {
        let body = serde_json::json!({
            "code": 0,
            "req_0": {"data": {"midurlinfo": [{"purl": "M800media.mp3?key=ok"}]}}
        });
        assert_eq!(
            url_from_vkey_response(&body, "M800media.mp3").as_deref(),
            Some("https://ws.stream.qqmusic.qq.com/M800media.mp3?key=ok")
        );
        assert!(url_from_vkey_response(&serde_json::json!({"code": 0}), "file.mp3").is_none());

        let parsed = parse_url_response(&body, "M800media.mp3").unwrap();
        assert_eq!(parsed.quality, None);
        assert_eq!(
            parsed.url,
            "https://ws.stream.qqmusic.qq.com/M800media.mp3?key=ok"
        );
        assert!(matches!(
            parse_url_response(&serde_json::json!({"code": 1}), "file.mp3"),
            Err(AppError::Platform(_))
        ));
    }

    #[test]
    fn invalid_catalog_inputs_are_rejected_at_boundary() {
        assert!(build_playlist_search_request("", 1, 20).is_err());
        assert!(build_playlist_detail_request("abc").is_err());
        assert!(build_toplist_request("tx__4", "2025_1", 0).is_err());
        assert!(build_singer_detail_request("", 1, 20).is_err());
    }
}
