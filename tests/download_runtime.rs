#![cfg(not(target_arch = "wasm32"))]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use lilt::download::files::{DownloadSong, SongDownloadArtifactInput, finalize_song_download};
use lilt::download::service::{
    DownloadResolution, DownloadResolver, DownloadService, DownloadSongRequest,
};
use lilt::download::state::{DownloadTaskStatus, download_supported, ensure_download_supported};
use lilt::download::transport::{DownloadSourceType, DownloadTransport, TransportEventSink};
use lilt::error::AppResult;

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
        let path = std::env::temp_dir().join(format!("sollin-download-runtime-{unique}"));
        fs::create_dir_all(&path).expect("create test directory");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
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

fn request(directory: &Path, source: impl Into<String>) -> DownloadSongRequest {
    DownloadSongRequest::new(
        "runtime-task",
        "song-1",
        DownloadSong {
            title: "Song".to_owned(),
            artist: "Artist".to_owned(),
            album: "Album".to_owned(),
        },
        source,
        DownloadSourceType::Local,
        directory.to_path_buf(),
    )
}

#[tokio::test]
async fn file_url_is_copied_through_the_local_transport_boundary() {
    let directory = TestDirectory::new();
    let source = directory.path().join("source file.mp3");
    fs::write(&source, b"local audio").expect("write source");
    let source_url = url::Url::from_file_path(&source)
        .expect("source file URL")
        .to_string();

    let transport = DownloadTransport::new(
        "file-url-task",
        directory.path(),
        source_url,
        DownloadSourceType::Remote,
    );
    let sink: TransportEventSink = std::sync::Arc::new(|_| {});
    let output = transport.run(&sink).await.expect("copy file URL");
    assert_eq!(
        fs::read(output.temporary_path).expect("read temporary"),
        b"local audio"
    );
}

struct FixtureResolver {
    resolution: Option<DownloadResolution>,
}

impl DownloadResolver for FixtureResolver {
    fn resolve<'a>(
        &'a mut self,
        _request: lilt::download::service::DownloadResolveRequest<'a>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = AppResult<DownloadResolution>> + 'a>>
    {
        let resolution = self.resolution.take().expect("resolver is called once");
        Box::pin(async move { Ok(resolution) })
    }
}

#[tokio::test]
async fn online_resolver_seam_feeds_source_quality_and_task_finalizer() {
    let directory = TestDirectory::new();
    let source = directory.path().join("resolved.mp3");
    fs::write(&source, b"resolved audio").expect("write source");
    let source_url = url::Url::from_file_path(&source)
        .expect("source file URL")
        .to_string();
    let mut resolver = FixtureResolver {
        resolution: Some(DownloadResolution {
            source: source_url,
            source_type: DownloadSourceType::Local,
            quality: Some("320k".to_owned()),
            lyrics: Some("[00:01.00]line".to_owned()),
            translation: None,
            romanization: None,
            word_timed_lyrics: None,
            cover_url: None,
            cover: None,
            cover_error: None,
        }),
    };
    let mut service = DownloadService::default();
    let result = service
        .run_online_download(
            request(directory.path(), "resolver-placeholder"),
            &mut resolver,
            None,
        )
        .await
        .expect("run resolved download");

    assert_eq!(
        fs::read(&result.file_path).expect("read final"),
        b"resolved audio"
    );
    let task = service
        .state()
        .tasks
        .iter()
        .find(|task| task.id == "runtime-task")
        .expect("task state");
    assert_eq!(task.status, DownloadTaskStatus::Completed);
    assert_eq!(task.quality.as_deref(), Some("320k"));
    assert_eq!(task.progress, 100.0);
}

#[test]
fn native_download_capability_is_explicit() {
    assert!(download_supported());
    ensure_download_supported().expect("native downloads are supported");
}

#[test]
fn concurrent_finalizers_allocate_distinct_paths_and_leave_no_temp_files() {
    let directory = TestDirectory::new();
    let first_temp = directory.path().join("first.download");
    let second_temp = directory.path().join("second.download");
    write_silent_wav(&first_temp);
    write_silent_wav(&second_temp);
    let target = directory.path().to_path_buf();
    let first_target = target.clone();
    let first = std::thread::spawn(move || {
        finalize_song_download(SongDownloadArtifactInput {
            temporary_audio: &first_temp,
            target_directory: &first_target,
            source: "https://example.test/first.wav",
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
        })
        .expect("first finalizer")
        .file_path
    });
    let second_target = target;
    let second = std::thread::spawn(move || {
        finalize_song_download(SongDownloadArtifactInput {
            temporary_audio: &second_temp,
            target_directory: &second_target,
            source: "https://example.test/second.wav",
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
        })
        .expect("second finalizer")
        .file_path
    });
    let first_path = first.join().expect("first thread");
    let second_path = second.join().expect("second thread");
    assert_ne!(first_path, second_path);
    assert!(first_path.exists());
    assert!(second_path.exists());
    assert!(!directory.path().join("first.download").exists());
    assert!(!directory.path().join("second.download").exists());
}
