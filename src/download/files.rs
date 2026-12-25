use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use lofty::file::{AudioFile, TaggedFileExt};
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::probe::Probe;
use url::Url;

use crate::error::{AppError, AppResult};
use crate::local_music::metadata::write_local_song_tags;
use crate::model::local_metadata::LocalSongEmbeddedTags;

use super::state::DownloadFileNamePart;

const DEFAULT_FILE_NAME_SEPARATOR: &str = "-";
const DEFAULT_FILE_NAME_PARTS: [DownloadFileNamePart; 2] =
    [DownloadFileNamePart::Artist, DownloadFileNamePart::Title];
const MAX_FILE_NAME_PART_UTF16: usize = 120;
const MAX_FILE_NAME_UTF16: usize = 180;
const MAX_SEPARATOR_UTF16: usize = 12;
const SUPPORTED_AUDIO_EXTENSIONS: [&str; 8] = [
    ".mp3", ".flac", ".m4a", ".aac", ".wav", ".ogg", ".opus", ".wma",
];
const SUPPORTED_COVER_EXTENSIONS: [&str; 6] = [".jpg", ".jpeg", ".png", ".webp", ".gif", ".bmp"];

// Finalization is one logical operation: choose a collision-free name, rename
// the temporary audio, and write its tags/sidecar files.  Serializing that
// operation prevents two concurrent downloads from both observing the same
// free candidate and one subsequently failing (or overwriting a sidecar).
static FINALIZER_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DownloadSong {
    pub title: String,
    pub artist: String,
    pub album: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DownloadFileNameRule {
    pub enabled: bool,
    pub parts: Vec<DownloadFileNamePart>,
    pub separator: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DownloadCover {
    pub bytes: Vec<u8>,
    pub mime_type: Option<String>,
}

pub struct SongDownloadArtifactInput<'a> {
    pub temporary_audio: &'a Path,
    pub target_directory: &'a Path,
    pub source: &'a str,
    pub audio_mime_type: Option<&'a str>,
    pub song: DownloadSong,
    pub file_name_rule: Option<DownloadFileNameRule>,
    pub lyrics: Option<String>,
    pub translation: Option<String>,
    pub romanization: Option<String>,
    pub word_timed_lyrics: Option<String>,
    pub cover_url: Option<String>,
    pub cover: Option<DownloadCover>,
    pub cover_error: Option<String>,
    pub save_external_metadata_files: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SongDownloadArtifactResult {
    pub file_path: PathBuf,
    pub warning: Option<String>,
    pub metadata_embedded: bool,
}

fn truncate_utf16(value: &str, max_units: usize) -> String {
    let mut truncated = String::new();
    let mut units = 0;
    for character in value.chars() {
        let next_units = character.len_utf16();
        if units + next_units > max_units {
            break;
        }
        truncated.push(character);
        units += next_units;
    }
    truncated
}

fn normalize_whitespace(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn sanitize_file_name_part(value: &str, fallback: &str) -> String {
    let sanitized = value
        .chars()
        .map(|character| {
            if matches!(
                character,
                '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'
            ) || ('\u{0000}'..='\u{001f}').contains(&character)
            {
                ' '
            } else {
                character
            }
        })
        .collect::<String>();
    let normalized = truncate_utf16(&normalize_whitespace(&sanitized), MAX_FILE_NAME_PART_UTF16);
    if normalized.trim().is_empty() {
        return fallback.to_owned();
    }
    normalized
}

fn normalize_separator(value: &str) -> String {
    let normalized = value
        .chars()
        .filter_map(|character| {
            if matches!(character, '<' | '>' | ':' | '"' | '/' | '\\' | '?' | '*')
                || ('\u{0000}'..='\u{001f}').contains(&character)
            {
                None
            } else if character == '|' {
                Some('｜')
            } else {
                Some(character)
            }
        })
        .collect::<String>();
    let normalized = truncate_utf16(&normalized, MAX_SEPARATOR_UTF16);
    if normalized.is_empty() {
        DEFAULT_FILE_NAME_SEPARATOR.to_owned()
    } else {
        normalized
    }
}

fn base_name(song: &DownloadSong, rule: Option<&DownloadFileNameRule>) -> String {
    let Some(rule) = rule.filter(|rule| rule.enabled) else {
        return normalize_file_name(&format!(
            "{} - {}",
            sanitize_file_name_part(&song.artist, "未知歌手"),
            sanitize_file_name_part(&song.title, "未命名歌曲")
        ));
    };

    let separator = normalize_separator(&rule.separator);
    let parts = if rule.parts.is_empty() {
        DEFAULT_FILE_NAME_PARTS.to_vec()
    } else {
        let mut unique = Vec::new();
        for part in &rule.parts {
            if !unique.contains(part) {
                unique.push(*part);
            }
        }
        unique
    };
    let name = parts
        .iter()
        .map(|part| match part {
            DownloadFileNamePart::Artist => sanitize_file_name_part(&song.artist, "未知歌手"),
            DownloadFileNamePart::Album => sanitize_file_name_part(&song.album, "未知专辑"),
            DownloadFileNamePart::Title => sanitize_file_name_part(&song.title, "未命名歌曲"),
        })
        .collect::<Vec<_>>()
        .join(&separator);
    normalize_file_name(&name)
}

fn normalize_file_name(value: &str) -> String {
    let normalized = truncate_utf16(&normalize_whitespace(value), MAX_FILE_NAME_UTF16);
    if normalized.is_empty() {
        "未命名歌曲".to_owned()
    } else {
        normalized
    }
}

fn normalized_extension(extension: &str, supported: &[&str]) -> Option<String> {
    let extension = extension.trim().to_ascii_lowercase();
    let extension = if extension.starts_with('.') {
        extension
    } else {
        format!(".{extension}")
    };
    supported.contains(&extension.as_str()).then_some(extension)
}

fn extension_from_source(source: &str, supported: &[&str]) -> Option<String> {
    let path = Url::parse(source)
        .map(|url| url.path().to_owned())
        .unwrap_or_else(|_| source.split('?').next().unwrap_or(source).to_owned());
    Path::new(&path)
        .extension()
        .and_then(|extension| extension.to_str())
        .and_then(|extension| normalized_extension(extension, supported))
}

fn source_extension(source: &str) -> Option<String> {
    extension_from_source(source, &SUPPORTED_AUDIO_EXTENSIONS)
}

fn detected_audio_extension(path: &Path) -> Option<String> {
    let mut header = [0; 64];
    let bytes_read = fs::File::open(path).ok()?.read(&mut header).ok()?;
    let header = &header[..bytes_read];
    if header.starts_with(b"ID3") {
        return Some(".mp3".to_owned());
    }
    if header.starts_with(b"fLaC") {
        return Some(".flac".to_owned());
    }
    if header.starts_with(b"OggS") {
        return Some(".ogg".to_owned());
    }
    if header.len() >= 12 && header.starts_with(b"RIFF") && &header[8..12] == b"WAVE" {
        return Some(".wav".to_owned());
    }
    if header.len() >= 12
        && &header[4..8] == b"ftyp"
        && matches!(
            &header[8..12],
            b"M4A " | b"M4B " | b"isom" | b"iso2" | b"mp41" | b"mp42" | b"qt  "
        )
    {
        return Some(".m4a".to_owned());
    }
    if header.len() >= 2 && header[0] == 0xff && (header[1] & 0xf6) == 0xf0 {
        return Some(".aac".to_owned());
    }
    if header.starts_with(b"ADIF")
        || (header.len() >= 2 && header[0] == 0xff && header[1] & 0xe0 == 0xe0)
    {
        return Some(".aac".to_owned());
    }
    if header.len() >= 16
        && header[..16]
            == [
                0x30, 0x26, 0xb2, 0x75, 0x8e, 0x66, 0xcf, 0x11, 0xa6, 0xd9, 0x00, 0xaa, 0x00, 0x62,
                0xce, 0x6c,
            ]
    {
        return Some(".wma".to_owned());
    }
    None
}

fn mime_audio_extension(mime_type: Option<&str>) -> Option<String> {
    let mime_type = mime_type?.split(';').next()?.trim().to_ascii_lowercase();
    let extension = match mime_type.as_str() {
        "audio/mpeg" | "audio/mp3" => ".mp3",
        "audio/flac" | "audio/x-flac" => ".flac",
        "audio/mp4" | "audio/x-m4a" | "audio/m4a" => ".m4a",
        "audio/aac" | "audio/aacp" => ".aac",
        "audio/wav" | "audio/x-wav" => ".wav",
        "audio/ogg" | "application/ogg" => ".ogg",
        "audio/opus" => ".opus",
        "audio/wma" | "audio/x-ms-wma" | "audio/x-ms-asf" => ".wma",
        _ => return None,
    };
    Some(extension.to_owned())
}

fn audio_extension(input: &SongDownloadArtifactInput<'_>) -> String {
    source_extension(input.source)
        .or_else(|| detected_audio_extension(input.temporary_audio))
        .or_else(|| mime_audio_extension(input.audio_mime_type))
        .unwrap_or_else(|| ".mp3".to_owned())
}

fn unique_file_path(directory: &Path, name: &str, extension: &str) -> AppResult<PathBuf> {
    for attempt in 0..1_000 {
        let suffix = if attempt == 0 {
            String::new()
        } else {
            format!(" ({attempt})")
        };
        let candidate = directory.join(format!("{name}{suffix}{extension}"));
        if !candidate.exists() {
            return Ok(candidate);
        }
    }
    Err(AppError::Platform(
        "生成下载文件名失败，请稍后重试".to_owned(),
    ))
}

fn normalize_lyric(value: &str) -> Option<String> {
    let normalized = value
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n");
    let normalized = normalized.trim();
    (!normalized.is_empty()).then(|| normalized.to_owned())
}

fn merge_warnings(warnings: impl IntoIterator<Item = Option<String>>) -> Option<String> {
    let warnings = warnings
        .into_iter()
        .flatten()
        .map(|warning| warning.trim().to_owned())
        .filter(|warning| !warning.is_empty())
        .collect::<Vec<_>>();
    (!warnings.is_empty()).then(|| warnings.join("；"))
}

fn cover_extension(source: &str, mime_type: Option<&str>) -> String {
    let mime_extension = match mime_type
        .and_then(|value| value.split(';').next())
        .map(str::trim)
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("image/jpeg" | "image/jpg") => Some(".jpg"),
        Some("image/png") => Some(".png"),
        Some("image/webp") => Some(".webp"),
        Some("image/gif") => Some(".gif"),
        Some("image/bmp" | "image/x-ms-bmp") => Some(".bmp"),
        _ => None,
    };
    mime_extension
        .and_then(|extension| normalized_extension(extension, &SUPPORTED_COVER_EXTENSIONS))
        .or_else(|| extension_from_source(source, &SUPPORTED_COVER_EXTENSIONS))
        .unwrap_or_else(|| ".jpg".to_owned())
}

fn embed_cover(path: &Path, cover: &DownloadCover) -> AppResult<()> {
    let mut tagged_file = Probe::open(path)
        .map_err(|error| AppError::Platform(error.to_string()))?
        .read()
        .map_err(|error| AppError::Platform(error.to_string()))?;
    let tag_type = tagged_file.file_type().primary_tag_type();
    if tagged_file.tag(tag_type).is_none() {
        tagged_file.insert_tag(lofty::tag::Tag::new(tag_type));
    }
    let tag = tagged_file
        .tag_mut(tag_type)
        .ok_or_else(|| AppError::Platform("音频格式不支持写入封面".to_owned()))?;
    let mime_type = cover
        .mime_type
        .as_deref()
        .map(MimeType::from_str)
        .unwrap_or(MimeType::Jpeg);
    tag.remove_picture_type(PictureType::CoverFront);
    tag.push_picture(
        Picture::unchecked(cover.bytes.clone())
            .pic_type(PictureType::CoverFront)
            .mime_type(mime_type)
            .description("Cover")
            .build(),
    );
    tagged_file
        .save_to_path(path, lofty::config::WriteOptions::default())
        .map_err(|error| AppError::Platform(error.to_string()))
}

fn embedded_tags(input: &SongDownloadArtifactInput<'_>) -> LocalSongEmbeddedTags {
    LocalSongEmbeddedTags {
        title: Some(input.song.title.clone()),
        artist: Some(input.song.artist.clone()),
        album: Some(input.song.album.clone()),
        // Electron writes the song artist to both `performers` and
        // `albumArtists`.  Keep the same tag contract when using the shared
        // local-metadata writer rather than leaving AlbumArtist empty.
        album_artist: (!input.song.artist.trim().is_empty()).then(|| input.song.artist.clone()),
        lyrics: input.lyrics.clone(),
        tlyric: input.translation.clone(),
        rlyric: input.romanization.clone(),
        lxlyric: input.word_timed_lyrics.clone(),
        ..LocalSongEmbeddedTags::default()
    }
}

fn write_external_lyrics(directory: &Path, name: &str, lyric: Option<&str>) -> Option<String> {
    let Some(lyric) = lyric.and_then(normalize_lyric) else {
        return Some("未获取到歌词，未生成外挂 .lrc 文件".to_owned());
    };
    let path = match unique_file_path(directory, name, ".lrc") {
        Ok(path) => path,
        Err(error) => return Some(format!("外挂歌词写入失败：{error}")),
    };
    fs::write(path, format!("{lyric}\n"))
        .err()
        .map(|error| format!("外挂歌词写入失败：{error}"))
}

fn write_external_cover(
    directory: &Path,
    name: &str,
    cover_url: Option<&str>,
    cover: Option<&DownloadCover>,
    cover_error: Option<&str>,
) -> Option<String> {
    let Some(cover_url) = cover_url else {
        return Some("未获取到封面，未生成外挂封面文件".to_owned());
    };
    let Some(cover) = cover else {
        return Some(format!(
            "外挂封面写入失败：{}",
            cover_error.unwrap_or("封面数据不可用")
        ));
    };
    let extension = cover_extension(cover_url, cover.mime_type.as_deref());
    let path = match unique_file_path(directory, name, &extension) {
        Ok(path) => path,
        Err(error) => return Some(format!("外挂封面写入失败：{error}")),
    };
    fs::write(path, &cover.bytes)
        .err()
        .map(|error| format!("外挂封面写入失败：{error}"))
}

pub fn finalize_song_download(
    input: SongDownloadArtifactInput<'_>,
) -> AppResult<SongDownloadArtifactResult> {
    let _finalizer_guard = FINALIZER_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .expect("download finalizer lock");
    let name = base_name(&input.song, input.file_name_rule.as_ref());
    let extension = audio_extension(&input);
    let final_path = unique_file_path(input.target_directory, &name, &extension)?;
    fs::rename(input.temporary_audio, &final_path)
        .map_err(|error| AppError::Platform(error.to_string()))?;

    let tags = embedded_tags(&input);
    let mut metadata_warning = write_local_song_tags(&final_path, &tags)
        .err()
        .map(|error| format!("音频已下载，但元数据写入失败：{error}"));
    if metadata_warning.is_none() && input.cover_url.is_some() {
        match input.cover.as_ref() {
            Some(cover) => {
                if let Err(error) = embed_cover(&final_path, cover) {
                    metadata_warning = Some(format!("音频已下载，但元数据写入失败：{error}"));
                }
            }
            None => {
                metadata_warning = Some(format!(
                    "音频已下载，但元数据写入失败：{}",
                    input.cover_error.as_deref().unwrap_or("封面数据不可用")
                ));
            }
        }
    }

    let external_warning = if input.save_external_metadata_files {
        merge_warnings([
            write_external_lyrics(input.target_directory, &name, input.lyrics.as_deref()),
            write_external_cover(
                input.target_directory,
                &name,
                input.cover_url.as_deref(),
                input.cover.as_ref(),
                input.cover_error.as_deref(),
            ),
        ])
    } else {
        None
    };
    Ok(SongDownloadArtifactResult {
        file_path: final_path,
        warning: merge_warnings([metadata_warning.clone(), external_warning]),
        metadata_embedded: metadata_warning.is_none(),
    })
}
