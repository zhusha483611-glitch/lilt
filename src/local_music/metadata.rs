use std::fmt::Display;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use chrono::{DateTime, SecondsFormat, Utc};
use lofty::TextEncoding;
use lofty::ape::{ApeItem, ApeTag};
use lofty::file::{AudioFile, FileType, TaggedFileExt};
use lofty::id3::v2::{
    Frame, FrameId, Id3v2Tag, SyncTextContentType, SynchronizedTextFrame, TimestampFormat,
    UnsynchronizedTextFrame,
};
use lofty::mp4::{Mp4Codec, Mp4File};
use lofty::ogg::tag::VorbisComments;
use lofty::picture::Picture;
use lofty::probe::Probe;
use lofty::tag::{ItemKey, ItemValue, Tag, TagItem, TagType};
use sha1::{Digest, Sha1};
use std::borrow::Cow;
use url::Url;

use crate::error::{AppError, AppResult};
use crate::model::local_metadata::{
    LocalSongEmbeddedTags, LocalSongMetadataDetail, LocalSongMetadataUpdatePayload,
};
use crate::model::song::{Song, SongPlatform, SongReplayGain};

const EXTRA_LYRIC_FIELD_TRANSLATION: &str = "LYRICS_TRANSLATION";
const EXTRA_LYRIC_FIELD_ROMANIZED: &str = "LYRICS_ROMANIZED";
const EXTRA_LYRIC_FIELD_WORD_TIMED: &str = "LYRICS_WORD_TIMED";

fn platform_error(error: impl Display) -> AppError {
    AppError::Platform(error.to_string())
}

