//! Kuwo lyric provider.
//!
//! Kuwo's lyric endpoint returns a small `tp=content` envelope followed by a
//! zlib-deflate payload.  `lrcx=1` adds base64 and the `yeelion` XOR layer;
//! ordinary lyrics are GB18030 encoded.

use std::io::Read;

use base64::{Engine, engine::general_purpose::STANDARD};
use encoding_rs::GB18030;
use flate2::read::{DeflateDecoder, ZlibDecoder};
use serde::Deserialize;

use crate::error::{AppError, AppResult};
use crate::lyrics::parse::{LyricsResult, parse_lrc};
use crate::model::lyrics_comments::SongCommentPage;
use crate::model::song::Song;
use crate::music_api::http::{HttpRequest, request};
use crate::music_api::kuwo;

const URL: &str = "https://newlyric.kuwo.cn/newlyric.lrc";
const LEGACY_URL: &str = "https://m.kuwo.cn/newh5/singles/songinfoandlrc";
const KEY: &[u8] = b"yeelion";

#[derive(Deserialize, Default)]
struct LegacyResponse {
    #[serde(default)]
    data: Option<LegacyData>,
}

#[derive(Deserialize, Default)]
struct LegacyData {
    #[serde(default)]
    lrclist: Vec<LegacyLine>,
    #[serde(default)]
    songinfo: Option<LegacySongInfo>,
}

#[derive(Deserialize, Default)]
struct LegacyLine {
    #[serde(default, rename = "lineLyric")]
    text: String,
    #[serde(default)]
    time: serde_json::Value,
}

#[derive(Deserialize, Default)]
struct LegacySongInfo {
    #[serde(default, rename = "songName")]
    name: String,
    #[serde(default)]
    artist: String,
    #[serde(default)]
    album: String,
}

fn xor_key(data: &mut [u8]) {
    for (index, byte) in data.iter_mut().enumerate() {
        *byte ^= KEY[index % KEY.len()];
    }
}

fn validate_song_id(song_id: &str) -> AppResult<()> {
    if song_id.trim().is_empty() {
        return Err(AppError::InvalidInput(
            "Kuwo song ID is required".to_owned(),
        ));
    }
    Ok(())
}

fn decode_deflate(payload: &[u8]) -> AppResult<Vec<u8>> {
    let mut output = Vec::new();
    let zlib_result = ZlibDecoder::new(payload).read_to_end(&mut output);
    if zlib_result.is_ok() {
        return Ok(output);
    }
    output.clear();
    DeflateDecoder::new(payload)
        .read_to_end(&mut output)
        .map_err(|error| AppError::Parse(format!("Invalid Kuwo lyric compression: {error}")))?;
    Ok(output)
}

fn decode_gb18030(bytes: &[u8]) -> String {
    GB18030.decode(bytes).0.into_owned()
}

/// Builds the raw Kuwo request.  The endpoint expects a bare base64 query
/// value, so it is deliberately kept in the URL rather than as a named pair.
pub fn build_lyric_request(song_id: &str, lyricx: bool) -> HttpRequest {
    let mut plain = format!("user=12345,web,web,web&requester=localhost&req=1&rid=MUSIC_{song_id}");
    if lyricx {
        plain.push_str("&lrcx=1");
    }
    let mut encoded = Vec::with_capacity(plain.len() * 2);
    for (index, byte) in plain.bytes().enumerate() {
        let value = byte ^ KEY[index % KEY.len()];
        encoded.extend_from_slice(&(value as u16).to_le_bytes());
    }
    let query = STANDARD.encode(encoded);
    HttpRequest::get(format!("{URL}?{query}"))
}

/// Decodes a raw Kuwo response body, preserving both normal and lyricx modes.
pub fn decode_lyric_payload(raw: &[u8], lyricx: bool) -> AppResult<String> {
    if !raw.starts_with(b"tp=content") {
        return Err(AppError::Parse(
            "Kuwo lyric envelope is missing tp=content".to_owned(),
        ));
    }
    let separator = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| AppError::Parse("Kuwo lyric envelope has no body separator".to_owned()))?;
    let decoded = decode_deflate(&raw[separator + 4..])?;
    if !lyricx {
        return Ok(decode_gb18030(&decoded));
    }
    let base64_text =
        String::from_utf8(decoded).map_err(|error| AppError::Parse(error.to_string()))?;
    let mut lyricx = STANDARD
        .decode(base64_text.trim())
        .map_err(|error| AppError::Parse(format!("Invalid Kuwo lyricx base64: {error}")))?;
    xor_key(&mut lyricx);
    Ok(decode_gb18030(&lyricx))
}

