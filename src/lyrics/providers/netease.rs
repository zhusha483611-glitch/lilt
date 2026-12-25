use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::lyrics::parse::{LyricsResult, parse_yrc};
use crate::model::lyrics_comments::{SongComment, SongCommentPage, SongCommentUser};
use crate::model::song::LxSourcePlatform;
use crate::music_api::http::{HttpRequest, request};
use crate::netease::crypto::{eapi_decrypt, eapi_encrypt};

const PATH: &str = "/eapi/song/lyric/v1";
const API_PATH: &str = "/api/song/lyric/v1";
const HOST: &str = "https://interface.music.163.com";
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; WOW64) AppleWebKit/537.36 (KHTML, like Gecko) Safari/537.36 Chrome/91.0.4472.164 NeteaseMusicDesktop/3.1.3.203419";
const APP_VER: &str = "3.1.3.203419";
const OS_VER: &str = "Microsoft-Windows-10--build-19045-64bit";
const COMMENTS_URL: &str = "https://music.163.com/api/v1/resource/comments";

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NeteaseLyricSession {
    pub client_sign: String,
    pub device_id: String,
    pub request_id: String,
    pub cookie: String,
}

#[derive(Serialize)]
struct EapiHeader<'a> {
    client_sign: &'a str,
    osver: &'static str,
    device_id: &'a str,
    os: &'static str,
    appver: &'static str,
    request_id: &'a str,
}

#[derive(Serialize)]
struct LyricParams {
    id: u64,
    lv: &'static str,
    tv: &'static str,
    rv: &'static str,
    yv: &'static str,
    header: String,
    e_r: bool,
}

#[derive(Deserialize)]
struct LyricResponse {
    code: i64,
    #[serde(default)]
    yrc: Option<LyricBody>,
    #[serde(default)]
    lrc: Option<LyricBody>,
    #[serde(default)]
    tlyric: Option<LyricBody>,
    #[serde(default)]
    romalrc: Option<LyricBody>,
}

#[derive(Deserialize)]
struct LyricBody {
    #[serde(default)]
    lyric: String,
}

pub fn build_lyric_request(song_id: &str, session: &NeteaseLyricSession) -> AppResult<HttpRequest> {
    if song_id.is_empty() || !song_id.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(AppError::InvalidInput(
            "Netease song ID must be numeric".to_owned(),
        ));
    }
    let id = song_id
        .parse::<u64>()
        .map_err(|error| AppError::InvalidInput(error.to_string()))?;
    let header = EapiHeader {
        client_sign: &session.client_sign,
        osver: OS_VER,
        device_id: &session.device_id,
        os: "pc",
        appver: APP_VER,
        request_id: &session.request_id,
    };
    let params = LyricParams {
        id,
        lv: "-1",
        tv: "-1",
        rv: "-1",
        yv: "-1",
        header: serde_json::to_string(&header)
            .map_err(|error| AppError::Parse(error.to_string()))?,
        e_r: true,
    };
    let params =
        serde_json::to_string(&params).map_err(|error| AppError::Parse(error.to_string()))?;
    let body = format!("params={}", eapi_encrypt(API_PATH, &params));
    let request = HttpRequest::new(
        crate::music_api::http::HttpMethod::Post,
        format!("{HOST}{PATH}"),
    )
    .header("content-type", "application/x-www-form-urlencoded")
    .header("user-agent", USER_AGENT)
    .header("referer", "https://music.163.com/")
    .header("accept", "*/*")
    .header("host", "interface.music.163.com")
    .body(body.into_bytes());
    Ok(request.header("cookie", &session.cookie))
}