fn trimmed(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn first_text(tag: Option<&Tag>, key: ItemKey) -> Option<String> {
    tag?.get_strings(key).find_map(|value| trimmed(Some(value)))
}

fn text_values(tag: Option<&Tag>, key: ItemKey) -> Vec<String> {
    tag.into_iter()
        .flat_map(|tag| tag.get_strings(key))
        .filter_map(|value| trimmed(Some(value)))
        .collect()
}

fn tag_for_key(tags: &[Tag], key: ItemKey) -> Option<&Tag> {
    tags.iter().find(|tag| tag.get_string(key).is_some())
}

fn read_embedded_tags(tags: &[Tag]) -> LocalSongEmbeddedTags {
    let get_first = |key| first_text(tag_for_key(tags, key), key);
    let all = |key| {
        let values = tags
            .iter()
            .flat_map(|tag| text_values(Some(tag), key))
            .fold(Vec::new(), |mut unique, value| {
                if !unique.contains(&value) {
                    unique.push(value);
                }
                unique
            });
        (!values.is_empty()).then_some(values)
    };
    let comments = all(ItemKey::Comment).map(|values| values.join("\n\n"));
    let artist = all(ItemKey::TrackArtist)
        .or_else(|| all(ItemKey::TrackArtists))
        .map(|artists| {
            let last = artists.last().expect("the nonempty tag values are present");
            if artists.len() == 1 {
                return last.clone();
            }
            format!("{} & {last}", artists[..artists.len() - 1].join(", "))
        });
    let number = |key| get_first(key).and_then(|value| value.parse::<u32>().ok());
    let lyrics = tags
        .iter()
        .find(|tag| tag.tag_type() == TagType::Id3v2)
        .and_then(id3_main_lyrics)
        .or_else(|| {
            tags.iter()
                .find(|tag| tag.tag_type() != TagType::Id3v2)
                .and_then(|tag| {
                    first_text(Some(tag), ItemKey::Lyrics)
                        .or_else(|| first_text(Some(tag), ItemKey::UnsyncLyrics))
                })
        });
    LocalSongEmbeddedTags {
        title: get_first(ItemKey::TrackTitle),
        artist,
        album: get_first(ItemKey::AlbumTitle),
        album_artist: get_first(ItemKey::AlbumArtist),
        composers: all(ItemKey::Composer),
        genres: all(ItemKey::Genre),
        year: number(ItemKey::Year).or_else(|| {
            get_first(ItemKey::RecordingDate).and_then(|value| value.get(..4)?.parse().ok())
        }),
        track_no: number(ItemKey::TrackNumber),
        track_total: number(ItemKey::TrackTotal),
        disc_no: number(ItemKey::DiscNumber),
        disc_total: number(ItemKey::DiscTotal),
        comment: comments,
        lyrics,
        tlyric: None,
        rlyric: None,
        lxlyric: None,
    }
}

fn id3_lyrics(tag: &Tag, description: &str) -> Option<String> {
    let id3 = Id3v2Tag::from(tag.clone());
    id3.unsync_text()
        .find(|frame| frame.description.trim().eq_ignore_ascii_case(description))
        .and_then(|frame| trimmed(Some(&frame.content)))
}

fn id3_main_lyrics(tag: &Tag) -> Option<String> {
    id3_lyrics(tag, "").or_else(|| {
        let id3 = Id3v2Tag::from(tag.clone());
        id3.unsync_text()
            .find(|frame| {
                !matches!(
                    frame.description.trim().to_ascii_lowercase().as_str(),
                    "translation" | "romanized"
                )
            })
            .and_then(|frame| trimmed(Some(&frame.content)))
    })
}

fn id3_word_timed_lyrics(tag: &Tag) -> Option<String> {
    let id3 = Id3v2Tag::from(tag.clone());
    id3.into_iter().find_map(|frame| {
        let Frame::Binary(binary) = frame else {
            return None;
        };
        if binary.id() != &FrameId::Valid(Cow::Borrowed("SYLT")) {
            return None;
        }
        let frame = SynchronizedTextFrame::parse(
            &binary.data,
            lofty::config::ParsingMode::BestAttempt,
            binary.flags(),
        )
        .ok()?;
        if frame.timestamp_format != TimestampFormat::MS
            || frame.content_type != SyncTextContentType::Lyrics
            || !frame.description.as_deref().is_some_and(|description| {
                description
                    .trim()
                    .eq_ignore_ascii_case(EXTRA_LYRIC_FIELD_WORD_TIMED)
            })
        {
            return None;
        }
        let content = frame
            .content
            .into_iter()
            .filter_map(|(timestamp, text)| {
                let text = text.trim();
                (!text.is_empty()).then(|| {
                    format!(
                        "[{:02}:{:02}.{:03}]{text}",
                        timestamp / 60_000,
                        timestamp / 1_000 % 60,
                        timestamp % 1_000
                    )
                })
            })
            .collect::<Vec<_>>();
        (!content.is_empty()).then(|| content.join("\n"))
    })
}

fn parse_synchronized_lyric_timestamp(value: &str) -> Option<u32> {
    let (minutes, seconds) = value.split_once(':')?;
    let (seconds, fraction) = seconds.split_once('.').unwrap_or((seconds, ""));
    if minutes.is_empty()
        || minutes.len() > 2
        || seconds.len() != 2
        || fraction.len() > 3
        || !minutes.bytes().all(|byte| byte.is_ascii_digit())
        || !seconds.bytes().all(|byte| byte.is_ascii_digit())
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let minutes = minutes.parse::<u32>().ok()?;
    let seconds = seconds.parse::<u32>().ok()?;
    let milliseconds = if fraction.is_empty() {
        0
    } else {
        fraction.parse::<u32>().ok()? * 10_u32.pow(3 - fraction.len() as u32)
    };
    minutes
        .checked_mul(60_000)?
        .checked_add(seconds.checked_mul(1_000)?)?
        .checked_add(milliseconds)
}

fn parse_lrc_word_entries(content: &str) -> Vec<(u32, String)> {
    let mut entries = Vec::new();
    for line in content
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        let Some(opening) = line.find('[') else {
            continue;
        };
        let Some(closing_offset) = line[opening + 1..].find(']') else {
            continue;
        };
        let closing = opening + 1 + closing_offset;
        let Some(base_time) = parse_synchronized_lyric_timestamp(&line[opening + 1..closing])
        else {
            continue;
        };
        let body = &line[closing + 1..];
        if !body.contains('<') {
            continue;
        }
        let mut remaining = body;
        while let Some(start) = remaining.find('<') {
            let Some(end_offset) = remaining[start + 1..].find('>') else {
                break;
            };
            let end = start + 1 + end_offset;
            let marker = &remaining[start + 1..end];
            let text_end = remaining[end + 1..]
                .find('<')
                .map_or(remaining.len(), |offset| end + 1 + offset);
            let text = remaining[end + 1..text_end].trim();
            let time = marker
                .split_once(',')
                .and_then(|(offset, duration)| {
                    let offset = offset.parse::<i64>().ok()?;
                    duration.parse::<i64>().ok()?;
                    Some(offset)
                })
                .map(|offset| {
                    i64::from(base_time)
                        .saturating_add(offset)
                        .max(i64::from(base_time))
                })
                .and_then(|time| u32::try_from(time).ok());
            if let Some(time) = time.filter(|_| !text.is_empty()) {
                entries.push((time, text.to_owned()));
            }
            remaining = &remaining[text_end..];
        }
    }
    entries.sort_by_key(|(time, _)| *time);
    entries
}

