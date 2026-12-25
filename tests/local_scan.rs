use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use lilt::local_music::metadata::write_local_song_tags;
use lilt::local_music::scan::{scan_folders, scan_local_music_folders};
use lilt::local_music::state::LocalMusicTagPriority;
use lilt::model::local_metadata::LocalSongEmbeddedTags;

static NEXT_TEMP_DIR: AtomicU64 = AtomicU64::new(0);

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new() -> Self {
        let unique = format!(
            "{}-{}-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("system clock is after the Unix epoch")
                .as_nanos(),
            std::process::id(),
            NEXT_TEMP_DIR.fetch_add(1, Ordering::Relaxed)
        );
        let path = std::env::temp_dir().join(format!("sollin-local-scan-{unique}"));
        fs::create_dir_all(&path).expect("create test directory");
        Self(path)
    }

    fn path(&self) -> &PathBuf {
        &self.0
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("remove test directory");
    }
}

fn write_silent_wav(path: &Path) {
    let sample_rate = 8_000_u32;
    let sample_count = sample_rate / 2;
    let data_size = sample_count * 2;
    let mut bytes = Vec::with_capacity(44 + data_size as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_size).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16_u32.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&sample_rate.to_le_bytes());
    bytes.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    bytes.extend_from_slice(&2_u16.to_le_bytes());
    bytes.extend_from_slice(&16_u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_size.to_le_bytes());
    bytes.resize(44 + data_size as usize, 0);
    fs::write(path, bytes).expect("write WAV fixture");
}

#[test]
fn scans_nested_audio_and_ignores_hidden_and_non_audio_entries() {
    let temp = TestDirectory::new();
    let root = temp.path().join("music");
    fs::create_dir_all(root.join("disc")).expect("create nested directory");
    fs::create_dir_all(root.join(".hidden-dir")).expect("create hidden directory");
    fs::write(root.join("root.MP3"), b"").expect("create root audio file");
    fs::write(root.join("disc").join("nested.flac"), b"").expect("create nested audio file");
    fs::write(root.join("notes.txt"), b"").expect("create non-audio file");
    fs::write(root.join(".hidden.wav"), b"").expect("create hidden audio file");
    fs::write(root.join(".hidden-dir").join("hidden.ogg"), b"")
        .expect("create hidden-directory audio file");

    let result = scan_folders(&[format!("  {}  ", root.display())]);

    assert_eq!(result.folders, vec![root.to_string_lossy()]);
    assert_eq!(result.files.len(), 2);
    assert!(
        result
            .files
            .iter()
            .any(|file| file.file_path == root.join("root.MP3").to_string_lossy())
    );
    assert!(
        result
            .files
            .iter()
            .any(|file| file.file_path == root.join("disc").join("nested.flac").to_string_lossy())
    );
    assert!(
        result
            .files
            .iter()
            .all(|file| file.root_folder == root.to_string_lossy())
    );
}

#[test]
fn preserves_root_input_order_and_keeps_first_overlapping_root_owner() {
    let temp = TestDirectory::new();
    let root = temp.path().join("music");
    fs::create_dir_all(&root).expect("create root");
    fs::write(root.join("track.ogg"), b"").expect("create audio file");
    let path = root.to_string_lossy().into_owned();

    let result = scan_folders(&[
        format!(" {path} "),
        path.clone(),
        temp.path().to_string_lossy().into_owned(),
    ]);

    assert_eq!(
        result.folders,
        vec![path, temp.path().to_string_lossy().into_owned()]
    );
    assert_eq!(result.files.len(), 1);
    assert_eq!(
        result.files[0].root_folder,
        root.to_string_lossy().into_owned()
    );
}

#[test]
fn ignores_missing_paths_and_file_paths_without_failing() {
    let temp = TestDirectory::new();
    let file = temp.path().join("single.mp3");
    fs::write(&file, b"").expect("create file");
    let missing = temp.path().join("missing");

    let result = scan_folders(&[
        missing.to_string_lossy().into_owned(),
        file.to_string_lossy().into_owned(),
    ]);

    assert!(result.folders.is_empty());
    assert!(result.files.is_empty());
}