fn strip_word_markers(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut cursor = 0;
    while let Some(relative) = text[cursor..].find('<') {
        let start = cursor + relative;
        result.push_str(&text[cursor..start]);
        let Some(end) = text[start..].find('>') else {
            result.push_str(&text[start..]);
            break;
        };
        let end = start + end;
        let marker = &text[start + 1..end];
        if marker.split(',').count() < 2
            || !marker
                .split(',')
                .all(|part| part.trim().parse::<f64>().is_ok())
        {
            result.push_str(&text[start..=end]);
        }
        cursor = end + 1;
    }
    if cursor < text.len() {
        result.push_str(&text[cursor..]);
    }
    result
}

/// Parses decoded Kuwo LRC text into the shared lyrics representation.
pub fn parse_lyric_text(text: &str) -> Option<LyricsResult> {
    let text = strip_word_markers(text);
    let mut original = Vec::new();
    let mut translated = Vec::new();
    let mut timestamps = std::collections::BTreeSet::new();

    for line in text.lines() {
        let trimmed = line.trim();
        let mut cursor = 0;
        let mut line_timestamps = Vec::new();
        while let Some(rest) = trimmed
            .get(cursor..)
            .and_then(|rest| rest.strip_prefix('['))
        {
            let Some(close) = rest.find(']') else { break };
            let timestamp = &rest[..close];
            if !timestamp.contains(':') {
                break;
            }
            line_timestamps.push(timestamp.to_owned());
            cursor += close + 2;
        }
        if line_timestamps.is_empty() {
            original.push(trimmed.to_owned());
            continue;
        }

        let lyric = trimmed.get(cursor..).unwrap_or_default();
        for timestamp in line_timestamps {
            let line = format!("[{timestamp}]{lyric}");
            if timestamps.insert(timestamp) {
                original.push(line);
            } else {
                translated.push(line);
            }
        }
    }

    parse_lrc(
        Some(&original.join("\n")),
        (!translated.is_empty())
            .then(|| translated.join("\n"))
            .as_deref(),
        None,
        &[],
    )
}

fn format_legacy_time(value: &serde_json::Value) -> Option<String> {
    let seconds = value
        .as_f64()
        .or_else(|| value.as_str().and_then(|s| s.parse().ok()))?;
    if !seconds.is_finite() {
        return None;
    }
    let minutes = (seconds / 60.0).floor() as u64;
    let remaining = seconds - minutes as f64 * 60.0;
    Some(format!("{minutes:02}:{remaining:05.2}"))
}

fn legacy_to_lrc(data: LegacyData) -> Option<String> {
    if data.lrclist.is_empty() {
        return None;
    }
    let mut lines = Vec::new();
    if let Some(info) = data.songinfo {
        if !info.name.is_empty() {
            lines.push(format!("[ti:{}]", info.name));
        }
        if !info.artist.is_empty() {
            lines.push(format!("[ar:{}]", info.artist));
        }
        if !info.album.is_empty() {
            lines.push(format!("[al:{}]", info.album));
        }
    }
    lines.push("[by:]".to_owned());
    lines.push("[offset:0]".to_owned());
    lines.extend(data.lrclist.into_iter().filter_map(|line| {
        let time = format_legacy_time(&line.time)?;
        let text = line.text.trim();
        (!text.is_empty()).then(|| format!("[{time}]{text}"))
    }));
    (lines.len() > 2).then(|| lines.join("\n"))
}

async fn fetch_direct(song_id: &str, lyricx: bool) -> AppResult<Option<LyricsResult>> {
    let response = request(build_lyric_request(song_id, lyricx)).await?;
    if response.body.is_empty() {
        return Ok(None);
    }
    let text = decode_lyric_payload(&response.body, lyricx)?;
    Ok(parse_lyric_text(&text))
}

async fn fetch_legacy(song_id: &str) -> AppResult<Option<LyricsResult>> {
    let response = request(HttpRequest::get(LEGACY_URL).query("musicId", song_id)).await?;
    let body: LegacyResponse = serde_json::from_slice(&response.body)
        .map_err(|error| AppError::Parse(error.to_string()))?;
    Ok(body
        .data
        .and_then(legacy_to_lrc)
        .and_then(|lrc| parse_lyric_text(&lrc)))
}