fn synchronized_lyric_entries(content: &str) -> Vec<(u32, String)> {
    if crate::lyrics::ttml::is_ttml_lyric(content) {
        let document = crate::lyrics::ttml::parse_ttml_lyrics(
            content,
            crate::lyrics::ttml::TtmlAlignment::Left,
        );
        let mut entries = document
            .lines
            .into_iter()
            .flat_map(|line| {
                if line.words.is_empty() {
                    vec![(line.start_time, line.text)]
                } else {
                    line.words
                        .into_iter()
                        .map(|word| (word.start_time, word.text))
                        .collect()
                }
            })
            .filter_map(|(time, text)| {
                let time = (time * 1_000.0).round();
                (time.is_finite() && (0.0..=f64::from(u32::MAX)).contains(&time))
                    .then(|| (time as u32, text.trim().to_owned()))
                    .filter(|(_, text)| !text.is_empty())
            })
            .collect::<Vec<_>>();
        entries.sort_by_key(|(time, _)| *time);
        return entries;
    }
    parse_lrc_word_entries(content)
}

fn custom_lyrics(tags: &[Tag]) -> (Option<String>, Option<String>, Option<String>) {
    let mut translation = None;
    let mut romanized = None;
    let mut word_timed = None;
    for tag in tags {
        match tag.tag_type() {
            TagType::Id3v2 => {
                translation = translation.or_else(|| id3_lyrics(tag, "translation"));
                romanized = romanized.or_else(|| id3_lyrics(tag, "romanized"));
                let id3 = Id3v2Tag::from(tag.clone());
                word_timed = word_timed
                    .or_else(|| trimmed(id3.get_user_text(EXTRA_LYRIC_FIELD_WORD_TIMED)))
                    .or_else(|| id3_word_timed_lyrics(tag));
            }
            TagType::VorbisComments => {
                let vorbis = VorbisComments::from(tag.clone());
                translation =
                    translation.or_else(|| trimmed(vorbis.get(EXTRA_LYRIC_FIELD_TRANSLATION)));
                romanized = romanized.or_else(|| trimmed(vorbis.get(EXTRA_LYRIC_FIELD_ROMANIZED)));
                word_timed =
                    word_timed.or_else(|| trimmed(vorbis.get(EXTRA_LYRIC_FIELD_WORD_TIMED)));
            }
            TagType::Ape => {
                let ape = ApeTag::from(tag.clone());
                let get = |key| {
                    ape.get(key)
                        .and_then(|item| item.text_values())
                        .and_then(|mut values| values.find_map(|value| trimmed(Some(value))))
                };
                translation = translation.or_else(|| get(EXTRA_LYRIC_FIELD_TRANSLATION));
                romanized = romanized.or_else(|| get(EXTRA_LYRIC_FIELD_ROMANIZED));
                word_timed = word_timed.or_else(|| get(EXTRA_LYRIC_FIELD_WORD_TIMED));
            }
            _ => {}
        }
    }
    (translation, romanized, word_timed)
}