#[test]
fn scans_song_metadata_and_keeps_fallback_song_for_unreadable_audio() {
    let temp = TestDirectory::new();
    let root = temp.path().join("music");
    fs::create_dir_all(&root).expect("create root");
    let file = root.join("fallback.mp3");
    fs::write(&file, b"not an audio file").expect("create unreadable audio candidate");

    let result = scan_local_music_folders(
        &[root.to_string_lossy().into_owned()],
        LocalMusicTagPriority::EmbeddedFirst,
    );

    assert_eq!(result.folders, vec![root.to_string_lossy().into_owned()]);
    assert_eq!(result.songs.len(), 1);
    assert_eq!(result.songs[0].name, "fallback");
    assert_eq!(result.songs[0].artist, "未知歌手");
    assert_eq!(
        result.songs[0].local_path.as_deref(),
        Some(file.to_str().unwrap())
    );
    assert_eq!(
        result.songs[0].local_folder.as_deref(),
        Some(root.to_str().unwrap())
    );
    assert!(!result.scanned_at.is_empty());
}

#[test]
fn scans_more_files_than_workers_without_panicking() {
    let temp = TestDirectory::new();
    let root = temp.path().join("music");
    fs::create_dir_all(&root).expect("create root");
    for index in 0..7 {
        fs::write(
            root.join(format!("track-{index}.mp3")),
            b"not an audio file",
        )
        .expect("create unreadable audio candidate");
    }

    let result = scan_local_music_folders(
        &[root.to_string_lossy().into_owned()],
        LocalMusicTagPriority::EmbeddedFirst,
    );

    assert_eq!(result.songs.len(), 7);
    assert!(result.songs.iter().all(|song| song.artist == "未知歌手"));
}

#[test]
fn scan_uses_embedded_metadata_for_real_audio_files() {
    let temp = TestDirectory::new();
    let root = temp.path().join("music");
    fs::create_dir_all(&root).expect("create root");
    let file = root.join("untagged-name.wav");
    write_silent_wav(&file);
    write_local_song_tags(
        &file,
        &LocalSongEmbeddedTags {
            title: Some("Embedded title".to_owned()),
            artist: Some("Embedded artist".to_owned()),
            ..LocalSongEmbeddedTags::default()
        },
    )
    .expect("write embedded audio metadata");

    let result = scan_local_music_folders(
        &[root.to_string_lossy().into_owned()],
        LocalMusicTagPriority::EmbeddedFirst,
    );

    assert_eq!(result.songs.len(), 1);
    assert_eq!(result.songs[0].name, "Embedded title");
    assert_eq!(result.songs[0].artist, "Embedded artist");
    assert_eq!(
        result.songs[0].local_path.as_deref(),
        Some(file.to_str().unwrap())
    );
}

#[test]
fn keeps_folder_names_in_input_order() {
    let temp = TestDirectory::new();
    let a = temp.path().join("阿");
    let ba = temp.path().join("八");
    fs::create_dir_all(&a).expect("create 阿 folder");
    fs::create_dir_all(&ba).expect("create 八 folder");

    let result = scan_folders(&[
        ba.to_string_lossy().into_owned(),
        a.to_string_lossy().into_owned(),
    ]);

    assert_eq!(
        result.folders,
        vec![ba.to_string_lossy(), a.to_string_lossy()]
    );
}

#[test]
fn sorts_song_artists_with_zh_cn_collation() {
    let temp = TestDirectory::new();
    let root = temp.path().join("music");
    fs::create_dir_all(&root).expect("create root");
    for (file_name, title, artist) in [("ba.wav", "八", "八"), ("a.wav", "阿", "阿")] {
        let file = root.join(file_name);
        write_silent_wav(&file);
        write_local_song_tags(
            &file,
            &LocalSongEmbeddedTags {
                title: Some(title.to_owned()),
                artist: Some(artist.to_owned()),
                ..LocalSongEmbeddedTags::default()
            },
        )
        .expect("write embedded audio metadata");
    }

    let result = scan_local_music_folders(
        &[root.to_string_lossy().into_owned()],
        LocalMusicTagPriority::EmbeddedFirst,
    );

    assert_eq!(
        result
            .songs
            .iter()
            .map(|song| song.artist.as_str())
            .collect::<Vec<_>>(),
        vec!["阿", "八"]
    );
}