pub async fn fetch_lyrics(
    song_id: &str,
    session: &NeteaseLyricSession,
) -> AppResult<Option<LyricsResult>> {
    let response = request(build_lyric_request(song_id, session)?).await?;
    if response.body.is_empty() {
        return Ok(None);
    }
    let decoded = eapi_decrypt(&response.body).map_err(AppError::Parse)?;
    let response: LyricResponse = serde_json::from_str(&decoded)
        .map_err(|error| AppError::Parse(format!("Invalid Netease lyric response: {error}")))?;
    parse_response(response)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NeteaseCommentRequest {
    pub song_id: String,
    pub page: u64,
    pub limit: u64,
    pub hot: bool,
}

impl NeteaseCommentRequest {
    pub fn new(song_id: &str, page: u64, limit: u64, hot: bool) -> AppResult<Self> {
        if song_id.trim().is_empty() || !song_id.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(AppError::InvalidInput(
                "Netease comment song ID must be numeric".to_owned(),
            ));
        }
        if page == 0 || limit == 0 {
            return Err(AppError::InvalidInput(
                "Netease comment page and limit must be positive".to_owned(),
            ));
        }
        Ok(Self {
            song_id: song_id.to_owned(),
            page,
            limit,
            hot,
        })
    }
}

pub fn build_comments_request(
    song_id: &str,
    page: u64,
    limit: u64,
    hot: bool,
) -> AppResult<HttpRequest> {
    let request = NeteaseCommentRequest::new(song_id, page.max(1), limit.max(1), hot)?;
    let resource = format!("R_SO_4_{}", request.song_id);
    let endpoint = if request.hot {
        format!("{COMMENTS_URL}/{resource}/hot")
    } else {
        format!("{COMMENTS_URL}/{resource}")
    };
    Ok(HttpRequest::get(endpoint)
        .query("limit", request.limit.to_string())
        .query(
            "offset",
            request
                .limit
                .saturating_mul(request.page.saturating_sub(1))
                .to_string(),
        )
        .header("referer", "https://music.163.com/")
        .header("user-agent", USER_AGENT))
}

#[derive(Deserialize, Default)]
struct CommentResponse {
    #[serde(default)]
    code: i64,
    #[serde(default, rename = "totalCount")]
    total: u64,
    #[serde(default)]
    comments: Vec<CommentItem>,
    #[serde(default, rename = "hotComments")]
    hot_comments: Vec<CommentItem>,
}

#[derive(Deserialize, Default)]
struct CommentItem {
    #[serde(default, rename = "commentId")]
    id: serde_json::Value,
    #[serde(default)]
    content: String,
    #[serde(default)]
    time: Option<f64>,
    #[serde(default)]
    liked_count: Option<u64>,
    #[serde(default)]
    user: Option<CommentUser>,
    #[serde(default, rename = "ipLocation")]
    ip_location: Option<IpLocation>,
    #[serde(default, rename = "beReplied")]
    replies: Vec<CommentItem>,
}

#[derive(Deserialize, Default)]
struct CommentUser {
    #[serde(default, rename = "userId")]
    id: serde_json::Value,
    #[serde(default)]
    nickname: String,
    #[serde(default, rename = "avatarUrl")]
    avatar: Option<String>,
}

#[derive(Deserialize, Default)]
struct IpLocation {
    #[serde(default)]
    location: Option<String>,
}

fn value_string(value: &serde_json::Value) -> String {
    value
        .as_str()
        .map(str::to_owned)
        .or_else(|| value.as_i64().map(|number| number.to_string()))
        .or_else(|| value.as_u64().map(|number| number.to_string()))
        .unwrap_or_default()
}

fn map_comment(item: CommentItem) -> SongComment {
    let user = item.user.unwrap_or_default();
    SongComment {
        id: value_string(&item.id),
        root_id: None,
        text: item.content,
        time: item.time,
        time_str: None,
        location: item.ip_location.and_then(|location| location.location),
        images: None,
        liked_count: item.liked_count,
        liked: None,
        reply_num: (!item.replies.is_empty()).then_some(item.replies.len() as u64),
        user: SongCommentUser {
            id: Some(value_string(&user.id)),
            name: user.nickname,
            avatar: user.avatar,
        },
        reply: (!item.replies.is_empty())
            .then(|| item.replies.into_iter().map(map_comment).collect()),
    }
}