fn read_replay_gain(tags: &[Tag]) -> Option<SongReplayGain> {
    let number = |key| {
        tags.iter().find_map(|tag| {
            tag.get_strings(key)
                .find_map(|text| text.trim().parse().ok())
        })
    };
    let replay_gain = SongReplayGain {
        track_gain_db: number(ItemKey::ReplayGainTrackGain),
        track_peak: number(ItemKey::ReplayGainTrackPeak),
        album_gain_db: number(ItemKey::ReplayGainAlbumGain),
        album_peak: number(ItemKey::ReplayGainAlbumPeak),
    };
    (replay_gain.track_gain_db.is_some()
        || replay_gain.track_peak.is_some()
        || replay_gain.album_gain_db.is_some()
        || replay_gain.album_peak.is_some())
    .then_some(replay_gain)
}

fn song_id(file_path: &str) -> String {
    format!("{:x}", Sha1::digest(file_path.as_bytes()))
}

fn file_url(path: &Path) -> Option<String> {
    Url::from_file_path(path).ok().map(|url| url.to_string())
}

fn home_directory() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

fn cover_extension(mime_type: &str) -> &'static str {
    match mime_type.to_ascii_lowercase().as_str() {
        "image/jpeg" | "image/jpg" => ".jpg",
        "image/png" => ".png",
        "image/webp" => ".webp",
        "image/gif" => ".gif",
        "image/bmp" => ".bmp",
        "image/avif" => ".avif",
        _ => ".img",
    }
}

fn persist_cover(picture: Option<&Picture>) -> AppResult<Option<String>> {
    let Some(picture) = picture else {
        return Ok(None);
    };
    let Some(home) = home_directory() else {
        return Ok(None);
    };
    let data = picture.data();
    if data.is_empty() {
        return Ok(None);
    }
    let cache = home.join(".sollin").join("local-music-covers");
    fs::create_dir_all(&cache).map_err(platform_error)?;
    let extension = cover_extension(
        &picture
            .mime_type()
            .map_or_else(String::new, |mime_type| mime_type.to_string()),
    );
    let name = format!("{:x}{extension}", Sha1::digest(data));
    let path = cache.join(name);
    if !path.exists() {
        fs::write(&path, data).map_err(platform_error)?;
    }
    Ok(file_url(&path))
}

fn find_external_cover(file_path: &Path) -> Option<PathBuf> {
    let stem = file_path.file_stem()?;
    let directory = file_path.parent()?;
    [".jpg", ".jpeg", ".png", ".webp", ".gif", ".bmp"]
        .iter()
        .map(|extension| {
            let mut name = stem.to_os_string();
            name.push(extension);
            directory.join(name)
        })
        .find(|candidate| candidate.is_file())
}

fn resolve_cover(
    file_path: &Path,
    tagged_file: &lofty::file::TaggedFile,
    external_first: bool,
) -> AppResult<Option<String>> {
    let embedded = tagged_file
        .tags()
        .iter()
        .flat_map(|tag| tag.pictures())
        .next();
    let external = find_external_cover(file_path);
    if external_first {
        if let Some(url) = external.as_deref().and_then(file_url) {
            return Ok(Some(url));
        }
        return persist_cover(embedded);
    }
    if let Some(url) = persist_cover(embedded)? {
        return Ok(Some(url));
    }
    Ok(external.as_deref().and_then(file_url))
}

