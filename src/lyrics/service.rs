//! Unified lyric and comment resolution across the five platform providers.
//!
//! `playerStore.loadLyricsForSong` and the comment panel used to dispatch to
//! per-platform source modules.  This module owns that dispatch for the Rust
//! port so the playback runtime and UI call one stable entry point.
//!
//! Local songs never hit the network: they use the embedded/external lyric
//! already collected by the local-music scanner (`song.lrc`).  Online songs
//! dispatch by platform; a provider failure maps to `None`/empty comments so
//! lyrics never block playback, matching the legacy behaviour.

use serde_json::Value;

use crate::error::AppResult;
use crate::lyrics::parse::{LyricsResult, parse_lrc};
use crate::lyrics::providers;
use crate::model::lyrics_comments::SongCommentPage;
use crate::model::song::{Song, SongPlatform};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResolvedLyrics {
    pub lyrics: Option<LyricsResult>,
    pub raw_lrc: Option<String>,
}

/// Remembered NetEase lyric session/cookie used by the EAPI lyric provider.
#[derive(Clone, Debug, Default)]
pub struct NeteaseLyricContext {
    pub session: Option<providers::netease::NeteaseLyricSession>,
    pub cookie: Option<String>,
}

impl NeteaseLyricContext {
    pub fn session_for(&self, request_id: String) -> providers::netease::NeteaseLyricSession {
        if let Some(session) = &self.session {
            return session.clone();
        }
        providers::netease::NeteaseLyricSession {
            client_sign: "00:00:00:00:00:00@@@AAAAAAAA@@@@@@0000000000000000000000000000000000000000000000000000000000000000".to_owned(),
            device_id: "00000000000000000000000000000000".to_owned(),
            request_id,
            cookie: self.cookie.clone().unwrap_or_default(),
        }
    }
}

/// Resolve lyrics for a song.
///
/// * Local: parse the embedded `song.lrc`; missing/empty returns `None`.
/// * Online: dispatch to the platform provider.  Provider errors are returned
///   as `Ok(None)` only when the legacy behaviour ignores that error; transport
///   failures in providers are already mapped by each provider, so this
///   function surfaces `AppResult` so callers can log while keeping playback.
pub async fn resolve_lyrics(
    song: &Song,
    netease_context: &NeteaseLyricContext,
) -> AppResult<ResolvedLyrics> {
    if song.platform == SongPlatform::Local {
        let raw = song.lrc.clone().filter(|value| !value.trim().is_empty());
        let lyrics = raw
            .as_deref()
            .and_then(|text| parse_lrc(Some(text), None, None, &[]));
        return Ok(ResolvedLyrics {
            lyrics,
            raw_lrc: raw,
        });
    }
    let lyrics = match song.platform {
        SongPlatform::Netease => {
            let id = numeric_id(song).unwrap_or_default();
            if id.is_empty() {
                None
            } else {
                let request_id = chrono::Utc::now().timestamp_millis().to_string();
                let session = netease_context.session_for(request_id);
                providers::netease::fetch_lyrics(&id, &session)
                    .await
                    .unwrap_or(None)
            }
        }
        SongPlatform::Qq => providers::qq::fetch_lyrics(song).await.unwrap_or(None),
        SongPlatform::Kuwo => providers::kuwo::fetch_lyrics(song).await.unwrap_or(None),
        SongPlatform::Kugou => {
            let Some(query) = kugou_query(song) else {
                return Ok(ResolvedLyrics::default());
            };
            providers::kugou::fetch_lyrics(&query).await.unwrap_or(None)
        }
        SongPlatform::Migu => providers::migu::fetch_lyrics(song).await.unwrap_or(None),
        SongPlatform::Local => unreachable!(),
    };
    let raw_lrc = lyrics.as_ref().map(lyrics_result_to_lrc);
    Ok(ResolvedLyrics { lyrics, raw_lrc })
}

fn numeric_id(song: &Song) -> Option<String> {
    let id = song
        .lx
        .as_ref()
        .and_then(|meta| meta.song_id.as_deref().or(meta.songmid.as_deref()))
        .unwrap_or(song.id.as_str())
        .trim();
    (!id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit())).then(|| id.to_owned())
}

fn kugou_query(song: &Song) -> Option<providers::kugou::KugouLyricQuery> {
    let meta = song.lx.as_ref();
    let hash = meta
        .and_then(|meta| meta.hash.clone())
        .unwrap_or_else(|| song.id.clone());
    let duration_ms = meta
        .and_then(|meta| meta.interval.clone())
        .and_then(|interval| parse_interval_ms(&interval))
        .unwrap_or_else(|| (song.duration.max(0.0) * 1000.0).round() as u64);
    providers::kugou::KugouLyricQuery::new(
        song.name.clone(),
        song.artist.clone(),
        hash,
        meta.and_then(|meta| meta.song_id.clone()),
        duration_ms,
    )
    .ok()
}

fn parse_interval_ms(value: &str) -> Option<u64> {
    let (minutes, rest) = value.trim().split_once(':')?;
    let minutes = minutes.parse::<u64>().ok()?;
    let seconds = rest.split('.').next()?.parse::<u64>().ok()?;
    Some((minutes * 60 + seconds) * 1000)
}

/// Flatten a `LyricsResult` back into an LRC string (used for persistence and
/// the download finalizer's external `.lrc` file).
pub fn lyrics_result_to_lrc(result: &LyricsResult) -> String {
    let mut out = String::new();
    for line in &result.original {
        let minutes = line.start / 60_000;
        let seconds = (line.start % 60_000) / 1000;
        let millis = line.start % 1000;
        let text = line
            .words
            .iter()
            .map(|word| word.text.as_str())
            .collect::<String>();
        out.push_str(&format!("[{minutes:02}:{seconds:02}.{millis:03}]{text}\n"));
    }
    out
}

