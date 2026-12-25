//! Kuwo HTTP API and response mapping.
//!
//! The request shapes intentionally mirror the LX Music Kuwo provider.  Public
//! `build_*_request` helpers keep the wire contract testable without a network.

use percent_encoding::percent_decode_str;
use serde::Deserialize;

use crate::error::{AppError, AppResult};
use crate::model::catalog::{
    Album, AlbumDetail, PaginatedSongsResult, PlaylistDetail, PlaylistSummary, PlaylistTagGroup,
    PlaylistTagInfo, PlaylistTagItem, RecommendPlaylist, RecommendPlaylistPage, Toplist,
};
use crate::model::lyrics_comments::{SongComment, SongCommentPage, SongCommentUser};
use crate::model::song::{
    AudioQuality, LxQualityDetails, LxSongMeta, LxSongQualityMeta, LxSourcePlatform, Platform,
    Song, SongPlatform,
};
use crate::music_api::http::{HttpRequest, request};

const SEARCH_URL: &str = "http://search.kuwo.cn/r.s";
const DETAIL_URL: &str = "http://www.kuwo.cn/api/www/music/musicInfo";
const COMMENT_URL: &str = "http://ncomment.kuwo.cn/com.s";
const URL_ENDPOINT: &str = "https://antiserver.kuwo.cn/anti.s";
const PLAYLIST_ENDPOINT: &str = "http://nplserver.kuwo.cn/pl.svc";
const PLAYLIST_RECOMMEND_ENDPOINT: &str =
    "http://wapi.kuwo.cn/api/pc/classify/playlist/getRcmPlayList";
const PLAYLIST_TAG_ENDPOINT: &str = "http://wapi.kuwo.cn/api/pc/classify/playlist/getTagPlayList";
const PLAYLIST_TAGS_ENDPOINT: &str = "http://wapi.kuwo.cn/api/pc/classify/playlist/getTagList";
const PLAYLIST_HOT_TAGS_ENDPOINT: &str =
    "http://wapi.kuwo.cn/api/pc/classify/playlist/getRcmTagList";
const TOPLIST_ENDPOINT: &str = "http://kbangserver.kuwo.cn/ksong.s";
const USER_AGENT: &str = "Dalvik/2.1.0 (Linux; U; Android 9;)";