fn format_name(file_type: FileType) -> (&'static str, Option<bool>) {
    match file_type {
        FileType::Aac => ("AAC", Some(false)),
        FileType::Aiff => ("AIFF", Some(true)),
        FileType::Ape => ("Monkey's Audio", Some(true)),
        FileType::Dff => ("DSDIFF/DSD", Some(true)),
        FileType::Dsf => ("DSF", Some(true)),
        FileType::Flac => ("FLAC", Some(true)),
        FileType::Mpeg => ("MPEG", Some(false)),
        FileType::Mp4 => ("MPEG-4", None),
        FileType::Mpc => ("Musepack", None),
        FileType::Opus | FileType::Vorbis | FileType::Speex => ("Ogg", None),
        FileType::Wav => ("WAVE", Some(true)),
        FileType::WavPack => ("WavPack", None),
        FileType::Custom(_) => ("Audio", None),
        _ => ("Audio", None),
    }
}

fn read_codec_bytes(path: &Path) -> Option<Vec<u8>> {
    let file = fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(64 * 1024).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

fn mpeg_codec(bytes: &[u8]) -> Option<String> {
    let header = bytes
        .windows(4)
        .find(|header| header[0] == 0xff && header[1] & 0xe0 == 0xe0)?;
    let layer_bits = (header[1] >> 1) & 0x03;
    if layer_bits == 0 {
        return Some("AAC".to_owned());
    }
    let layer = 4 - layer_bits;
    let version = match (header[1] >> 3) & 0x03 {
        0 => "2.5",
        2 => "2",
        3 => "1",
        _ => return None,
    };
    Some(format!("MPEG {version} Layer {layer}"))
}

fn wave_codec(bytes: &[u8]) -> Option<String> {
    let offset = bytes.windows(4).position(|chunk| chunk == b"fmt ")?;
    let tag = u16::from_le_bytes([*bytes.get(offset + 8)?, *bytes.get(offset + 9)?]);
    let codec = match tag {
        0x0001 => "PCM",
        0x0002 => "ADPCM",
        0x0003 => "IEEE_FLOAT",
        0x0050 => "MPEG",
        0x0092 => "DOLBY_AC3_SPDIF",
        0x0241 => "ESST_AC3",
        0x1600 => "MPEG_ADTS_AAC",
        0x1602 => "MPEG_LOAS",
        0x2001 => "DTS2",
        0x00ff => "RAW_AAC1",
        _ => return None,
    };
    Some(codec.to_owned())
}

fn mp4_codec_name(codec: Mp4Codec) -> &'static str {
    match codec {
        Mp4Codec::AAC => "MPEG-4/AAC",
        Mp4Codec::ALAC => "ALAC",
        Mp4Codec::MP3 => "MPEG-1 layer 3",
        Mp4Codec::FLAC => "FLAC",
        _ => "MPEG-4 Audio",
    }
}

fn mp4_codec(path: &Path) -> Option<String> {
    let mut file = fs::File::open(path).ok()?;
    let mp4 = Mp4File::read_from(&mut file, lofty::config::ParseOptions::new()).ok()?;
    mp4.properties()
        .codec()
        .map(mp4_codec_name)
        .map(str::to_owned)
}

fn format_codec(path: &Path, file_type: FileType) -> Option<String> {
    match file_type {
        FileType::Aac => Some("AAC".to_owned()),
        FileType::Aiff => Some("PCM".to_owned()),
        FileType::Ape => Some("Monkey's Audio".to_owned()),
        FileType::Dff | FileType::Dsf => Some("DSD".to_owned()),
        FileType::Flac => Some("FLAC".to_owned()),
        FileType::Mpeg => read_codec_bytes(path).as_deref().and_then(mpeg_codec),
        FileType::Mp4 => mp4_codec(path),
        FileType::Mpc => Some("Musepack".to_owned()),
        FileType::Opus => Some("Opus".to_owned()),
        FileType::Vorbis => Some("Vorbis I".to_owned()),
        FileType::Speex => Some("Speex".to_owned()),
        FileType::Wav => read_codec_bytes(path).as_deref().and_then(wave_codec),
        FileType::WavPack => Some("PCM".to_owned()),
        FileType::Custom(_) => None,
        _ => None,
    }
}

fn file_name(path: &Path) -> AppResult<String> {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .ok_or_else(|| AppError::InvalidInput("无效的本地文件路径".to_owned()))
}