/// Fetches lyricx, plain Kuwo lyrics, then the mobile legacy endpoint.
pub async fn lyrics(song_id: &str) -> AppResult<Option<LyricsResult>> {
    validate_song_id(song_id)?;
    let mut errors = Vec::new();
    for lyricx in [true, false] {
        match fetch_direct(song_id, lyricx).await {
            Ok(Some(lyrics)) => return Ok(Some(lyrics)),
            Ok(None) => {}
            Err(error) => errors.push(error.to_string()),
        }
    }
    match fetch_legacy(song_id).await {
        Ok(result) => Ok(result),
        Err(error) if errors.is_empty() => Err(error),
        Err(error) => Err(AppError::Parse(format!(
            "Kuwo lyrics failed: {}; legacy: {error}",
            errors.join("; ")
        ))),
    }
}

pub async fn fetch_lyrics(song: &Song) -> AppResult<Option<LyricsResult>> {
    let id = song
        .lx
        .as_ref()
        .and_then(|meta| meta.songmid.as_deref())
        .unwrap_or(&song.id);
    lyrics(id).await
}

pub async fn fetch_comments(song: &Song, page: u64, limit: u64) -> AppResult<SongCommentPage> {
    let id = song
        .lx
        .as_ref()
        .and_then(|meta| meta.songmid.as_deref())
        .unwrap_or(&song.id);
    kuwo::comments(id, page, limit).await
}

pub async fn fetch_hot_comments(song: &Song, page: u64, limit: u64) -> AppResult<SongCommentPage> {
    let id = song
        .lx
        .as_ref()
        .and_then(|meta| meta.songmid.as_deref())
        .unwrap_or(&song.id);
    kuwo::hot_comments(id, page, limit).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::ZlibEncoder};
    use std::io::Write;

    fn fixture(text: &[u8]) -> Vec<u8> {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(text).unwrap();
        let compressed = encoder.finish().unwrap();
        [b"tp=content\r\n\r\n".as_slice(), compressed.as_slice()].concat()
    }

    #[test]
    fn request_uses_repeating_yeelion_xor() {
        let request = build_lyric_request("207527604", true);
        assert!(
            request
                .url
                .starts_with("https://newlyric.kuwo.cn/newlyric.lrc?")
        );
        let query = request.url.split('?').nth(1).unwrap();
        let decoded = STANDARD.decode(query).unwrap();
        let text = decoded
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair) as u8)
            .collect::<Vec<_>>();
        let mut plain = text;
        xor_key(&mut plain);
        assert!(String::from_utf8(plain).unwrap().ends_with("&lrcx=1"));
    }

    #[test]
    fn decodes_plain_gb18030_fixture() {
        let text = "[00:01.00]你好";
        let bytes = encoding_rs::GB18030.encode(text).0;
        assert_eq!(decode_lyric_payload(&fixture(&bytes), false).unwrap(), text);
    }

    #[test]
    fn decodes_lyricx_base64_and_xor_fixture() {
        let text = "[00:01.00]<0,500>hello";
        let mut bytes = text.as_bytes().to_vec();
        xor_key(&mut bytes);
        let encoded = STANDARD.encode(bytes);
        let body = fixture(encoded.as_bytes());
        assert_eq!(decode_lyric_payload(&body, true).unwrap(), text);
    }

    #[test]
    fn strips_word_markers_and_maps_duplicate_times_to_translation() {
        let parsed = parse_lyric_text("[00:01.00]Hello\n[00:02.00]World\n[00:02.00]世界").unwrap();
        assert_eq!(parsed.original.len(), 2);
        assert_eq!(parsed.original[1].words[0].text, "World");
        assert_eq!(parsed.translated.as_ref().unwrap()[1].words[0].text, "世界");

        let word_parsed = parse_lyric_text("[00:01.00]<0,500>hello<500,500> world").unwrap();
        assert_eq!(word_parsed.original[0].words[0].text, "hello world");
    }

    #[test]
    fn maps_legacy_fixture_to_lrc_with_metadata_and_seconds() {
        let data: LegacyData = serde_json::from_str(
            r#"{"songinfo":{"songName":"Song","artist":"Singer","album":"Album"},"lrclist":[{"time":1.5,"lineLyric":"hello"},{"time":"62.25","lineLyric":"world"}]}"#,
        )
        .unwrap();
        let lrc = legacy_to_lrc(data).unwrap();
        assert!(lrc.contains("[ti:Song]"));
        assert!(lrc.contains("[00:01.50]hello"));
        assert!(lrc.contains("[01:02.25]world"));
    }

    #[test]
    fn rejects_invalid_lyric_envelope_and_empty_id() {
        assert!(matches!(
            decode_lyric_payload(b"{}", false),
            Err(AppError::Parse(_))
        ));
        assert!(matches!(
            validate_song_id(""),
            Err(AppError::InvalidInput(_))
        ));
    }
}