pub fn parse_comments_fixture(
    body: &[u8],
    page: u64,
    limit: u64,
    hot: bool,
) -> AppResult<SongCommentPage> {
    let response: CommentResponse =
        serde_json::from_slice(body).map_err(|error| AppError::Parse(error.to_string()))?;
    if response.code != 200 {
        return Err(AppError::Network(format!(
            "Netease comments request failed with code {}",
            response.code
        )));
    }
    let comments = if hot {
        response.hot_comments
    } else {
        response.comments
    }
    .into_iter()
    .map(map_comment)
    .collect::<Vec<_>>();
    Ok(SongCommentPage {
        source: LxSourcePlatform::Wy,
        comments,
        total: response.total,
        page,
        limit,
        max_page: (response.total / limit.max(1)).max(1)
            + u64::from(!response.total.is_multiple_of(limit.max(1))),
    })
}

pub async fn fetch_comments(
    song_id: &str,
    page: u64,
    limit: u64,
    hot: bool,
) -> AppResult<SongCommentPage> {
    let response = request(build_comments_request(song_id, page, limit, hot)?).await?;
    parse_comments_fixture(&response.body, page.max(1), limit.max(1), hot)
}

fn parse_response(response: LyricResponse) -> AppResult<Option<LyricsResult>> {
    if response.code != 200 {
        return Ok(parse_yrc(None, None, None, None));
    }
    Ok(parse_yrc(
        response.yrc.as_ref().map(|lyric| lyric.lyric.as_str()),
        response.lrc.as_ref().map(|lyric| lyric.lyric.as_str()),
        response.tlyric.as_ref().map(|lyric| lyric.lyric.as_str()),
        response.romalrc.as_ref().map(|lyric| lyric.lyric.as_str()),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_legacy_lyric_request_with_eapi_payload() {
        let session = NeteaseLyricSession {
            client_sign: "AA:BB:CC:DD:EE:FF@@@ABCDEFGH@@@@@@0123456789abcdef".to_owned(),
            device_id: "0123456789abcdef0123456789abcdef".to_owned(),
            request_id: "1700000000000".to_owned(),
            cookie: "MUSIC_U=token".to_owned(),
        };
        let request = build_lyric_request("123", &session).unwrap();
        assert_eq!(
            request.url,
            "https://interface.music.163.com/eapi/song/lyric/v1"
        );
        assert_eq!(request.method, crate::music_api::http::HttpMethod::Post);
        assert!(
            request
                .headers
                .contains(&("user-agent".to_owned(), USER_AGENT.to_owned()))
        );
        assert!(
            request
                .headers
                .contains(&("referer".to_owned(), "https://music.163.com/".to_owned()))
        );
        assert!(
            request
                .headers
                .contains(&("accept".to_owned(), "*/*".to_owned()))
        );
        assert!(
            request
                .headers
                .contains(&("host".to_owned(), "interface.music.163.com".to_owned()))
        );
        assert!(request.headers.contains(&(
            "content-type".to_owned(),
            "application/x-www-form-urlencoded".to_owned()
        )));
        assert_eq!(
            request
                .headers
                .iter()
                .find(|(key, _)| key == "cookie")
                .unwrap()
                .1,
            "MUSIC_U=token"
        );
        let body = String::from_utf8(request.body.unwrap()).unwrap();
        assert_eq!(
            body,
            "params=04AE33D34A93FE3EC22DA8FA305D290AB337D0FE5F36D211DE0D338CC6AA89D0CA36D94804D588F9D99532AC4AA399D2C26C83B1F4711812CA8DB00A38BC0FFFE9C4441581CD36D1B8E708A1D73C776F7389BF0CC9B088C1C30A57349D64FAA6AE01C591560E0F7506729EEF2980E68A1E63849680D83C4196CB2279B0CC37DFB5DA90BA673E5B435825D3D399B2FDB812AD99C476F307B9AFA42686D88FA74F0A984389707344D87267C089456DD1693DD6C78BB2A5D38006807150E860E27C0314D7C8BF3BABE7FBB2A634C8641FBA4C3CD2FBD30A5B13BB513487633265FED8D075D1035F0619BA0B6CD9CFC9372A757DE45ED8F752AE48E974FFC0CEE83C0E8D7CF82AB3894837B07E50ADE00E95DA6346D00362771113455A98A163207C307B868D369D9EF2A5631DBC60E2B76ED3512F68EEE79BE472095115F05FC9816D50BFE7B39C1701F5C95AFAE71A0E5B591067AFEAE55D8BC349424B6CAF6B455E64657D53F384B123A3F596B6B05B67FCF8ECFDB74FB564B9A915FFED646A2218B0637FACB9E4878E823707CC9E877FEF2217DB1EEDB6B6FAFC7FD09A358F66"
        );
    }

    #[test]
    fn rejects_non_numeric_song_ids_at_provider_boundary() {
        assert!(matches!(
            build_lyric_request(
                "12x",
                &NeteaseLyricSession {
                    client_sign: String::new(),
                    device_id: String::new(),
                    request_id: String::new(),
                    cookie: String::new(),
                }
            ),
            Err(AppError::InvalidInput(_))
        ));
    }

    #[test]
    fn maps_yrc_lrc_translation_and_romanization_from_response_fixture() {
        let fixture = r#"{
            "code": 200,
            "yrc": {"lyric": "[1000,2000](0,1000,0)Hello(1000,1000,0) world"},
            "lrc": {"lyric": "[00:01.00]Hello world"},
            "tlyric": {"lyric": "[00:01.00]你好"},
            "romalrc": {"lyric": "[00:01.00]ni hao"}
        }"#;
        let parsed: LyricResponse = serde_json::from_str(fixture).unwrap();
        let lyrics = parse_response(parsed).unwrap().unwrap();
        assert_eq!(lyrics.original.len(), 1);
        assert!(lyrics.is_word_by_word);
        assert_eq!(lyrics.translated.as_ref().unwrap()[0].words[0].text, "你好");
        assert_eq!(
            lyrics.romanization.as_ref().unwrap()[0].words[0].text,
            "ni hao"
        );
    }

    #[test]
    fn api_business_error_returns_no_lyrics() {
        let parsed: LyricResponse = serde_json::from_str(r#"{"code":301}"#).unwrap();
        assert!(parse_response(parsed).unwrap().is_none());
    }

    #[test]
    fn comment_request_preserves_resource_and_pagination() {
        let request = build_comments_request("123", 2, 20, false).unwrap();
        assert!(request.url.ends_with("/R_SO_4_123"));
        assert!(
            request
                .query
                .contains(&("limit".to_owned(), "20".to_owned()))
        );
        assert!(
            request
                .query
                .contains(&("offset".to_owned(), "20".to_owned()))
        );
        let hot = build_comments_request("123", 1, 10, true).unwrap();
        assert!(hot.url.ends_with("/R_SO_4_123/hot"));
    }

    #[test]
    fn comment_fixture_maps_user_reply_and_failure() {
        let body = br#"{"code":200,"totalCount":2,"comments":[{"commentId":1,"content":"hi","time":1700000000000,"likedCount":3,"user":{"userId":7,"nickname":"u"},"beReplied":[{"commentId":2,"content":"reply","user":{"userId":8,"nickname":"v"}}]}]}"#;
        let page = parse_comments_fixture(body, 1, 20, false).unwrap();
        assert_eq!(page.total, 2);
        assert_eq!(page.comments[0].user.name, "u");
        assert_eq!(page.comments[0].reply.as_ref().unwrap()[0].text, "reply");
        assert!(matches!(
            parse_comments_fixture(br#"{"code":500}"#, 1, 20, false),
            Err(AppError::Network(_))
        ));
    }
}