fn read_external_lyric(file_path: &Path) -> Option<String> {
    let content = fs::read_to_string(file_path.with_extension("lrc")).ok()?;
    let lyric = content.trim();
    if lyric.is_empty() {
        return None;
    }
    Some(lyric.to_owned())
}

pub fn read_local_song_metadata(
    file_path: &Path,
    root_folder_path: Option<&str>,
    external_first: bool,
    skip_external_fallback: bool,
) -> AppResult<LocalSongMetadataDetail> {
    let raw_path = file_path.to_string_lossy();
    let normalized_path = raw_path.trim();
    if normalized_path.is_empty() {
        return Err(AppError::InvalidInput("无效的本地文件路径".to_owned()));
    }
    let path = Path::new(normalized_path);
    let tagged_file = Probe::open(path)
        .map_err(platform_error)?
        .read()
        .map_err(platform_error)?;
    let metadata = fs::metadata(path).map_err(platform_error)?;
    let tags = tagged_file.tags().to_vec();
    let mut embedded_tags = read_embedded_tags(&tags);
    (
        embedded_tags.tlyric,
        embedded_tags.rlyric,
        embedded_tags.lxlyric,
    ) = custom_lyrics(&tags);
    let embedded_lyric = embedded_tags.lyrics.clone();
    let external_lyric = (!skip_external_fallback)
        .then(|| read_external_lyric(path))
        .flatten();
    if embedded_tags.lyrics.is_none() {
        embedded_tags.lyrics = external_lyric.clone();
    }
    let file_type = tagged_file.file_type();
    let (format, lossless) = format_name(file_type);
    let codec = format_codec(path, file_type);
    let properties = tagged_file.properties();
    let artist = embedded_tags
        .artist
        .clone()
        .or_else(|| embedded_tags.album_artist.clone())
        .unwrap_or_else(|| "未知歌手".to_owned());
    let name = embedded_tags.title.clone().unwrap_or_else(|| {
        path.file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    });
    let album = embedded_tags.album.clone().unwrap_or_default();
    let duration = properties.duration().as_secs_f64().round();
    let modified_at = metadata
        .modified()
        .ok()
        .map(DateTime::<Utc>::from)
        .map(|date| date.to_rfc3339_opts(SecondsFormat::Millis, true));
    let root_folder = root_folder_path
        .map(str::trim)
        .filter(|root| !root.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| path.parent().unwrap_or(path).to_string_lossy().into_owned());
    let cover = resolve_cover(path, &tagged_file, external_first)?;
    let song = Song {
        id: song_id(normalized_path),
        name,
        artist,
        artists: None,
        album,
        album_id: None,
        duration,
        cover: cover.clone(),
        url: file_url(path),
        lrc: if external_first {
            external_lyric.or(embedded_lyric)
        } else {
            embedded_lyric.or(external_lyric)
        },
        platform: SongPlatform::Local,
        quality: None,
        lx: None,
        local_path: Some(normalized_path.to_owned()),
        local_folder: Some(root_folder),
        local_file_size: Some(metadata.len()),
        local_modified_at: modified_at.clone(),
        local_track_no: embedded_tags.track_no,
        local_disc_no: embedded_tags.disc_no,
        replay_gain: read_replay_gain(&tags),
    };

    Ok(LocalSongMetadataDetail {
        song,
        file_path: normalized_path.to_owned(),
        file_name: file_name(path)?,
        directory_path: path.parent().unwrap_or(path).to_string_lossy().into_owned(),
        root_folder_path: root_folder_path
            .map(str::trim)
            .filter(|root| !root.is_empty())
            .map(str::to_owned),
        file_size: Some(metadata.len()),
        modified_at,
        duration,
        cover,
        format: Some(format.to_owned()),
        codec,
        bitrate: properties
            .audio_bitrate()
            .map(|rate| f64::from(rate) * 1_000.0),
        sample_rate: properties.sample_rate(),
        bits_per_sample: properties.bit_depth().map(u32::from),
        lossless,
        tags: embedded_tags,
    })
}