#[derive(Clone, Debug, PartialEq)]
pub struct KuwoSearchResult {
    pub list: Vec<Song>,
    pub total: u64,
    pub page: u64,
    pub limit: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KuwoSongDetails {
    pub song: Song,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KuwoSinger {
    pub id: String,
    pub name: String,
    pub avatar: Option<String>,
    pub song_count: Option<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KuwoSingerSearchResult {
    pub list: Vec<KuwoSinger>,
    pub total: u64,
    pub page: u64,
    pub limit: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KuwoPlaylistSearchResult {
    pub list: Vec<PlaylistSummary>,
    pub total: u64,
    pub page: u64,
    pub limit: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KuwoAlbumSearchResult {
    pub list: Vec<Album>,
    pub total: u64,
    pub page: u64,
    pub limit: u64,
}

#[derive(Deserialize)]
struct SearchResponse {
    #[serde(rename = "TOTAL", default)]
    total: serde_json::Value,
    #[serde(rename = "abslist", default)]
    songs: Vec<SearchSong>,
}

#[derive(Deserialize, Default)]
struct SearchSong {
    #[serde(rename = "MUSICRID", default)]
    music_rid: String,
    #[serde(rename = "SONGNAME", default)]
    name: String,
    #[serde(rename = "ARTIST", default)]
    artist: String,
    #[serde(rename = "ALBUM", default)]
    album: String,
    #[serde(rename = "ALBUMID", default)]
    album_id: String,
    #[serde(rename = "DURATION", default)]
    duration: String,
    #[serde(rename = "web_albumpic_short", default)]
    cover: String,
    #[serde(rename = "web_artistpic_short", default)]
    artist_cover: String,
    #[serde(rename = "N_MINFO", default)]
    quality_info: String,
}

#[derive(Deserialize, Default)]
struct DetailResponse {
    #[serde(default)]
    code: serde_json::Value,
    #[serde(default)]
    data: Option<DetailSong>,
}

#[derive(Deserialize, Default)]
struct DetailSong {
    #[serde(
        default,
        alias = "mid",
        alias = "songmid",
        alias = "MUSICRID",
        alias = "rid"
    )]
    id: String,
    #[serde(default, alias = "songName", alias = "SONGNAME")]
    name: String,
    #[serde(default, alias = "artist", alias = "ARTIST")]
    artist: String,
    #[serde(default, alias = "album", alias = "ALBUM")]
    album: String,
    #[serde(default, alias = "albumId", alias = "ALBUMID", alias = "albumid")]
    album_id: String,
    #[serde(default, alias = "pic", alias = "web_albumpic_short", alias = "PIC")]
    cover: String,
    #[serde(default, alias = "duration", alias = "DURATION")]
    duration: serde_json::Value,
    #[serde(default, alias = "N_MINFO", alias = "n_minfo", alias = "formats")]
    quality_info: String,
}

#[derive(Deserialize, Default)]
#[serde(from = "PlaylistResponseRaw")]
struct PlaylistResponse {
    #[serde(default)]
    result: String,
    #[serde(default)]
    title: String,
    #[serde(default, alias = "name")]
    name: String,
    #[serde(default)]
    pic: String,
    #[serde(default)]
    info: String,
    #[serde(default)]
    uname: String,
    #[serde(default)]
    playnum: serde_json::Value,
    #[serde(default)]
    total: serde_json::Value,
    #[serde(default)]
    rn: serde_json::Value,
    #[serde(default)]
    pn: serde_json::Value,
    #[serde(default)]
    musiclist: Vec<PlaylistSong>,
}

#[derive(Deserialize, Default)]
struct PlaylistResponseRaw {
    #[serde(default)]
    result: String,
    #[serde(default)]
    title: String,
    #[serde(default, alias = "name")]
    name: String,
    #[serde(default)]
    pic: String,
    #[serde(default)]
    info: String,
    #[serde(default)]
    uname: String,
    #[serde(default)]
    playnum: serde_json::Value,
    #[serde(default)]
    total: serde_json::Value,
    #[serde(default)]
    rn: serde_json::Value,
    #[serde(default)]
    pn: serde_json::Value,
    #[serde(default)]
    musiclist: Vec<PlaylistSong>,
}

impl From<PlaylistResponseRaw> for PlaylistResponse {
    fn from(raw: PlaylistResponseRaw) -> Self {
        let playlist_cover = raw.pic.clone();
        let musiclist = raw
            .musiclist
            .into_iter()
            .map(|mut song| {
                if song.cover.is_empty() {
                    song.cover = playlist_cover.clone();
                }
                song
            })
            .collect();
        Self {
            result: raw.result,
            title: raw.title,
            name: raw.name,
            pic: raw.pic,
            info: raw.info,
            uname: raw.uname,
            playnum: raw.playnum,
            total: raw.total,
            rn: raw.rn,
            pn: raw.pn,
            musiclist,
        }
    }
}

#[derive(Deserialize, Default)]
struct PlaylistSong {
    #[serde(default, alias = "songmid", alias = "MUSICRID")]
    id: String,
    #[serde(default, alias = "songName", alias = "SONGNAME")]
    name: String,
    #[serde(default, alias = "singer", alias = "ARTIST")]
    artist: String,
    #[serde(default, alias = "albumName", alias = "ALBUM")]
    album: String,
    #[serde(default, alias = "albumId", alias = "ALBUMID", alias = "albumid")]
    album_id: String,
    #[serde(default, alias = "interval", alias = "duration", alias = "DURATION")]
    duration: serde_json::Value,
    #[serde(default, alias = "pic", alias = "web_albumpic_short")]
    cover: String,
    #[serde(default, alias = "N_MINFO", alias = "n_minfo")]
    quality_info: String,
}

#[derive(Deserialize, Default)]
struct PlaylistEnvelope {
    #[serde(default)]
    code: serde_json::Value,
    #[serde(default)]
    data: Option<PlaylistEnvelopeData>,
}

#[derive(Deserialize, Default)]
struct PlaylistEnvelopeData {
    #[serde(default)]
    data: Vec<PlaylistSummaryRaw>,
    #[serde(default)]
    list: Vec<PlaylistSummaryRaw>,
    #[serde(default)]
    total: serde_json::Value,
    #[serde(default)]
    pn: serde_json::Value,
    #[serde(default)]
    rn: serde_json::Value,
}

#[derive(Deserialize, Default)]
struct PlaylistSummaryRaw {
    #[serde(default, alias = "playlistid", alias = "specialid")]
    id: serde_json::Value,
    #[serde(default)]
    name: String,
    #[serde(default, alias = "uname", alias = "nickname")]
    creator: String,
    #[serde(default, alias = "img", alias = "pic")]
    cover: String,
    #[serde(default, alias = "songnum", alias = "musicNum")]
    track_count: serde_json::Value,
    #[serde(default, alias = "listencnt", alias = "playcnt", alias = "playcount")]
    play_count: serde_json::Value,
    #[serde(default, alias = "intro")]
    description: String,
}

#[derive(Deserialize, Default)]
struct TagEnvelope {
    #[serde(default)]
    code: serde_json::Value,
    #[serde(default)]
    data: Vec<TagGroupRaw>,
}

#[derive(Deserialize, Default)]
struct TagGroupRaw {
    #[serde(default)]
    id: serde_json::Value,
    #[serde(default)]
    name: String,
    #[serde(default)]
    data: Vec<TagItemRaw>,
}

#[derive(Deserialize, Default)]
struct TagItemRaw {
    #[serde(default)]
    id: serde_json::Value,
    #[serde(default)]
    digest: serde_json::Value,
    #[serde(default)]
    name: String,
}

#[derive(Deserialize, Default)]
struct HotTagEnvelope {
    #[serde(default)]
    code: serde_json::Value,
    #[serde(default)]
    data: Vec<HotTagGroupRaw>,
}

#[derive(Deserialize, Default)]
struct HotTagGroupRaw {
    #[serde(default)]
    data: Vec<TagItemRaw>,
}

#[derive(Deserialize, Default)]
struct ToplistResponse {
    #[serde(default)]
    result: String,
    #[serde(default)]
    total: serde_json::Value,
    #[serde(default)]
    rn: serde_json::Value,
    #[serde(default)]
    pn: serde_json::Value,
    #[serde(default)]
    musiclist: Vec<PlaylistSong>,
}

#[derive(Deserialize, Default)]
struct AlbumResponse {
    #[serde(default)]
    name: String,
    #[serde(default)]
    albumid: String,
    #[serde(default)]
    artist: String,
    #[serde(default)]
    img: String,
    #[serde(default)]
    hts_img: String,
    #[serde(default)]
    info: String,
    #[serde(default)]
    musiclist: Vec<AlbumSong>,
}

#[derive(Deserialize, Default)]
struct AlbumSong {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    artist: String,
    #[serde(default)]
    formats: String,
    #[serde(default)]
    pic: String,
    #[serde(default)]
    duration: serde_json::Value,
}

#[derive(Deserialize, Default)]
struct SingerSearchResponse {
    #[serde(default, rename = "TOTAL")]
    total: serde_json::Value,
    #[serde(default, alias = "abslist", alias = "artistlist")]
    singers: Vec<SingerRaw>,
}

#[derive(Deserialize, Default)]
struct SingerRaw {
    #[serde(default, alias = "ARTISTID", alias = "artistid", alias = "id")]
    id: serde_json::Value,
    #[serde(default, alias = "ARTIST", alias = "artist", alias = "name")]
    name: String,
    #[serde(default, alias = "PIC", alias = "pic", alias = "web_artistpic_short")]
    avatar: String,
    #[serde(default, alias = "MUSICNUM", alias = "songnum")]
    song_count: serde_json::Value,
}

#[derive(Deserialize, Default)]
struct CommentResponse {
    #[serde(default)]
    code: serde_json::Value,
    #[serde(default)]
    comments_counts: serde_json::Value,
    #[serde(default)]
    hot_comments_counts: serde_json::Value,
    #[serde(default)]
    comments: Option<Vec<CommentItem>>,
    #[serde(default)]
    hot_comments: Option<Vec<CommentItem>>,
}

#[derive(Deserialize, Default)]
struct CommentItem {
    #[serde(default)]
    id: serde_json::Value,
    #[serde(default)]
    msg: String,
    #[serde(default)]
    time: serde_json::Value,
    #[serde(default)]
    u_name: String,
    #[serde(default)]
    u_pic: String,
    #[serde(default)]
    u_id: serde_json::Value,
    #[serde(default)]
    like_num: serde_json::Value,
    #[serde(default)]
    mpic: String,
    #[serde(default)]
    child_comments: Option<Vec<CommentItem>>,
}

fn value_u64(value: &serde_json::Value) -> u64 {
    value
        .as_u64()
        .or_else(|| value.as_str().and_then(|s| s.parse().ok()))
        .unwrap_or(0)
}

fn value_string(value: &serde_json::Value) -> String {
    value
        .as_str()
        .map(str::to_owned)
        .or_else(|| value.as_i64().map(|number| number.to_string()))
        .or_else(|| value.as_u64().map(|number| number.to_string()))
        .unwrap_or_default()
}

fn value_text(value: &serde_json::Value) -> Option<String> {
    let text = value_string(value);
    (!text.is_empty()).then_some(text)
}

fn success_code(value: &serde_json::Value) -> bool {
    value.as_i64() == Some(200)
        || value.as_u64() == Some(200)
        || value
            .as_str()
            .is_some_and(|text| text == "200" || text.eq_ignore_ascii_case("ok"))
}

fn parse_json_or_string<T: for<'de> serde::Deserialize<'de>>(bytes: &[u8]) -> AppResult<T> {
    if let Ok(value) = serde_json::from_slice(bytes) {
        return Ok(value);
    }
    let text =
        String::from_utf8(bytes.to_vec()).map_err(|error| AppError::Parse(error.to_string()))?;
    serde_json::from_str(&text).map_err(|error| AppError::Parse(error.to_string()))
}

fn validate_id(value: &str, label: &str) -> AppResult<()> {
    if value.trim().is_empty() {
        return Err(AppError::InvalidInput(format!("{label} is required")));
    }
    Ok(())
}

fn validate_page_limit(page: u64, limit: u64) -> AppResult<()> {
    if page == 0 {
        return Err(AppError::InvalidInput(
            "Kuwo page must be at least 1".to_owned(),
        ));
    }
    if limit == 0 {
        return Err(AppError::InvalidInput(
            "Kuwo limit must be greater than 0".to_owned(),
        ));
    }
    Ok(())
}

fn value_f64(value: &serde_json::Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str().and_then(|s| s.parse().ok()))
}

fn normalize_cover(value: &str) -> Option<String> {
    if value.is_empty() {
        return None;
    }
    if value.starts_with("//") {
        return Some(format!("https:{value}"));
    }
    if value.starts_with("http://") || value.starts_with("https://") {
        return Some(value.to_owned());
    }
    Some(format!(
        "https://img1.kuwo.cn/star/albumcover/{}",
        value.trim_start_matches('/')
    ))
}

fn normalize_artist_cover(value: &str) -> Option<String> {
    if value.is_empty() {
        return None;
    }
    if value.starts_with("//") {
        return Some(format!("https:{value}"));
    }
    if value.starts_with("http://") || value.starts_with("https://") {
        return Some(value.to_owned());
    }
    Some(format!(
        "https://img1.kuwo.cn/star/starheads/{}",
        value.trim_start_matches('/')
    ))
}

fn parse_duration(value: &str) -> f64 {
    if let Ok(seconds) = value.parse::<f64>() {
        return seconds;
    }
    let mut result = 0.0;
    for part in value.split(':') {
        result = result * 60.0 + part.parse::<f64>().unwrap_or(0.0);
    }
    result
}

fn quality_meta(
    raw: &str,
) -> (
    Vec<LxSongQualityMeta>,
    std::collections::BTreeMap<String, LxQualityDetails>,
) {
    let mut types = Vec::new();
    let mut details = std::collections::BTreeMap::new();
    for part in raw.split(';') {
        let fields: Vec<&str> = part.split(',').collect();
        let Some(bitrate) = fields
            .iter()
            .find_map(|field| field.strip_prefix("bitrate:"))
        else {
            continue;
        };
        let Some(size) = fields.iter().find_map(|field| field.strip_prefix("size:")) else {
            continue;
        };
        let quality = match bitrate {
            "4000" => AudioQuality::Flac24Bit,
            "2000" => AudioQuality::Flac,
            "320" => AudioQuality::K320,
            "128" => AudioQuality::K128,
            _ => continue,
        };
        let key = serde_json::to_string(&quality)
            .unwrap_or_default()
            .trim_matches('"')
            .to_owned();
        let size = size.to_ascii_uppercase();
        types.push(LxSongQualityMeta {
            quality,
            size: Some(size.clone()),
            hash: None,
        });
        details.insert(
            key,
            LxQualityDetails {
                size: Some(size),
                hash: None,
            },
        );
    }
    types.reverse();
    (types, details)
}

fn quality_meta_from_formats(
    raw: &str,
) -> (
    Vec<LxSongQualityMeta>,
    std::collections::BTreeMap<String, LxQualityDetails>,
) {
    let mut types = Vec::new();
    let mut details = std::collections::BTreeMap::new();
    for (format, quality) in [
        ("MP3128", AudioQuality::K128),
        ("MP3H", AudioQuality::K320),
        ("ALFLAC", AudioQuality::Flac),
        ("HIRFLAC", AudioQuality::Flac24Bit),
    ] {
        if !raw.split('|').any(|item| item.eq_ignore_ascii_case(format)) {
            continue;
        }
        let key = serde_json::to_string(&quality)
            .unwrap_or_default()
            .trim_matches('"')
            .to_owned();
        types.push(LxSongQualityMeta {
            quality,
            size: None,
            hash: None,
        });
        details.insert(
            key,
            LxQualityDetails {
                size: None,
                hash: None,
            },
        );
    }
    (types, details)
}

fn map_search_song(item: SearchSong) -> Song {
    let id = item
        .music_rid
        .strip_prefix("MUSIC_")
        .unwrap_or(&item.music_rid)
        .to_owned();
    let (types, details) = quality_meta(&item.quality_info);
    Song {
        id: id.clone(),
        name: decode_name(&item.name),
        artist: decode_name(&item.artist),
        artists: None,
        album: decode_name(&item.album),
        album_id: (!item.album_id.is_empty()).then(|| item.album_id.clone()),
        duration: parse_duration(&item.duration),
        cover: normalize_cover(&item.cover).or_else(|| normalize_artist_cover(&item.artist_cover)),
        url: None,
        lrc: None,
        platform: SongPlatform::Kuwo,
        quality: None,
        lx: Some(LxSongMeta {
            source: LxSourcePlatform::Kw,
            songmid: Some(id),
            song_id: None,
            album_id: (!item.album_id.is_empty()).then_some(item.album_id.clone()),
            album_mid: None,
            str_media_mid: None,
            hash: None,
            copyright_id: None,
            lrc_url: None,
            mrc_url: None,
            trc_url: None,
            interval: Some(item.duration),
            album_name: Some(decode_name(&item.album)),
            img: normalize_cover(&item.cover)
                .or_else(|| normalize_artist_cover(&item.artist_cover)),
            types: Some(types),
            quality_details: Some(details),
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

fn decode_name(value: &str) -> String {
    let value = percent_decode_str(value).decode_utf8_lossy();
    value
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
}

fn map_detail_song(item: DetailSong, fallback_id: &str) -> Song {
    let id = if item.id.is_empty() {
        fallback_id.to_owned()
    } else {
        item.id
            .strip_prefix("MUSIC_")
            .unwrap_or(&item.id)
            .to_owned()
    };
    let duration = item
        .duration
        .as_f64()
        .or_else(|| item.duration.as_str().and_then(|s| s.parse().ok()))
        .unwrap_or_else(|| parse_duration(&value_string(&item.duration)));
    let cover = normalize_cover(&item.cover);
    let (types, details) = if item.quality_info.contains("bitrate:") {
        quality_meta(&item.quality_info)
    } else {
        quality_meta_from_formats(&item.quality_info)
    };
    Song {
        id: id.clone(),
        name: decode_name(&item.name),
        artist: decode_name(&item.artist),
        artists: None,
        album: decode_name(&item.album),
        album_id: (!item.album_id.is_empty()).then_some(item.album_id.clone()),
        duration,
        cover: cover.clone(),
        url: None,
        lrc: None,
        platform: SongPlatform::Kuwo,
        quality: None,
        lx: Some(LxSongMeta {
            source: LxSourcePlatform::Kw,
            songmid: Some(id),
            song_id: None,
            album_id: (!item.album_id.is_empty()).then_some(item.album_id),
            album_mid: None,
            str_media_mid: None,
            hash: None,
            copyright_id: None,
            lrc_url: None,
            mrc_url: None,
            trc_url: None,
            interval: Some(value_string(&item.duration)),
            album_name: Some(decode_name(&item.album)),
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
    }
}

fn map_playlist_song(item: PlaylistSong) -> Song {
    let id = item
        .id
        .strip_prefix("MUSIC_")
        .unwrap_or(&item.id)
        .to_owned();
    let (types, details) = if item.quality_info.contains("bitrate:") {
        quality_meta(&item.quality_info)
    } else {
        quality_meta_from_formats(&item.quality_info)
    };
    let cover = normalize_cover(&item.cover);
    let duration = parse_duration(&value_string(&item.duration));
    Song {
        id: id.clone(),
        name: decode_name(&item.name),
        artist: decode_name(&item.artist),
        artists: None,
        album: decode_name(&item.album),
        album_id: (!item.album_id.is_empty()).then_some(item.album_id.clone()),
        duration,
        cover: cover.clone(),
        url: None,
        lrc: None,
        platform: SongPlatform::Kuwo,
        quality: None,
        lx: Some(LxSongMeta {
            source: LxSourcePlatform::Kw,
            songmid: Some(id),
            song_id: None,
            album_id: (!item.album_id.is_empty()).then_some(item.album_id),
            album_mid: None,
            str_media_mid: None,
            hash: None,
            copyright_id: None,
            lrc_url: None,
            mrc_url: None,
            trc_url: None,
            interval: Some(value_string(&item.duration)),
            album_name: Some(decode_name(&item.album)),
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
    }
}

fn playlist_info(
    id: &str,
    response_name: String,
    description: String,
    cover: String,
    author: String,
    play_count: &serde_json::Value,
    songs: Vec<Song>,
) -> PlaylistDetail {
    PlaylistDetail {
        id: id.to_owned(),
        name: decode_name(&response_name),
        description: decode_name(&description),
        cover: normalize_cover(&cover)
            .or_else(|| songs.first().and_then(|song| song.cover.clone()))
            .unwrap_or_default(),
        author: decode_name(&author),
        play_count: (value_u64(play_count) > 0).then(|| value_u64(play_count)),
        songs,
        platform: Platform::Kuwo,
    }
}

fn parse_play_count(value: &serde_json::Value) -> Option<u64> {
    if let Some(count) = value.as_u64() {
        return (count > 0).then_some(count);
    }
    let text = value.as_str()?.trim();
    if text.is_empty() {
        return None;
    }
    let multiplier = if text.contains('亿') {
        100_000_000.0
    } else if text.contains('万') {
        10_000.0
    } else {
        1.0
    };
    let number = text.trim_end_matches(['亿', '万']).parse::<f64>().ok()?;
    (number.is_finite() && number >= 0.0).then_some((number * multiplier) as u64)
}

fn playlist_summary(raw: PlaylistSummaryRaw) -> PlaylistSummary {
    PlaylistSummary {
        id: value_string(&raw.id),
        name: decode_name(&raw.name),
        creator: (!raw.creator.is_empty()).then(|| decode_name(&raw.creator)),
        cover: normalize_cover(&raw.cover),
        track_count: (value_u64(&raw.track_count) > 0).then(|| value_u64(&raw.track_count)),
        play_count: parse_play_count(&raw.play_count),
        platform: Platform::Kuwo,
    }
}

fn recommend_playlist(raw: PlaylistSummaryRaw) -> RecommendPlaylist {
    RecommendPlaylist {
        id: value_string(&raw.id),
        name: decode_name(&raw.name),
        cover: normalize_cover(&raw.cover).unwrap_or_default(),
        play_count: parse_play_count(&raw.play_count),
        description: (!raw.description.is_empty()).then(|| decode_name(&raw.description)),
        platform: Platform::Kuwo,
    }
}

pub fn build_search_request(query: &str, page: u64, limit: u64) -> HttpRequest {
    HttpRequest::get(SEARCH_URL)
        .query("client", "kt")
        .query("all", query)
        .query("pn", page.saturating_sub(1).to_string())
        .query("rn", limit.to_string())
        .query("uid", "794762570")
        .query("ver", "kwplayer_ar_9.2.2.1")
        .query("vipver", "1")
        .query("show_copyright_off", "1")
        .query("newver", "1")
        .query("ft", "music")
        .query("cluster", "0")
        .query("strategy", "2012")
        .query("encoding", "utf8")
        .query("rformat", "json")
        .query("vermerge", "1")
        .query("mobi", "1")
        .query("issubtitle", "1")
}

pub fn build_details_request(song_id: &str) -> HttpRequest {
    HttpRequest::get(DETAIL_URL).query("mid", song_id)
}

pub fn detail_page_url(song_id: &str) -> AppResult<String> {
    validate_id(song_id, "Kuwo song ID")?;
    Ok(format!("https://www.kuwo.cn/play_detail/{song_id}"))
}

pub fn playlist_page_url(id: &str) -> AppResult<String> {
    validate_id(id, "Kuwo playlist ID")?;
    let id = id
        .split_once("__")
        .map_or(id, |(_, playlist_id)| playlist_id)
        .trim_start_matches("digest-");
    Ok(format!("https://www.kuwo.cn/playlist_detail/{id}"))
}

pub fn album_page_url(id: &str) -> AppResult<String> {
    validate_id(id, "Kuwo album ID")?;
    Ok(format!("https://www.kuwo.cn/album_detail/{id}"))
}

/// Build the Kuwo direct-audio request used by the legacy `getMusicUrl` API.
/// The endpoint returns a plain URL body; the caller must still check that the
/// response is non-empty before handing it to the playback layer.
pub fn build_url_request(song_id: &str, quality: &AudioQuality) -> AppResult<HttpRequest> {
    validate_id(song_id, "Kuwo song ID")?;
    let format = match quality {
        AudioQuality::K128 => "mp3",
        AudioQuality::K320 => "mp3h",
        AudioQuality::Flac | AudioQuality::Flac24Bit | AudioQuality::Hires => "flac",
        AudioQuality::Atmos | AudioQuality::Master => {
            return Err(AppError::Platform(
                "Kuwo does not support this audio quality".to_owned(),
            ));
        }
    };
    Ok(HttpRequest::get(URL_ENDPOINT)
        .query("type", "convert_url")
        .query("rid", format!("MUSIC_{song_id}"))
        .query("format", format)
        .query("response", "url"))
}

pub fn build_playlist_request(id: &str, page: u64, limit: u64) -> AppResult<HttpRequest> {
    validate_id(id, "Kuwo playlist ID")?;
    validate_page_limit(page, limit)?;
    Ok(HttpRequest::get(PLAYLIST_ENDPOINT)
        .query("op", "getlistinfo")
        .query("pid", id)
        .query("pn", page.saturating_sub(1).to_string())
        .query("rn", limit.to_string())
        .query("encode", "utf8")
        .query("keyset", "pl2012")
        .query("identity", "kuwo")
        .query("pcmp4", "1")
        .query("vipver", "MUSIC_9.0.5.0_W1")
        .query("newver", "1"))
}

pub fn build_recommend_playlists_request(
    sort_id: &str,
    page: u64,
    limit: u64,
) -> AppResult<HttpRequest> {
    validate_page_limit(page, limit)?;
    Ok(HttpRequest::get(PLAYLIST_RECOMMEND_ENDPOINT)
        .query("loginUid", "0")
        .query("loginSid", "0")
        .query("appUid", "76039576")
        .query("pn", page.saturating_sub(1).to_string())
        .query("rn", limit.to_string())
        .query("order", if sort_id.is_empty() { "hot" } else { sort_id }))
}

pub fn build_tag_playlists_request(tag_id: &str, page: u64, limit: u64) -> AppResult<HttpRequest> {
    validate_id(tag_id, "Kuwo playlist tag ID")?;
    validate_page_limit(page, limit)?;
    Ok(HttpRequest::get(PLAYLIST_TAG_ENDPOINT)
        .query("loginUid", "0")
        .query("loginSid", "0")
        .query("appUid", "76039576")
        .query("pn", page.saturating_sub(1).to_string())
        .query("id", tag_id)
        .query("rn", limit.to_string()))
}

pub fn build_playlist_tags_request() -> HttpRequest {
    HttpRequest::get(PLAYLIST_TAGS_ENDPOINT)
        .query("cmd", "rcm_keyword_playlist")
        .query("user", "0")
        .query("prod", "kwplayer_pc_9.0.5.0")
        .query("vipver", "9.0.5.0")
        .query("source", "kwplayer_pc_9.0.5.0")
        .query("loginUid", "0")
        .query("loginSid", "0")
        .query("appUid", "76039576")
}

pub fn build_hot_playlist_tags_request() -> HttpRequest {
    HttpRequest::get(PLAYLIST_HOT_TAGS_ENDPOINT)
        .query("loginUid", "0")
        .query("loginSid", "0")
        .query("appUid", "76039576")
}

pub fn build_toplist_request(id: &str, page: u64, limit: u64) -> AppResult<HttpRequest> {
    let id = normalize_toplist_id(id)?;
    validate_page_limit(page, limit)?;
    Ok(HttpRequest::get(TOPLIST_ENDPOINT)
        .query("from", "pc")
        .query("fmt", "json")
        .query("pn", page.saturating_sub(1).to_string())
        .query("rn", limit.to_string())
        .query("type", "bang")
        .query("data", "content")
        .query("id", id)
        .query("show_copyright_off", "0")
        .query("pcmp4", "1")
        .query("isbang", "1"))
}

pub fn build_singer_search_request(query: &str, page: u64, limit: u64) -> AppResult<HttpRequest> {
    validate_page_limit(page, limit)?;
    if query.trim().is_empty() {
        return Err(AppError::InvalidInput(
            "Kuwo singer query is required".to_owned(),
        ));
    }
    Ok(HttpRequest::get(SEARCH_URL)
        .query("all", query)
        .query("pn", page.saturating_sub(1).to_string())
        .query("rn", limit.to_string())
        .query("rformat", "json")
        .query("encoding", "utf8")
        .query("ver", "mbox")
        .query("vipver", "MUSIC_8.7.7.0_BCS37")
        .query("plat", "pc")
        .query("devid", "28156413")
        .query("ft", "artist")
        .query("pay", "0")
        .query("needliveshow", "0"))
}

pub fn build_singer_songs_request(id: &str, page: u64, limit: u64) -> AppResult<HttpRequest> {
    validate_id(id, "Kuwo singer ID")?;
    validate_page_limit(page, limit)?;
    Ok(HttpRequest::get(SEARCH_URL)
        .query("pn", page.saturating_sub(1).to_string())
        .query("rn", limit.to_string())
        .query("stype", "artistinfo")
        .query("artistid", id)
        .query("show_copyright_off", "0")
        .query("encoding", "utf8")
        .query("vipver", "MUSIC_9.1.0"))
}

pub fn build_album_request(id: &str, page: u64, limit: u64) -> AppResult<HttpRequest> {
    validate_id(id, "Kuwo album ID")?;
    validate_page_limit(page, limit)?;
    Ok(HttpRequest::get(SEARCH_URL)
        .query("pn", page.saturating_sub(1).to_string())
        .query("rn", limit.to_string())
        .query("stype", "albuminfo")
        .query("albumid", id)
        .query("show_copyright_off", "0")
        .query("encoding", "utf8")
        .query("vipver", "MUSIC_9.1.0"))
}

fn build_comment_request(song_id: &str, page: u64, limit: u64, hot: bool) -> HttpRequest {
    let endpoint = if hot {
        "get_rec_comment"
    } else {
        "get_comment"
    };
    HttpRequest::get(COMMENT_URL)
        .query("f", "web")
        .query("type", endpoint)
        .query("aapiver", "1")
        .query("prod", "kwplayer_ar_10.5.2.0")
        .query("digest", "15")
        .query("sid", song_id)
        .query(
            "start",
            limit.saturating_mul(page.saturating_sub(1)).to_string(),
        )
        .query("msgflag", "1")
        .query("count", limit.to_string())
        .query("newver", "3")
        .query("uid", "0")
        .header("user-agent", USER_AGENT)
}

pub fn build_comments_request(song_id: &str, page: u64, limit: u64) -> HttpRequest {
    build_comment_request(song_id, page, limit, false)
}
pub fn build_hot_comments_request(song_id: &str, page: u64, limit: u64) -> HttpRequest {
    build_comment_request(song_id, page, limit, true)
}

pub async fn search(query: &str, page: u64, limit: u64) -> AppResult<KuwoSearchResult> {
    validate_page_limit(page, limit)?;
    if query.trim().is_empty() {
        return Ok(KuwoSearchResult {
            list: Vec::new(),
            total: 0,
            page,
            limit,
        });
    }
    let response = request(build_search_request(query, page, limit)).await?;
    let body: SearchResponse = parse_json_or_string(&response.body)?;
    Ok(KuwoSearchResult {
        list: body.songs.into_iter().map(map_search_song).collect(),
        total: value_u64(&body.total),
        page,
        limit,
    })
}

pub async fn details(song_id: &str) -> AppResult<KuwoSongDetails> {
    validate_id(song_id, "Kuwo song ID")?;
    let response = request(build_details_request(song_id)).await?;
    let body: DetailResponse = parse_json_or_string(&response.body)?;
    if !success_code(&body.code) {
        return Err(AppError::Network(format!(
            "Kuwo details failed with code {}",
            value_string(&body.code)
        )));
    }
    let song = body
        .data
        .ok_or_else(|| AppError::Parse("Kuwo details response has no data".to_owned()))?;
    Ok(KuwoSongDetails {
        song: map_detail_song(song, song_id),
    })
}

pub async fn url(song_id: &str, quality: &AudioQuality) -> AppResult<String> {
    let response = request(build_url_request(song_id, quality)?).await?;
    parse_url_response(&response.body)
}

pub fn parse_url_response(body: &[u8]) -> AppResult<String> {
    let body = std::str::from_utf8(body).map_err(|error| AppError::Parse(error.to_string()))?;
    let url = body.trim().trim_matches('"');
    if url.is_empty() || !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(AppError::Network(
            "Kuwo audio URL is unavailable".to_owned(),
        ));
    }
    Ok(url.to_owned())
}

pub async fn resolve_url(song_id: &str, quality: &AudioQuality) -> AppResult<String> {
    url(song_id, quality).await
}

pub async fn music_url(song_id: &str, quality: &AudioQuality) -> AppResult<String> {
    url(song_id, quality).await
}

pub fn parse_playlist_detail_response(
    body: &[u8],
    id: &str,
    page: u64,
    limit: u64,
) -> AppResult<PaginatedSongsResult> {
    let body: PlaylistResponse = parse_json_or_string(body)?;
    if !body.result.is_empty() && !body.result.eq_ignore_ascii_case("ok") {
        return Err(AppError::Network(format!(
            "Kuwo playlist request failed: {}",
            body.result
        )));
    }
    let playlist_name = if body.title.is_empty() {
        body.name.clone()
    } else {
        body.title.clone()
    };
    let playlist_description = body.info.clone();
    let playlist_cover = body.pic.clone();
    let playlist_author = body.uname.clone();
    let playlist_play_count = body.playnum.clone();
    let songs: Vec<Song> = body.musiclist.into_iter().map(map_playlist_song).collect();
    let total = value_u64(&body.total).max(songs.len() as u64);
    let current_page = value_u64(&body.pn).saturating_add(1).max(page);
    let effective_limit = value_u64(&body.rn).max(limit);
    let info = playlist_info(
        id,
        playlist_name,
        playlist_description,
        playlist_cover,
        playlist_author,
        &playlist_play_count,
        songs.clone(),
    );
    Ok(PaginatedSongsResult {
        songs,
        total,
        page: current_page,
        limit: effective_limit,
        has_more: current_page.saturating_mul(effective_limit) < total,
        info: Some(info),
    })
}

pub async fn playlist_detail(id: &str, page: u64, limit: u64) -> AppResult<PaginatedSongsResult> {
    let response = request(build_playlist_request(id, page, limit)?).await?;
    parse_playlist_detail_response(&response.body, id, page, limit)
}

pub async fn playlist_detail_page(
    id: &str,
    page: u64,
    limit: u64,
) -> AppResult<PaginatedSongsResult> {
    playlist_detail(id, page, limit).await
}

pub async fn recommend_playlists(
    sort_id: &str,
    page: u64,
    limit: u64,
) -> AppResult<RecommendPlaylistPage> {
    let response = request(build_recommend_playlists_request(sort_id, page, limit)?).await?;
    let body: PlaylistEnvelope = parse_json_or_string(&response.body)?;
    if !body.code.is_null() && !success_code(&body.code) {
        return Err(AppError::Network(
            "Kuwo recommend playlist request failed".to_owned(),
        ));
    }
    let data = body.data.unwrap_or_default();
    let PlaylistEnvelopeData {
        data: data_items,
        list,
        total,
        pn,
        rn,
    } = data;
    let raw_list = if data_items.is_empty() {
        list
    } else {
        data_items
    };
    let playlists = raw_list
        .into_iter()
        .map(recommend_playlist)
        .collect::<Vec<_>>();
    let total = value_u64(&total).max(playlists.len() as u64);
    let current_page = value_u64(&pn).max(page);
    let effective_limit = value_u64(&rn).max(limit);
    Ok(RecommendPlaylistPage {
        playlists: playlists.clone(),
        total,
        page: current_page,
        limit: effective_limit,
        has_more: current_page.saturating_mul(effective_limit) < total
            || (total == 0 && playlists.len() as u64 >= effective_limit),
    })
}

pub async fn search_playlists(
    query: &str,
    page: u64,
    limit: u64,
) -> AppResult<KuwoPlaylistSearchResult> {
    validate_page_limit(page, limit)?;
    if query.trim().is_empty() {
        return Ok(KuwoPlaylistSearchResult {
            list: Vec::new(),
            total: 0,
            page,
            limit,
        });
    }
    let response = request(
        HttpRequest::get(SEARCH_URL)
            .query("all", query)
            .query("pn", page.saturating_sub(1).to_string())
            .query("rn", limit.to_string())
            .query("rformat", "json")
            .query("encoding", "utf8")
            .query("ver", "mbox")
            .query("vipver", "MUSIC_8.7.7.0_BCS37")
            .query("plat", "pc")
            .query("devid", "28156413")
            .query("ft", "playlist")
            .query("pay", "0")
            .query("needliveshow", "0"),
    )
    .await?;
    let body: serde_json::Value = parse_json_or_string(&response.body)?;
    let total = body
        .get("total")
        .or_else(|| body.get("TOTAL"))
        .map(value_u64)
        .unwrap_or(0);
    let list = body
        .get("abslist")
        .and_then(serde_json::Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    playlist_summary(PlaylistSummaryRaw {
                        id: item
                            .get("playlistid")
                            .or_else(|| item.get("id"))
                            .cloned()
                            .unwrap_or_default(),
                        name: item
                            .get("name")
                            .and_then(|value| value.as_str())
                            .unwrap_or_default()
                            .to_owned(),
                        creator: item
                            .get("nickname")
                            .or_else(|| item.get("author"))
                            .and_then(|value| value.as_str())
                            .unwrap_or_default()
                            .to_owned(),
                        cover: item
                            .get("pic")
                            .or_else(|| item.get("img"))
                            .and_then(|value| value.as_str())
                            .unwrap_or_default()
                            .to_owned(),
                        track_count: item
                            .get("songnum")
                            .or_else(|| item.get("total"))
                            .cloned()
                            .unwrap_or_default(),
                        play_count: item
                            .get("playcnt")
                            .or_else(|| item.get("playcount"))
                            .cloned()
                            .unwrap_or_default(),
                        description: item
                            .get("intro")
                            .and_then(|value| value.as_str())
                            .unwrap_or_default()
                            .to_owned(),
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    Ok(KuwoPlaylistSearchResult {
        list,
        total,
        page,
        limit,
    })
}

pub async fn playlists_by_tag(
    tag_id: &str,
    page: u64,
    limit: u64,
) -> AppResult<RecommendPlaylistPage> {
    let response = request(build_tag_playlists_request(tag_id, page, limit)?).await?;
    let body: PlaylistEnvelope = parse_json_or_string(&response.body)?;
    if !body.code.is_null() && !success_code(&body.code) {
        return Err(AppError::Network(
            "Kuwo tagged playlist request failed".to_owned(),
        ));
    }
    let data = body.data.unwrap_or_default();
    let PlaylistEnvelopeData {
        data: data_items,
        list,
        total,
        pn,
        rn,
    } = data;
    let raw_list = if data_items.is_empty() {
        list
    } else {
        data_items
    };
    let playlists = raw_list
        .into_iter()
        .map(recommend_playlist)
        .collect::<Vec<_>>();
    let total = value_u64(&total).max(playlists.len() as u64);
    let current_page = value_u64(&pn).max(page);
    let effective_limit = value_u64(&rn).max(limit);
    Ok(RecommendPlaylistPage {
        playlists: playlists.clone(),
        total,
        page: current_page,
        limit: effective_limit,
        has_more: current_page.saturating_mul(effective_limit) < total
            || (total == 0 && playlists.len() as u64 >= effective_limit),
    })
}

pub async fn playlist_tags() -> AppResult<PlaylistTagInfo> {
    let response = request(build_playlist_tags_request()).await?;
    let body: TagEnvelope = parse_json_or_string(&response.body)?;
    if !body.code.is_null() && !success_code(&body.code) {
        return Err(AppError::Network(
            "Kuwo playlist tags request failed".to_owned(),
        ));
    }
    let tags = body
        .data
        .into_iter()
        .map(|group| PlaylistTagGroup {
            name: decode_name(&group.name),
            list: group
                .data
                .into_iter()
                .map(|item| PlaylistTagItem {
                    id: format!("{}-{}", value_string(&item.id), value_string(&item.digest)),
                    name: decode_name(&item.name),
                    parent_id: value_text(&group.id),
                    parent_name: (!group.name.is_empty()).then(|| decode_name(&group.name)),
                    platform: Platform::Kuwo,
                })
                .collect(),
        })
        .collect();
    let hot_tag = hot_playlist_tags().await?;
    Ok(PlaylistTagInfo {
        hot_tag,
        tags,
        platform: Platform::Kuwo,
    })
}

pub async fn hot_playlist_tags() -> AppResult<Vec<PlaylistTagItem>> {
    let response = request(build_hot_playlist_tags_request()).await?;
    let body: HotTagEnvelope = parse_json_or_string(&response.body)?;
    if !body.code.is_null() && !success_code(&body.code) {
        return Err(AppError::Network(
            "Kuwo hot playlist tags request failed".to_owned(),
        ));
    }
    Ok(body
        .data
        .into_iter()
        .flat_map(|group| group.data)
        .map(|item| PlaylistTagItem {
            id: format!("{}-{}", value_string(&item.id), value_string(&item.digest)),
            name: decode_name(&item.name),
            parent_id: None,
            parent_name: None,
            platform: Platform::Kuwo,
        })
        .collect())
}

pub async fn top_list(id: &str, page: u64, limit: u64) -> AppResult<PaginatedSongsResult> {
    let response = request(build_toplist_request(id, page, limit)?).await?;
    let body: ToplistResponse = parse_json_or_string(&response.body)?;
    if !body.result.is_empty() && !body.result.eq_ignore_ascii_case("ok") {
        return Err(AppError::Network(format!(
            "Kuwo toplist request failed: {}",
            body.result
        )));
    }
    let songs: Vec<Song> = body.musiclist.into_iter().map(map_playlist_song).collect();
    let total = value_u64(&body.total).max(songs.len() as u64);
    let current_page = value_u64(&body.pn).saturating_add(1).max(page);
    let effective_limit = value_u64(&body.rn).max(limit);
    Ok(PaginatedSongsResult {
        songs,
        total,
        page: current_page,
        limit: effective_limit,
        has_more: current_page.saturating_mul(effective_limit) < total,
        info: None,
    })
}

pub async fn toplist_songs(id: &str, page: u64, limit: u64) -> AppResult<PaginatedSongsResult> {
    top_list(id, page, limit).await
}

pub async fn toplists() -> Vec<Toplist> {
    [
        ("93", "飙升榜"),
        ("16", "热歌榜"),
        ("145", "会员榜"),
        ("158", "抖音榜"),
        ("187", "趋势榜"),
        ("26", "怀旧榜"),
        ("104", "华语榜"),
        ("182", "粤语榜"),
        ("22", "欧美榜"),
        ("184", "韩语榜"),
        ("183", "日语榜"),
    ]
    .into_iter()
    .map(|(id, name)| Toplist {
        id: id.to_owned(),
        name: name.to_owned(),
        description: None,
        cover: None,
        update_time: None,
        platform: Platform::Kuwo,
    })
    .collect()
}

pub async fn search_singers(
    query: &str,
    page: u64,
    limit: u64,
) -> AppResult<KuwoSingerSearchResult> {
    let response = request(build_singer_search_request(query, page, limit)?).await?;
    let body: SingerSearchResponse = parse_json_or_string(&response.body)?;
    let list = body
        .singers
        .into_iter()
        .map(|item| KuwoSinger {
            id: value_string(&item.id),
            name: decode_name(&item.name),
            avatar: normalize_cover(&item.avatar),
            song_count: (value_u64(&item.song_count) > 0).then(|| value_u64(&item.song_count)),
        })
        .collect();
    Ok(KuwoSingerSearchResult {
        list,
        total: value_u64(&body.total),
        page,
        limit,
    })
}

pub async fn singer_songs(id: &str, page: u64, limit: u64) -> AppResult<PaginatedSongsResult> {
    let response = request(build_singer_songs_request(id, page, limit)?).await?;
    let body: SearchResponse = parse_json_or_string(&response.body)?;
    let songs = body
        .songs
        .into_iter()
        .map(map_search_song)
        .collect::<Vec<_>>();
    let total = value_u64(&body.total).max(songs.len() as u64);
    Ok(PaginatedSongsResult {
        songs,
        total,
        page,
        limit,
        has_more: page.saturating_mul(limit) < total,
        info: None,
    })
}

pub async fn singer_detail(id: &str, page: u64, limit: u64) -> AppResult<PaginatedSongsResult> {
    singer_songs(id, page, limit).await
}

pub async fn album_detail(id: &str, page: u64, limit: u64) -> AppResult<AlbumDetail> {
    let response = request(build_album_request(id, page, limit)?).await?;
    let body: AlbumResponse = parse_json_or_string(&response.body)?;
    let album_id = if body.albumid.is_empty() {
        id
    } else {
        &body.albumid
    };
    let album_name = body.name.clone();
    let songs = body
        .musiclist
        .into_iter()
        .map(|item| {
            let (types, details) = quality_meta_from_formats(&item.formats);
            let cover = normalize_cover(&item.pic);
            let song_id = item.id.clone();
            Song {
                id: song_id.clone(),
                name: decode_name(&item.name),
                artist: decode_name(&item.artist),
                artists: None,
                album: decode_name(&album_name),
                album_id: Some(album_id.to_owned()),
                duration: parse_duration(&value_string(&item.duration)),
                cover: cover.clone(),
                url: None,
                lrc: None,
                platform: SongPlatform::Kuwo,
                quality: None,
                lx: Some(LxSongMeta {
                    source: LxSourcePlatform::Kw,
                    songmid: Some(song_id),
                    song_id: None,
                    album_id: Some(album_id.to_owned()),
                    album_mid: None,
                    str_media_mid: None,
                    hash: None,
                    copyright_id: None,
                    lrc_url: None,
                    mrc_url: None,
                    trc_url: None,
                    interval: None,
                    album_name: Some(decode_name(&album_name)),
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
            }
        })
        .collect::<Vec<_>>();
    Ok(AlbumDetail {
        id: album_id.to_owned(),
        name: decode_name(&body.name),
        artist: decode_name(&body.artist),
        artist_id: None,
        cover: normalize_cover(if body.img.is_empty() {
            &body.hts_img
        } else {
            &body.img
        }),
        release_date: None,
        description: (!body.info.is_empty()).then(|| decode_name(&body.info)),
        songs,
        platform: Platform::Kuwo,
    })
}

pub async fn album_detail_page(id: &str, page: u64, limit: u64) -> AppResult<PaginatedSongsResult> {
    let detail = album_detail(id, page, limit).await?;
    let total = detail.songs.len() as u64;
    Ok(PaginatedSongsResult {
        songs: detail.songs.clone(),
        total,
        page,
        limit,
        has_more: false,
        info: Some(PlaylistDetail {
            id: detail.id,
            name: detail.name,
            description: detail.description.unwrap_or_default(),
            cover: detail.cover.unwrap_or_default(),
            author: detail.artist,
            play_count: None,
            songs: detail.songs,
            platform: Platform::Kuwo,
        }),
    })
}

pub fn normalize_toplist_id(id: &str) -> AppResult<String> {
    validate_id(id, "Kuwo toplist ID")?;
    Ok(id.strip_prefix("kw__").unwrap_or(id).to_owned())
}

pub async fn search_albums(query: &str, page: u64, limit: u64) -> AppResult<KuwoAlbumSearchResult> {
    validate_page_limit(page, limit)?;
    if query.trim().is_empty() {
        return Ok(KuwoAlbumSearchResult {
            list: Vec::new(),
            total: 0,
            page,
            limit,
        });
    }
    let response = request(
        HttpRequest::get(SEARCH_URL)
            .query("all", query)
            .query("pn", page.saturating_sub(1).to_string())
            .query("rn", limit.to_string())
            .query("rformat", "json")
            .query("encoding", "utf8")
            .query("ver", "mbox")
            .query("vipver", "MUSIC_8.7.7.0_BCS37")
            .query("plat", "pc")
            .query("devid", "28156413")
            .query("ft", "album")
            .query("pay", "0")
            .query("needliveshow", "0"),
    )
    .await?;
    let body: serde_json::Value = parse_json_or_string(&response.body)?;
    let total = body
        .get("total")
        .or_else(|| body.get("TOTAL"))
        .map(value_u64)
        .unwrap_or(0);
    let list = body
        .get("albumlist")
        .and_then(serde_json::Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| Album {
                    id: item
                        .get("albumid")
                        .or_else(|| item.get("id"))
                        .map(value_string)
                        .unwrap_or_default(),
                    name: decode_name(
                        item.get("name")
                            .or_else(|| item.get("album"))
                            .and_then(|v| v.as_str())
                            .unwrap_or_default(),
                    ),
                    artist: decode_name(
                        item.get("artist")
                            .or_else(|| item.get("singer"))
                            .and_then(|v| v.as_str())
                            .unwrap_or_default(),
                    ),
                    artist_id: item.get("artistid").map(value_string),
                    cover: item
                        .get("hts_img")
                        .or_else(|| item.get("img"))
                        .and_then(|v| v.as_str())
                        .and_then(normalize_cover),
                    release_date: item
                        .get("pub")
                        .or_else(|| item.get("showtime"))
                        .map(value_string),
                    songs: None,
                    platform: Platform::Kuwo,
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    Ok(KuwoAlbumSearchResult {
        list,
        total,
        page,
        limit,
    })
}

fn map_comment(item: CommentItem) -> SongComment {
    let images = if item.mpic.is_empty() {
        Some(Vec::new())
    } else {
        Some(vec![
            percent_decode_str(&item.mpic)
                .decode_utf8_lossy()
                .into_owned(),
        ])
    };
    let timestamp = value_f64(&item.time).map(|seconds| {
        if seconds < 100_000_000_000.0 {
            seconds * 1_000.0
        } else {
            seconds
        }
    });
    SongComment {
        id: item.id.to_string().trim_matches('"').to_owned(),
        root_id: None,
        text: item.msg,
        time: timestamp,
        time_str: timestamp.map(format_time),
        location: None,
        images,
        liked_count: Some(value_u64(&item.like_num)),
        liked: None,
        reply_num: item.child_comments.as_ref().map(|v| v.len() as u64),
        user: SongCommentUser {
            id: Some(item.u_id.to_string().trim_matches('"').to_owned()),
            name: item.u_name,
            avatar: (!item.u_pic.is_empty()).then_some(item.u_pic),
        },
        reply: item
            .child_comments
            .map(|items| items.into_iter().map(map_comment).collect()),
    }
}

fn format_time(milliseconds: f64) -> String {
    let elapsed = chrono::Utc::now().timestamp_millis() - milliseconds as i64;
    if elapsed < 60_000 {
        return format!("{}秒前", (elapsed / 1_000).max(0));
    }
    if elapsed < 3_600_000 {
        return format!("{}分钟前", elapsed / 60_000);
    }
    if elapsed < 86_400_000 {
        return format!("{}小时前", elapsed / 3_600_000);
    }
    chrono::DateTime::from_timestamp_millis(milliseconds as i64)
        .map(|date| date.format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

fn map_comments(
    body: CommentResponse,
    page: u64,
    limit: u64,
    hot: bool,
) -> AppResult<SongCommentPage> {
    if !success_code(&body.code) {
        return Err(AppError::Network("Kuwo comments request failed".to_owned()));
    }
    let total = value_u64(if hot {
        &body.hot_comments_counts
    } else {
        &body.comments_counts
    });
    let comments = if hot {
        body.hot_comments
    } else {
        body.comments
    }
    .unwrap_or_default()
    .into_iter()
    .map(map_comment)
    .collect();
    Ok(SongCommentPage {
        source: LxSourcePlatform::Kw,
        comments,
        total,
        page,
        limit,
        max_page: (total / limit.max(1)).max(1) + u64::from(!total.is_multiple_of(limit.max(1))),
    })
}

pub async fn comments(song_id: &str, page: u64, limit: u64) -> AppResult<SongCommentPage> {
    validate_id(song_id, "Kuwo song ID")?;
    validate_page_limit(page, limit)?;
    let response = request(build_comments_request(song_id, page, limit)).await?;
    let body: CommentResponse = parse_json_or_string(&response.body)?;
    map_comments(body, page, limit, false)
}

pub async fn hot_comments(song_id: &str, page: u64, limit: u64) -> AppResult<SongCommentPage> {
    validate_id(song_id, "Kuwo song ID")?;
    validate_page_limit(page, limit)?;
    let response = request(build_hot_comments_request(song_id, page, limit)).await?;
    let body: CommentResponse = parse_json_or_string(&response.body)?;
    map_comments(body, page, limit, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_request_preserves_kuwo_wire_parameters() {
        let request = build_search_request("周杰伦", 2, 30);
        assert_eq!(request.url, SEARCH_URL);
        assert!(request.query.contains(&("pn".to_owned(), "1".to_owned())));
        assert!(request.query.contains(&("rn".to_owned(), "30".to_owned())));
        assert!(
            request
                .query
                .contains(&("issubtitle".to_owned(), "1".to_owned()))
        );
    }

    #[test]
    fn maps_search_fixture_and_quality_metadata() {
        let body = r#"{"TOTAL":"1","abslist":[{"MUSICRID":"MUSIC_42","SONGNAME":"A%20B","ARTIST":"Singer","ALBUM":"Album","ALBUMID":"9","DURATION":"03:12","web_albumpic_short":"a/b.jpg","N_MINFO":"level:flac,bitrate:2000,format:flac,size:40M"}]}"#;
        let parsed: SearchResponse = serde_json::from_str(body).unwrap();
        let song = map_search_song(parsed.songs.into_iter().next().unwrap());
        assert_eq!(song.id, "42");
        assert_eq!(song.duration, 192.0);
        assert_eq!(song.name, "A B");
        assert_eq!(
            song.lx.unwrap().types.unwrap()[0].quality,
            AudioQuality::Flac
        );
    }

    #[test]
    fn maps_comments_and_calculates_pages() {
        let body: CommentResponse = serde_json::from_str(r#"{"code":"200","comments_counts":"21","comments":[{"id":1,"msg":"hello","time":1700000000,"u_name":"u","u_id":2,"like_num":3}]}"#).unwrap();
        let page = map_comments(body, 1, 20, false).unwrap();
        assert_eq!(page.total, 21);
        assert_eq!(page.max_page, 2);
        assert_eq!(page.comments[0].user.name, "u");
    }

    #[test]
    fn rejects_non_success_comment_code() {
        let body: CommentResponse = serde_json::from_str(r#"{"code":"500"}"#).unwrap();
        assert!(matches!(
            map_comments(body, 1, 20, false),
            Err(AppError::Network(_))
        ));
    }

    #[test]
    fn url_request_keeps_quality_and_rejects_unsupported_values() {
        let request = build_url_request("42", &AudioQuality::K320).unwrap();
        assert_eq!(request.url, URL_ENDPOINT);
        assert!(
            request
                .query
                .contains(&("rid".to_owned(), "MUSIC_42".to_owned()))
        );
        assert!(
            request
                .query
                .contains(&("format".to_owned(), "mp3h".to_owned()))
        );
        assert!(matches!(
            build_url_request("42", &AudioQuality::Atmos),
            Err(AppError::Platform(_))
        ));
    }

    #[test]
    fn url_response_fixture_returns_the_direct_url_and_rejects_empty_body() {
        assert_eq!(
            parse_url_response(b"https://cdn.example.test/song.flac\n").unwrap(),
            "https://cdn.example.test/song.flac"
        );
        assert!(matches!(parse_url_response(b""), Err(AppError::Network(_))));
        assert!(matches!(
            parse_url_response(b"NO_SONG"),
            Err(AppError::Network(_))
        ));
    }

    #[test]
    fn playlist_fixture_maps_songs_and_page_metadata() {
        let body: PlaylistResponse = serde_json::from_str(
            r#"{"result":"ok","title":"Mix","pic":"//img.test/mix.jpg","total":"2","pn":"0","rn":"2","musiclist":[{"id":"1","name":"A","artist":"Singer","album":"Album","albumid":"9","duration":"01:02","N_MINFO":"level:flac,bitrate:320,format:mp3,size:5M"}]}"#,
        )
        .unwrap();
        assert_eq!(body.result, "ok");
        let song = map_playlist_song(body.musiclist.into_iter().next().unwrap());
        assert_eq!(song.duration, 62.0);
        assert_eq!(song.id, "1");
        assert_eq!(song.cover.as_deref(), Some("https://img.test/mix.jpg"));
        assert_eq!(
            song.lx.unwrap().types.unwrap()[0].quality,
            AudioQuality::K320
        );
    }

    #[test]
    fn catalogue_fixtures_map_recommendations_tags_and_singers() {
        let envelope: PlaylistEnvelope = serde_json::from_str(
            r#"{"code":200,"data":{"pn":1,"rn":36,"total":1,"data":[{"playlistid":"p1","name":"精选","nickname":"u","pic":"/p.jpg","songnum":3,"playcnt":"1.2万"}]}}"#,
        )
        .unwrap();
        let data = envelope.data.unwrap();
        let playlist = recommend_playlist(data.data.into_iter().next().unwrap());
        assert_eq!(playlist.id, "p1");
        assert_eq!(playlist.play_count, Some(12_000));

        let tags: TagEnvelope = serde_json::from_str(
            r#"{"code":200,"data":[{"id":10,"name":"风格","data":[{"id":3,"digest":10000,"name":"流行"}]}]}"#,
        )
        .unwrap();
        assert_eq!(tags.data[0].data[0].name, "流行");

        let singers: SingerSearchResponse = serde_json::from_str(
            r#"{"TOTAL":"1","abslist":[{"ARTISTID":"7","ARTIST":"歌手","PIC":"/a.jpg","MUSICNUM":"8"}]}"#,
        )
        .unwrap();
        let singer = &singers.singers[0];
        assert_eq!(value_string(&singer.id), "7");
        assert_eq!(singer.name, "歌手");
    }

    #[test]
    fn invalid_catalogue_inputs_fail_at_the_boundary() {
        assert!(matches!(
            build_playlist_request("", 1, 20),
            Err(AppError::InvalidInput(_))
        ));
        assert!(matches!(
            build_toplist_request("93", 0, 20),
            Err(AppError::InvalidInput(_))
        ));
        assert!(matches!(
            build_singer_search_request("", 1, 20),
            Err(AppError::InvalidInput(_))
        ));
        assert_eq!(
            detail_page_url("42").unwrap(),
            "https://www.kuwo.cn/play_detail/42"
        );
        assert_eq!(
            playlist_page_url("digest-8__99").unwrap(),
            "https://www.kuwo.cn/playlist_detail/99"
        );
    }
}
