//! Migu MRC/LRC lyric provider and MRC TEA decoder.

use serde::Deserialize;

use crate::error::{AppError, AppResult};
use crate::lyrics::parse::{LyricsResult, parse_lrc, parse_yrc};
use crate::model::lyrics_comments::SongCommentPage;
use crate::model::song::Song;
use crate::music_api::http::{HttpRequest, request_text};
use crate::music_api::migu;

const REFERER: &str = "https://app.c.nf.migu.cn/";
const USER_AGENT: &str = "Mozilla/5.0 (Linux; Android 5.1.1; Nexus 6 Build/LYZ28E) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/59.0.3071.115 Mobile Safari/537.36";
const CHANNEL: &str = "0146921";
const DELTA: i64 = 2_654_435_769;
const KEY: [i64; 9] = [
    27_303_562_373_562_475,
    18_014_862_372_307_051,
    22_799_692_160_172_081,
    34_058_940_340_699_235,
    30_962_724_108_608_957,
    27_303_523_720_101_991,
    27_303_523_720_101_998,
    31_244_139_033_526_382,
    28_992_395_054_481_524,
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MiguLyricSource {
    pub mrc_url: Option<String>,
    pub lrc_url: Option<String>,
    pub trc_url: Option<String>,
}

#[derive(Deserialize, Default)]
struct InfoResponse {
    #[serde(default)]
    code: String,
    #[serde(default)]
    data: Option<InfoData>,
}

#[derive(Deserialize, Default)]
struct InfoData {
    #[serde(default)]
    resource: Vec<InfoSong>,
}

#[derive(Deserialize, Default)]
struct InfoSong {
    #[serde(default, rename = "mrcUrl")]
    mrc_url: Option<String>,
    #[serde(default, rename = "lrcUrl")]
    lrc_url: Option<String>,
    #[serde(default, rename = "trcUrl")]
    trc_url: Option<String>,
}

fn read_hex_words(data: &str) -> AppResult<Vec<u64>> {
    if data.len() < 32 {
        return Ok(Vec::new());
    }
    let mut words = Vec::with_capacity(data.len() / 16);
    for chunk in data.as_bytes().as_chunks::<16>().0 {
        let text =
            std::str::from_utf8(chunk).map_err(|error| AppError::Parse(error.to_string()))?;
        words.push(
            u64::from_str_radix(text, 16)
                .map_err(|error| AppError::Parse(format!("Invalid Migu MRC hex: {error}")))?,
        );
    }
    Ok(words)
}

/// Decrypts Migu's hex-encoded 64-bit TEA stream into UTF-16LE text.
pub fn decrypt_mrc(data: &str) -> AppResult<String> {
    if data.len() < 32 {
        return Ok(data.to_owned());
    }
    let words = read_hex_words(data)?;
    let mut words = words
        .into_iter()
        .map(|word| word as i64)
        .collect::<Vec<_>>();
    let length = words.len();
    if length == 0 {
        return Ok(String::new());
    }
    let mut y = words[0];
    let mut sum = ((6 + 52 / length as i64) as i64).wrapping_mul(DELTA);
    while sum != 0 {
        let e = ((sum >> 2) & 3) as usize;
        for index in (1..length).rev() {
            let previous = words[index - 1];
            let key_index = ((3 & index) ^ e) as usize;
            let mix = ((y ^ sum).wrapping_add(previous ^ KEY[key_index]))
                ^ (((previous >> 5) ^ y.wrapping_shl(2))
                    .wrapping_add((y >> 3) ^ previous.wrapping_shl(4)));
            words[index] = words[index].wrapping_sub(mix);
            y = words[index];
        }
        let last = words[length - 1];
        let mix = ((KEY[e] ^ last).wrapping_add(y ^ sum))
            ^ (((last >> 5) ^ y.wrapping_shl(2)).wrapping_add((y >> 3) ^ last.wrapping_shl(4)));
        words[0] = words[0].wrapping_sub(mix);
        y = words[0];
        sum = sum.wrapping_sub(DELTA);
    }

    let mut bytes = Vec::with_capacity(words.len() * 8);
    for word in words {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    let units = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
        .collect::<Vec<_>>();
    Ok(String::from_utf16_lossy(&units)
        .trim_end_matches('\0')
        .to_owned())
}

fn line_timestamp(milliseconds: u64) -> String {
    let minutes = milliseconds / 60_000;
    let seconds = (milliseconds % 60_000) / 1_000;
    let fraction = milliseconds % 1_000;
    format!("{minutes:02}:{seconds:02}.{fraction:03}")
}

/// Converts Migu MRC line/word timestamps to standard LRC for the shared parser.
pub fn mrc_to_lrc(text: &str) -> String {
    let mut lines = Vec::new();
    for raw_line in text.replace('\r', "").lines() {
        let Some(rest) = raw_line.strip_prefix('[') else {
            continue;
        };
        let Some(close) = rest.find(']') else {
            continue;
        };
        let Some((start, _duration)) = rest[..close].split_once(',') else {
            continue;
        };
        let Ok(start) = start.parse::<u64>() else {
            continue;
        };
        let words = &rest[close + 1..];
        let mut plain = String::new();
        let mut cursor = 0;
        while let Some(relative) = words[cursor..].find('(') {
            let marker_start = cursor + relative;
            plain.push_str(&words[cursor..marker_start]);
            let Some(marker_end_relative) = words[marker_start..].find(')') else {
                break;
            };
            cursor = marker_start + marker_end_relative + 1;
        }
        plain.push_str(&words[cursor..]);
        let plain = plain.trim();
        if !plain.is_empty() {
            lines.push(format!("[{}]{}", line_timestamp(start), plain));
        }
    }
    lines.join("\n")
}

pub fn parse_mrc_lyrics(text: &str) -> Option<LyricsResult> {
    let mut yrc_lines = Vec::new();
    for raw_line in text.replace('\r', "").lines() {
        let Some(rest) = raw_line.strip_prefix('[') else {
            continue;
        };
        let Some(close) = rest.find(']') else {
            continue;
        };
        let Some((line_start, line_duration)) = rest[..close].split_once(',') else {
            continue;
        };
        let (Ok(line_start), Ok(line_duration)) =
            (line_start.parse::<u64>(), line_duration.parse::<u64>())
        else {
            continue;
        };
        let words = &rest[close + 1..];
        let mut cursor = 0;
        let mut parsed_words = String::new();
        while let Some(relative) = words[cursor..].find('(') {
            let marker_start = cursor + relative;
            parsed_words.push_str(&words[cursor..marker_start]);
            let Some(marker_end_relative) = words[marker_start..].find(')') else {
                break;
            };
            let marker_end = marker_start + marker_end_relative;
            let marker = &words[marker_start + 1..marker_end];
            let mut values = marker.split(',');
            let (Some(start), Some(duration)) = (values.next(), values.next()) else {
                cursor = marker_end + 1;
                continue;
            };
            let (Ok(start), Ok(duration)) = (start.parse::<u64>(), duration.parse::<u64>()) else {
                cursor = marker_end + 1;
                continue;
            };
            let word_start = start.saturating_sub(line_start);
            parsed_words.push_str(&format!("({word_start},{duration},0)"));
            cursor = marker_end + 1;
        }
        parsed_words.push_str(&words[cursor..]);
        if !parsed_words.trim().is_empty() {
            yrc_lines.push(format!("[{line_start},{line_duration}]{parsed_words}"));
        }
    }
    if yrc_lines.is_empty() {
        return parse_lrc(Some(&mrc_to_lrc(text)), None, None, &[]);
    }
    let parsed = parse_yrc(Some(&yrc_lines.join("\n")), None, None, None);
    if parsed
        .as_ref()
        .is_some_and(|lyrics| !lyrics.original.is_empty())
    {
        parsed
    } else {
        parse_lrc(Some(&mrc_to_lrc(text)), None, None, &[])
    }
}

fn lyric_request(url: &str) -> HttpRequest {
    HttpRequest::get(url)
        .header("referer", REFERER)
        .header("user-agent", USER_AGENT)
        .header("channel", CHANNEL)
}

pub async fn fetch_source(source: &MiguLyricSource) -> AppResult<Option<LyricsResult>> {
    if let Some(url) = source.mrc_url.as_deref()
        && let Ok(encrypted) = request_text(lyric_request(url)).await
        && let Ok(decoded) = decrypt_mrc(&encrypted)
        && let Some(mut lyrics) = parse_mrc_lyrics(&decoded)
    {
        if let Some(url) = source.trc_url.as_deref()
            && let Ok(translation) = request_text(lyric_request(url)).await
            && let Some(translated) = parse_lrc(Some(&translation), None, None, &[])
            && !translated.original.is_empty()
        {
            lyrics.translated = Some(translated.original);
        }
        return Ok(Some(lyrics));
    }
    let Some(url) = source.lrc_url.as_deref() else {
        return Ok(None);
    };
    let lyric = request_text(lyric_request(url)).await?;
    let translated = match source.trc_url.as_deref() {
        Some(url) => request_text(lyric_request(url)).await.ok(),
        None => None,
    };
    Ok(parse_lrc(Some(&lyric), translated.as_deref(), None, &[]))
}

/// Resolves a Migu song id to its lyric URLs and fetches the best available lyric.
pub async fn lyrics(song_id: &str) -> AppResult<Option<LyricsResult>> {
    let response = request_text(
        HttpRequest::new(
            crate::music_api::http::HttpMethod::Post,
            "https://c.musicapp.migu.cn/MIGUM2.0/v1.0/content/resourceinfo.do",
        )
        .query("resourceType", "2")
        .header("content-type", "application/x-www-form-urlencoded")
        .body(
            format!(
                "resourceId={}",
                url::form_urlencoded::byte_serialize(song_id.as_bytes()).collect::<String>()
            )
            .into_bytes(),
        ),
    )
    .await?;
    let body: InfoResponse =
        serde_json::from_str(&response).map_err(|error| AppError::Parse(error.to_string()))?;
    if body.code != "000000" {
        return Err(AppError::Network(format!(
            "Migu lyric info failed: {}",
            body.code
        )));
    }
    let Some(info) = body.data.and_then(|data| data.resource.into_iter().next()) else {
        return Ok(None);
    };
    fetch_source(&MiguLyricSource {
        mrc_url: info.mrc_url,
        lrc_url: info.lrc_url,
        trc_url: info.trc_url,
    })
    .await
}

pub async fn fetch_lyrics(song: &Song) -> AppResult<Option<LyricsResult>> {
    let source = song
        .lx
        .as_ref()
        .map(|meta| MiguLyricSource {
            mrc_url: meta.mrc_url.clone(),
            lrc_url: meta.lrc_url.clone(),
            trc_url: meta.trc_url.clone(),
        })
        .unwrap_or_default();
    if source.mrc_url.is_some() || source.lrc_url.is_some() {
        return fetch_source(&source).await;
    }
    lyrics(
        song.lx
            .as_ref()
            .and_then(|meta| meta.copyright_id.as_deref())
            .unwrap_or(&song.id),
    )
    .await
}

pub async fn fetch_comments(
    song: &Song,
    page: u64,
    limit: u64,
    cursor: Option<&str>,
) -> AppResult<SongCommentPage> {
    let id = song
        .lx
        .as_ref()
        .and_then(|meta| meta.song_id.as_deref())
        .or_else(|| song.lx.as_ref().and_then(|meta| meta.songmid.as_deref()))
        .unwrap_or(&song.id);
    migu::comments(id, page, limit, cursor).await
}

pub async fn fetch_hot_comments(song: &Song, page: u64, limit: u64) -> AppResult<SongCommentPage> {
    let id = song
        .lx
        .as_ref()
        .and_then(|meta| meta.song_id.as_deref())
        .or_else(|| song.lx.as_ref().and_then(|meta| meta.songmid.as_deref()))
        .unwrap_or(&song.id);
    migu::hot_comments(id, page, limit).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_mrc_payload_is_left_unchanged() {
        assert_eq!(decrypt_mrc("plain lrc").unwrap(), "plain lrc");
    }

    #[test]
    fn converts_mrc_lines_and_removes_word_markers() {
        let lrc = mrc_to_lrc("[61000,1000](61000,300)Hel(61300,300)lo");
        assert_eq!(lrc, "[01:01.000]Hello");
        let parsed = parse_mrc_lyrics("[61000,1000](61000,300)Hel(61300,300)lo").unwrap();
        assert_eq!(parsed.original[0].words.len(), 2);
        assert_eq!(parsed.original[0].words[0].text, "Hel");
        assert!(parsed.is_word_by_word);
    }

    #[test]
    fn migu_headers_preserve_vendor_contract() {
        let request = lyric_request("https://example.invalid/lyric");
        assert!(
            request
                .headers
                .contains(&("referer".to_owned(), REFERER.to_owned()))
        );
        assert!(
            request
                .headers
                .contains(&("channel".to_owned(), CHANNEL.to_owned()))
        );
    }
}