fn set_text(tag: &mut Tag, key: ItemKey, value: Option<String>) {
    tag.remove_key(key);
    if let Some(value) = value
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
    {
        tag.insert_text(key, value);
    }
}

fn set_values(tag: &mut Tag, key: ItemKey, values: Option<Vec<String>>) {
    tag.remove_key(key);
    for value in values
        .into_iter()
        .flatten()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
    {
        tag.push(TagItem::new(key, ItemValue::Text(value)));
    }
}

pub fn write_local_song_tags(file_path: &Path, tags: &LocalSongEmbeddedTags) -> AppResult<()> {
    let mut tagged_file = Probe::open(file_path)
        .map_err(platform_error)?
        .read()
        .map_err(platform_error)?;
    let tag_type = tagged_file.file_type().primary_tag_type();
    if tagged_file.tag(tag_type).is_none() {
        tagged_file.insert_tag(Tag::new(tag_type));
    }
    let tag = tagged_file
        .tag_mut(tag_type)
        .ok_or_else(|| AppError::Platform("音频格式不支持写入标签".to_owned()))?;
    set_text(tag, ItemKey::TrackTitle, tags.title.clone());
    set_text(tag, ItemKey::TrackArtist, tags.artist.clone());
    set_text(tag, ItemKey::AlbumTitle, tags.album.clone());
    set_text(tag, ItemKey::AlbumArtist, tags.album_artist.clone());
    set_values(tag, ItemKey::Composer, tags.composers.clone());
    set_values(tag, ItemKey::Genre, tags.genres.clone());
    set_text(
        tag,
        ItemKey::RecordingDate,
        tags.year.map(|value| value.to_string()),
    );
    set_text(
        tag,
        ItemKey::TrackNumber,
        tags.track_no.map(|value| value.to_string()),
    );
    set_text(
        tag,
        ItemKey::TrackTotal,
        tags.track_total.map(|value| value.to_string()),
    );
    set_text(
        tag,
        ItemKey::DiscNumber,
        tags.disc_no.map(|value| value.to_string()),
    );
    set_text(
        tag,
        ItemKey::DiscTotal,
        tags.disc_total.map(|value| value.to_string()),
    );
    set_text(tag, ItemKey::Comment, tags.comment.clone());
    let lyrics_key = if tag.tag_type() == TagType::Id3v2 {
        ItemKey::UnsyncLyrics
    } else {
        ItemKey::Lyrics
    };
    set_text(tag, lyrics_key, tags.lyrics.clone());
    let tag = match tag_type {
        TagType::Id3v2 => {
            let mut id3 = Id3v2Tag::from(tag.clone());
            let _ = id3.remove(&FrameId::Valid(Cow::Borrowed("USLT"))).count();
            let _ = id3.remove(&FrameId::Valid(Cow::Borrowed("SYLT"))).count();
            for (description, content) in [
                ("", tags.lyrics.as_deref()),
                ("translation", tags.tlyric.as_deref()),
                ("romanized", tags.rlyric.as_deref()),
            ] {
                if let Some(content) = content.map(str::trim).filter(|content| !content.is_empty())
                {
                    id3.insert(Frame::UnsynchronizedText(UnsynchronizedTextFrame::new(
                        TextEncoding::UTF8,
                        *b"eng",
                        description.to_owned(),
                        content.to_owned(),
                    )));
                }
            }
            id3.remove_user_text("LYRICS_WORD_TIMED");
            if let Some(content) = tags
                .lxlyric
                .as_deref()
                .map(str::trim)
                .filter(|content| !content.is_empty())
            {
                id3.insert_user_text(EXTRA_LYRIC_FIELD_WORD_TIMED.to_owned(), content.to_owned());
            }
            let synchronized_entries = tags
                .lxlyric
                .as_deref()
                .map(synchronized_lyric_entries)
                .unwrap_or_default();
            if !synchronized_entries.is_empty() {
                let frame = SynchronizedTextFrame::new(
                    TextEncoding::UTF8,
                    *b"eng",
                    TimestampFormat::MS,
                    SyncTextContentType::Lyrics,
                    Some(EXTRA_LYRIC_FIELD_WORD_TIMED.to_owned()),
                    synchronized_entries,
                );
                let data = frame
                    .as_bytes(lofty::config::WriteOptions::default())
                    .map_err(platform_error)?;
                id3.insert(Frame::Binary(lofty::id3::v2::BinaryFrame::new(
                    FrameId::Valid(Cow::Borrowed("SYLT")),
                    data,
                )));
            }
            Tag::from(id3)
        }
        TagType::VorbisComments => {
            let mut vorbis = VorbisComments::from(tag.clone());
            for (key, value) in [
                (EXTRA_LYRIC_FIELD_TRANSLATION, tags.tlyric.as_deref()),
                (EXTRA_LYRIC_FIELD_ROMANIZED, tags.rlyric.as_deref()),
                (EXTRA_LYRIC_FIELD_WORD_TIMED, tags.lxlyric.as_deref()),
            ] {
                let _ = vorbis.remove(key).count();
                if let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) {
                    vorbis.insert(key.to_owned(), value.to_owned());
                }
            }
            Tag::from(vorbis)
        }
        TagType::Ape => {
            let mut ape = ApeTag::from(tag.clone());
            for (key, value) in [
                (EXTRA_LYRIC_FIELD_TRANSLATION, tags.tlyric.as_deref()),
                (EXTRA_LYRIC_FIELD_ROMANIZED, tags.rlyric.as_deref()),
                (EXTRA_LYRIC_FIELD_WORD_TIMED, tags.lxlyric.as_deref()),
            ] {
                ape.remove(key);
                if let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) {
                    let item = ApeItem::new(key.to_owned(), ItemValue::Text(value.to_owned()))
                        .map_err(platform_error)?;
                    ape.insert(item);
                }
            }
            Tag::from(ape)
        }
        _ => tag.clone(),
    };
    tagged_file.remove(tag_type);
    tagged_file.insert_tag(tag);
    tagged_file
        .save_to_path(file_path, lofty::config::WriteOptions::default())
        .map_err(platform_error)
}