/// Fetch a page of comments for a song.  Provider failures degrade to an empty
/// page with `total = 0` so the comment panel shows an empty state instead of
/// breaking the page.
pub async fn resolve_comments(song: &Song, page: u64, limit: u64, hot: bool) -> SongCommentPage {
    let limit = limit.max(1);
    let page = page.max(1);
    let result = if song.platform == SongPlatform::Local {
        None
    } else {
        let request =
            crate::music_api::providers::ProviderCommentsRequest::new(song, page, limit, hot, None);
        request.ok().map(|request| async move {
            crate::music_api::providers::PlatformProvider
                .comments(&request)
                .await
        })
    };
    let result = match result {
        Some(future) => Some(future.await),
        None => None,
    };
    result
        .and_then(|result| result.ok())
        .unwrap_or_else(|| SongCommentPage {
            source: crate::model::song::LxSourcePlatform::Wy,
            comments: Vec::new(),
            total: 0,
            page,
            limit,
            max_page: 0,
        })
}

/// Serialize the lyric data shape the UI expects (`lyric`, `tlyric`, `rlyric`,
/// `lxlyric`).
pub fn lyric_data_value(result: &LyricsResult) -> Value {
    serde_json::json!({
        "lyric": lyrics_result_to_lrc(result),
        "tlyric": result.translated.as_deref().map(translated_to_lrc),
        "rlyric": result.romanization.as_deref().map(translated_to_lrc),
    })
}

fn translated_to_lrc(lines: &[crate::lyrics::parse::LyricsLine]) -> String {
    lines
        .iter()
        .map(|line| {
            let minutes = line.start / 60_000;
            let seconds = (line.start % 60_000) / 1000;
            let text = line
                .words
                .iter()
                .map(|word| word.text.as_str())
                .collect::<String>();
            format!("[{minutes:02}:{seconds:02}.000]{text}")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local_song(lrc: Option<&str>) -> Song {
        Song {
            id: "local-1".to_owned(),
            name: "Local".to_owned(),
            artist: "Artist".to_owned(),
            artists: None,
            album: "Album".to_owned(),
            album_id: None,
            duration: 10.0,
            cover: None,
            url: None,
            lrc: lrc.map(str::to_owned),
            platform: SongPlatform::Local,
            quality: None,
            lx: None,
            local_path: Some("/tmp/a.mp3".to_owned()),
            local_folder: None,
            local_file_size: None,
            local_modified_at: None,
            local_track_no: None,
            local_disc_no: None,
            replay_gain: None,
        }
    }

    #[test]
    fn local_song_uses_embedded_lyrics_without_network() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let resolved = runtime
            .block_on(resolve_lyrics(
                &local_song(Some("[00:01.00]hello")),
                &NeteaseLyricContext::default(),
            ))
            .unwrap();
        let lyrics = resolved.lyrics.unwrap();
        assert_eq!(lyrics.original[0].words[0].text, "hello");
        assert!(resolved.raw_lrc.unwrap().contains("hello"));

        let empty = runtime
            .block_on(resolve_lyrics(
                &local_song(None),
                &NeteaseLyricContext::default(),
            ))
            .unwrap();
        assert!(empty.lyrics.is_none());
        assert!(empty.raw_lrc.is_none());
    }

    #[test]
    fn lrc_flattening_round_trips_through_parse_lrc() {
        let parsed =
            parse_lrc(Some("[00:01.25]first\n[00:03.500]second"), None, None, &[]).unwrap();
        let lrc = lyrics_result_to_lrc(&parsed);
        let reparsed = parse_lrc(Some(&lrc), None, None, &[]).unwrap();
        assert_eq!(reparsed.original[0].start, parsed.original[0].start);
        assert_eq!(reparsed.original[1].start, parsed.original[1].start);
        assert_eq!(reparsed.original[1].words[0].text, "second");
        let value = lyric_data_value(&parsed);
        assert!(value["lyric"].as_str().unwrap().contains("second"));
        assert!(value["tlyric"].is_null());
    }

    #[test]
    fn interval_and_kugou_query_use_lx_metadata() {
        assert_eq!(parse_interval_ms("3:35"), Some(215_000));
        let mut song = local_song(None);
        song.platform = SongPlatform::Kugou;
        song.lx = Some(crate::model::song::LxSongMeta {
            source: crate::model::song::LxSourcePlatform::Kg,
            songmid: None,
            song_id: Some("audio-id".to_owned()),
            album_id: None,
            album_mid: None,
            str_media_mid: None,
            hash: Some("hash-1".to_owned()),
            copyright_id: None,
            lrc_url: None,
            mrc_url: None,
            trc_url: None,
            interval: Some("3:35".to_owned()),
            album_name: None,
            img: None,
            types: None,
            quality_details: None,
        });
        let query = kugou_query(&song).unwrap();
        assert_eq!(query.hash, "hash-1");
        assert_eq!(query.duration_ms, 215_000);
        assert_eq!(query.audio_id.as_deref(), Some("audio-id"));
    }

    #[test]
    fn local_song_comments_degrade_to_an_empty_page() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let page = runtime.block_on(resolve_comments(&local_song(None), 2, 20, false));
        assert!(page.comments.is_empty());
        assert_eq!(page.total, 0);
        assert_eq!(page.page, 2);
        assert_eq!(page.limit, 20);
    }
}
