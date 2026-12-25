use std::fs;
use std::path::PathBuf;

#[cfg(not(target_arch = "wasm32"))]
use chrono::{DateTime, SecondsFormat, Utc};
#[cfg(not(target_arch = "wasm32"))]
use icu_collator::{CollatorBorrowed, CollatorPreferences};
#[cfg(not(target_arch = "wasm32"))]
use icu_locale::locale;
#[cfg(not(target_arch = "wasm32"))]
use sha1::{Digest, Sha1};
#[cfg(not(target_arch = "wasm32"))]
use url::Url;

use super::scan_rules::{
    SCAN_CONCURRENCY, ScanEntryKind, ScanEntryResult, ScannableAudioFile, classify_entry,
    unique_audio_files,
};
#[cfg(not(target_arch = "wasm32"))]
use super::state::LocalMusicTagPriority;
use crate::model::song::Song;
#[cfg(not(target_arch = "wasm32"))]
use crate::model::song::SongPlatform;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LocalScanFiles {
    pub folders: Vec<String>,
    pub files: Vec<ScannableAudioFile>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LocalMusicScanResult {
    pub folders: Vec<String>,
    pub songs: Vec<Song>,
    pub scanned_at: String,
}

#[cfg(not(target_arch = "wasm32"))]
fn zh_cn_collator() -> CollatorBorrowed<'static> {
    CollatorBorrowed::try_new(
        CollatorPreferences::from(locale!("zh-CN")),
        Default::default(),
    )
    .expect("the compiled zh-CN collation data is available")
}

pub fn scan_folders(folder_paths: &[String]) -> LocalScanFiles {
    let mut folders = Vec::new();
    let mut seen_folders = std::collections::HashSet::new();

    for folder in folder_paths {
        let folder = folder.trim();
        if folder.is_empty() || !seen_folders.insert(folder.to_owned()) {
            continue;
        }

        if fs::metadata(folder).is_ok_and(|metadata| metadata.is_dir()) {
            folders.push(folder.to_owned());
        }
    }
    let mut files = Vec::new();
    for root_folder in &folders {
        let mut stack = vec![PathBuf::from(root_folder)];

        while let Some(current_dir) = stack.pop() {
            let Ok(entries) = fs::read_dir(&current_dir) else {
                continue;
            };

            for entry in entries.flatten() {
                let name = entry.file_name();
                let Some(name) = name.to_str() else {
                    continue;
                };
                let path = entry.path();
                let kind = match entry.file_type() {
                    Ok(file_type) if file_type.is_dir() => ScanEntryKind::Directory,
                    Ok(file_type) if file_type.is_file() => ScanEntryKind::File,
                    Ok(_) | Err(_) => ScanEntryKind::Other,
                };

                match classify_entry(name, &path.to_string_lossy(), root_folder, kind) {
                    ScanEntryResult::Ignore => {}
                    ScanEntryResult::RecurseDirectory => {
                        stack.push(path);
                    }
                    ScanEntryResult::AudioFile(file) => files.push(file),
                }
            }
        }
    }

    LocalScanFiles {
        folders,
        files: unique_audio_files(files),
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn scan_local_music_folders(
    folder_paths: &[String],
    tag_priority: LocalMusicTagPriority,
) -> LocalMusicScanResult {
    let candidates = scan_folders(folder_paths);
    let external_first = tag_priority == LocalMusicTagPriority::ExternalFirst;
    let mut songs = scan_files_concurrently(&candidates.files, external_first);

    let collator = zh_cn_collator();
    songs.sort_by(|left, right| {
        collator
            .compare(&left.artist, &right.artist)
            .then_with(|| collator.compare(&left.album, &right.album))
            .then_with(|| {
                left.local_disc_no
                    .unwrap_or(0)
                    .cmp(&right.local_disc_no.unwrap_or(0))
            })
            .then_with(|| {
                left.local_track_no
                    .unwrap_or(0)
                    .cmp(&right.local_track_no.unwrap_or(0))
            })
            .then_with(|| collator.compare(&left.name, &right.name))
    });

    LocalMusicScanResult {
        folders: candidates.folders,
        songs,
        scanned_at: Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn scan_files_concurrently(files: &[ScannableAudioFile], external_first: bool) -> Vec<Song> {
    if files.is_empty() {
        return Vec::new();
    }

    let worker_count = SCAN_CONCURRENCY.min(files.len());
    std::thread::scope(|scope| {
        let workers = (0..worker_count)
            .map(|worker| {
                let start = worker * files.len() / worker_count;
                let end = (worker + 1) * files.len() / worker_count;
                scope.spawn(move || {
                    files[start..end]
                        .iter()
                        .map(|file| {
                            super::metadata::read_local_song_metadata(
                                PathBuf::from(&file.file_path).as_path(),
                                Some(&file.root_folder),
                                external_first,
                                false,
                            )
                            .map(|detail| detail.song)
                            .unwrap_or_else(|_| fallback_song(file))
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect::<Vec<_>>();

        workers
            .into_iter()
            .flat_map(|worker| {
                worker
                    .join()
                    .unwrap_or_else(|_| panic!("local metadata worker panicked"))
            })
            .collect()
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn fallback_song(file: &ScannableAudioFile) -> Song {
    let path = PathBuf::from(&file.file_path);
    let metadata = fs::metadata(&path).ok();
    let modified_at = metadata
        .as_ref()
        .and_then(|metadata| metadata.modified().ok())
        .map(DateTime::<Utc>::from)
        .map(|date| date.to_rfc3339_opts(SecondsFormat::Millis, true));
    let url = Url::from_file_path(&path).ok().map(|url| url.to_string());
    let name = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    Song {
        id: format!("{:x}", Sha1::digest(file.file_path.as_bytes())),
        name,
        artist: "未知歌手".to_owned(),
        artists: None,
        album: String::new(),
        album_id: None,
        duration: 0.0,
        cover: None,
        url,
        lrc: None,
        platform: SongPlatform::Local,
        quality: None,
        lx: None,
        local_path: Some(file.file_path.clone()),
        local_folder: Some(file.root_folder.clone()),
        local_file_size: metadata.map(|metadata| metadata.len()),
        local_modified_at: modified_at,
        local_track_no: None,
        local_disc_no: None,
        replay_gain: None,
    }
}