pub fn update_local_song_metadata(
    payload: &LocalSongMetadataUpdatePayload,
    external_first: bool,
) -> AppResult<LocalSongMetadataDetail> {
    let normalized_path = payload.request.file_path.trim();
    if normalized_path.is_empty() {
        return Err(AppError::InvalidInput("无效的本地文件路径".to_owned()));
    }
    let path = Path::new(normalized_path);
    write_local_song_tags(path, &payload.tags)?;
    read_local_song_metadata(
        path,
        payload.request.root_folder_path.as_deref(),
        external_first,
        true,
    )
}

#[cfg(test)]
mod tests {
    use super::{format_name, mp4_codec_name};
    use lofty::file::FileType;
    use lofty::mp4::Mp4Codec;

    #[test]
    fn format_names_match_the_existing_metadata_container_labels() {
        assert_eq!(format_name(FileType::Ape), ("Monkey's Audio", Some(true)));
        assert_eq!(format_name(FileType::Dff), ("DSDIFF/DSD", Some(true)));
        assert_eq!(format_name(FileType::Opus), ("Ogg", None));
        assert_eq!(format_name(FileType::Vorbis), ("Ogg", None));
        assert_eq!(format_name(FileType::Wav), ("WAVE", Some(true)));
    }

    #[test]
    fn mp4_codec_names_match_lofty_codec_metadata() {
        assert_eq!(mp4_codec_name(Mp4Codec::AAC), "MPEG-4/AAC");
        assert_eq!(mp4_codec_name(Mp4Codec::ALAC), "ALAC");
        assert_eq!(mp4_codec_name(Mp4Codec::MP3), "MPEG-1 layer 3");
        assert_eq!(mp4_codec_name(Mp4Codec::FLAC), "FLAC");
    }
}
