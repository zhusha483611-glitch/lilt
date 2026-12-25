use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use lilt::download::files::{
    DownloadCover, DownloadFileNameRule, DownloadSong, SongDownloadArtifactInput,
    finalize_song_download,
};
use lilt::download::state::DownloadFileNamePart;
use lofty::file::TaggedFileExt;
use lofty::probe::Probe;
use lofty::tag::ItemKey;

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
        let path = std::env::temp_dir().join(format!("sollin-download-files-{unique}"));
        fs::create_dir_all(&path).expect("create test directory");
        Self(path)
    }

    fn path(&self) -> &Path {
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
fn finalizes_audio_with_collision_safe_names_tags_and_external_lyrics() {
    let directory = TestDirectory::new();
    let temporary_audio = directory.path().join("task.download");
    write_silent_wav(&temporary_audio);
    fs::write(
        directory.path().join("Artist - Song.wav"),
        b"already exists",
    )
    .expect("create colliding final path");

    let result = finalize_song_download(SongDownloadArtifactInput {
        temporary_audio: &temporary_audio,
        target_directory: directory.path(),
        source: "https://media.example/song.wav?token=secret",
        audio_mime_type: Some("audio/wav"),
        song: DownloadSong {
            title: "Song".to_owned(),
            artist: "Artist".to_owned(),
            album: "Album".to_owned(),
        },
        file_name_rule: None,
        lyrics: Some("[00:01.00]line".to_owned()),
        translation: None,
        romanization: None,
        word_timed_lyrics: None,
        cover_url: Some("https://media.example/cover.webp".to_owned()),
        cover: Some(DownloadCover {
            bytes: b"cover-bytes".to_vec(),
            mime_type: Some("image/webp".to_owned()),
        }),
        cover_error: None,
        save_external_metadata_files: true,
    })
    .expect("finalize downloaded audio");

    assert_eq!(
        result.file_path,
        directory.path().join("Artist - Song (1).wav")
    );
    assert!(result.metadata_embedded);
    assert_eq!(
        fs::read_to_string(directory.path().join("Artist - Song.lrc")).unwrap(),
        "[00:01.00]line\n"
    );
    assert_eq!(
        fs::read(directory.path().join("Artist - Song.webp")).unwrap(),
        b"cover-bytes"
    );
    let tagged_file = Probe::open(&result.file_path).unwrap().read().unwrap();
    assert_eq!(tagged_file.primary_tag().unwrap().pictures().len(), 1);
    assert_eq!(
        tagged_file
            .primary_tag()
            .unwrap()
            .get_string(ItemKey::AlbumArtist),
        Some("Artist")
    );
    assert!(!temporary_audio.exists());
}

#[test]
fn naming_rule_and_missing_optional_assets_keep_legacy_warnings() {
    let directory = TestDirectory::new();
    let temporary_audio = directory.path().join("task.download");
    write_silent_wav(&temporary_audio);

    let result = finalize_song_download(SongDownloadArtifactInput {
        temporary_audio: &temporary_audio,
        target_directory: directory.path(),
        source: "https://media.example/song",
        audio_mime_type: Some("audio/wav"),
        song: DownloadSong {
            title: "<song>".to_owned(),
            artist: "Band".to_owned(),
            album: "Record".to_owned(),
        },
        file_name_rule: Some(DownloadFileNameRule {
            enabled: true,
            parts: vec![DownloadFileNamePart::Album, DownloadFileNamePart::Title],
            separator: " | ".to_owned(),
        }),
        lyrics: None,
        translation: None,
        romanization: None,
        word_timed_lyrics: None,
        cover_url: Some("https://media.example/cover.webp".to_owned()),
        cover: None,
        cover_error: None,
        save_external_metadata_files: true,
    })
    .expect("finalize downloaded audio");

    assert_eq!(
        result.file_path,
        directory.path().join("Record ｜ song.wav")
    );
    assert_eq!(
        result.warning.as_deref(),
        Some(
            "音频已下载，但元数据写入失败：封面数据不可用；未获取到歌词，未生成外挂 .lrc 文件；外挂封面写入失败：封面数据不可用"
        )
    );
}

#[test]
fn missing_temporary_audio_fails_without_creating_a_final_audio_file() {
    let directory = TestDirectory::new();
    let temporary_audio = directory.path().join("missing.download");

    let result = finalize_song_download(SongDownloadArtifactInput {
        temporary_audio: &temporary_audio,
        target_directory: directory.path(),
        source: "https://media.example/song.wav",
        audio_mime_type: Some("audio/wav"),
        song: DownloadSong {
            title: "Song".to_owned(),
            artist: "Artist".to_owned(),
            album: "Album".to_owned(),
        },
        file_name_rule: None,
        lyrics: None,
        translation: None,
        romanization: None,
        word_timed_lyrics: None,
        cover_url: None,
        cover: None,
        cover_error: None,
        save_external_metadata_files: false,
    });

    assert!(result.is_err());
    assert!(!directory.path().join("Artist - Song.wav").exists());
}
