//! Download task execution: state transitions, transport and finalization.
//!
//! Mirrors the behaviour of `downloadManager.ts` + `electron/main.ts`:
//! derive a file name rule, write a `<taskId>.download` temporary file, update
//! the task progress, finalize into the target directory (writing embedded
//! metadata and optional external `.lrc`/cover files as warnings) and keep a
//! bounded task history.

use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;

use chrono::{SecondsFormat, Utc};

use crate::download::files::{
    DownloadCover, DownloadFileNameRule, DownloadSong, SongDownloadArtifactInput,
    SongDownloadArtifactResult, finalize_song_download,
};
use crate::download::state::{DownloadState, DownloadTask, DownloadTaskPatch, DownloadTaskStatus};
use crate::download::transport::{
    CancelToken, DownloadSourceType, DownloadTransport, TransportEvent, TransportEventSink,
};
use crate::error::{AppError, AppResult};

/// Input for a single song download.  Callers resolve the playable URL and the
/// optional lyrics/cover before starting the task.
#[derive(Clone, Debug)]
pub struct DownloadSongRequest {
    pub task_id: String,
    pub song_id: String,
    pub song: DownloadSong,
    pub quality: Option<String>,
    pub source: String,
    pub source_type: DownloadSourceType,
    pub target_directory: PathBuf,
    pub file_name_rule: Option<DownloadFileNameRule>,
    pub lyrics: Option<String>,
    pub translation: Option<String>,
    pub romanization: Option<String>,
    pub word_timed_lyrics: Option<String>,
    pub cover_url: Option<String>,
    pub cover: Option<DownloadCover>,
    pub cover_error: Option<String>,
    pub save_external_metadata_files: bool,
    pub created_at: String,
}

/// Inputs passed to the online URL/metadata resolver seam.
///
/// The download runtime deliberately does not know how a provider or LX
/// source resolves a playable URL.  S3 providers/S2 resolver callers adapt to
/// this small contract and return all metadata needed by the finalizer.
#[derive(Clone, Debug)]
pub struct DownloadResolveRequest<'a> {
    pub task_id: &'a str,
    pub song_id: &'a str,
    pub song: &'a DownloadSong,
    pub quality: Option<&'a str>,
}

/// Result of resolving one online download request.
#[derive(Clone, Debug)]
pub struct DownloadResolution {
    pub source: String,
    pub source_type: DownloadSourceType,
    pub quality: Option<String>,
    pub lyrics: Option<String>,
    pub translation: Option<String>,
    pub romanization: Option<String>,
    pub word_timed_lyrics: Option<String>,
    pub cover_url: Option<String>,
    pub cover: Option<DownloadCover>,
    pub cover_error: Option<String>,
}

impl DownloadResolution {
    pub fn remote(source: impl Into<String>) -> Self {
        Self {
            source: source.into(),
            source_type: DownloadSourceType::Remote,
            quality: None,
            lyrics: None,
            translation: None,
            romanization: None,
            word_timed_lyrics: None,
            cover_url: None,
            cover: None,
            cover_error: None,
        }
    }

    pub fn local(source: impl Into<String>) -> Self {
        let mut resolution = Self::remote(source);
        resolution.source_type = DownloadSourceType::Local;
        resolution
    }
}

/// Online URL/lyrics/cover resolver supplied by the provider/LX integration.
///
/// This is intentionally a boxed-future trait instead of an async-trait
/// dependency: callers can use the existing provider/runtime future directly,
/// and tests can provide a deterministic fixture without another crate.
pub trait DownloadOnlineResolver {
    fn resolve<'a>(
        &'a mut self,
        request: DownloadResolveRequest<'a>,
    ) -> Pin<Box<dyn Future<Output = AppResult<DownloadResolution>> + 'a>>;
}

pub use DownloadOnlineResolver as DownloadResolver;
pub use DownloadOnlineResolver as DownloadSourceResolver;

impl DownloadSongRequest {
    pub fn new(
        task_id: impl Into<String>,
        song_id: impl Into<String>,
        song: DownloadSong,
        source: impl Into<String>,
        source_type: DownloadSourceType,
        target_directory: PathBuf,
    ) -> Self {
        Self {
            task_id: task_id.into(),
            song_id: song_id.into(),
            song,
            quality: None,
            source: source.into(),
            source_type,
            target_directory,
            file_name_rule: None,
            lyrics: None,
            translation: None,
            romanization: None,
            word_timed_lyrics: None,
            cover_url: None,
            cover: None,
            cover_error: None,
            save_external_metadata_files: false,
            created_at: now_iso(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct DownloadResult {
    pub task_id: String,
    pub file_path: PathBuf,
    pub warning: Option<String>,
    pub metadata_embedded: bool,
}

/// Cloneable cancellation handle for tasks started by a [`DownloadService`].
#[derive(Clone, Debug, Default)]
pub struct DownloadCancelHandle {
    tokens: Arc<std::sync::Mutex<HashMap<String, CancelToken>>>,
}

impl DownloadCancelHandle {
    pub fn cancel(&self, task_id: &str) -> bool {
        let tokens = self.tokens.lock().expect("download tokens lock");
        match tokens.get(task_id) {
            Some(token) => {
                token.cancel();
                true
            }
            None => false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct DownloadService {
    state: DownloadState,
    cancel_tokens: Arc<std::sync::Mutex<HashMap<String, CancelToken>>>,
}

impl Default for DownloadService {
    fn default() -> Self {
        Self::new(DownloadState::default())
    }
}

impl DownloadService {
    pub fn new(state: DownloadState) -> Self {
        Self {
            state,
            cancel_tokens: Arc::new(std::sync::Mutex::new(HashMap::new())),
        }
    }

    pub fn state(&self) -> &DownloadState {
        &self.state
    }

    pub fn state_mut(&mut self) -> &mut DownloadState {
        &mut self.state
    }

    pub fn cancel(&self, task_id: &str) -> bool {
        self.cancel_handle().cancel(task_id)
    }

    pub fn cancel_handle(&self) -> DownloadCancelHandle {
        DownloadCancelHandle {
            tokens: self.cancel_tokens.clone(),
        }
    }

    /// Remove a task and any leftover temporary file.
    pub fn remove_task(&mut self, task_id: &str) -> bool {
        self.cancel(task_id);
        let task = self.state.tasks.iter().find(|task| task.id == task_id);
        let directory = task.map(|task| PathBuf::from(&task.target_directory));
        if let Some(directory) = directory {
            crate::download::transport::remove_temporary_file(&directory, task_id);
        }
        let before = self.state.tasks.len();
        self.state.remove_task(task_id);
        self.state.tasks.len() != before
    }

    pub fn clear_completed(&mut self) {
        self.state.clear_completed();
    }

    pub fn clear_failed(&mut self) {
        self.state.clear_failed();
    }

    /// Cancel every pending/downloading task and clean its temporary file.
    pub fn clear_downloading(&mut self) {
        let active: Vec<String> = self
            .state
            .tasks
            .iter()
            .filter(|task| {
                matches!(
                    task.status,
                    DownloadTaskStatus::Pending | DownloadTaskStatus::Downloading
                )
            })
            .map(|task| task.id.clone())
            .collect();
        for task_id in active {
            self.cancel(&task_id);
        }
        self.state.clear_downloading();
    }

    /// Execute a download to completion.
    ///
    /// Task state is observable through [`Self::state`] and through the event
    /// sink.  A finalization warning does not mark a completed audio file as
    /// failed; a transport failure marks the task failed and stores the error.
    pub async fn run_download(
        &mut self,
        request: DownloadSongRequest,
        sink: Option<&TransportEventSink>,
    ) -> AppResult<DownloadResult> {
        let target_directory = request.target_directory.clone();
        if target_directory.as_os_str().is_empty() {
            return Err(AppError::InvalidInput("下载目录尚未初始化".to_owned()));
        }
        if request.source.trim().is_empty() {
            let message = if request.source_type == DownloadSourceType::Local {
                "本地歌曲缺少文件路径".to_owned()
            } else {
                "下载链接为空".to_owned()
            };
            return Err(AppError::InvalidInput(message));
        }
        let created_at = if request.created_at.is_empty() {
            now_iso()
        } else {
            request.created_at.clone()
        };

        self.state.upsert_task(DownloadTask {
            id: request.task_id.clone(),
            song_id: request.song_id.clone(),
            song_name: request.song.title.clone(),
            artist: request.song.artist.clone(),
            album: request.song.album.clone(),
            quality: request.quality.clone(),
            status: DownloadTaskStatus::Pending,
            progress: 0.0,
            target_directory: target_directory.to_string_lossy().into_owned(),
            file_path: None,
            error: None,
            warning: None,
            created_at: created_at.clone(),
            updated_at: created_at.clone(),
        });

        let transport = DownloadTransport::new(
            request.task_id.clone(),
            &target_directory,
            request.source.clone(),
            request.source_type,
        );
        let cancel = transport.cancel_token();
        self.cancel_tokens
            .lock()
            .expect("download tokens lock")
            .insert(request.task_id.clone(), cancel);

        let task_id = request.task_id.clone();
        let collected = Arc::new(std::sync::Mutex::new(Vec::<TransportEvent>::new()));
        let collected_sink = collected.clone();
        let task_state_events = sink.cloned();
        let forwarding: TransportEventSink = Arc::new(move |event| {
            collected_sink
                .lock()
                .expect("events lock")
                .push(event.clone());
            if let Some(events) = &task_state_events {
                events(event);
            }
        });

        let transport_result = transport.run(&forwarding).await;

        // Fold the emitted events into the observable task state.
        let events = collected.lock().expect("events lock").clone();
        for event in events {
            match event {
                TransportEvent::Started { .. } => {
                    self.state.update_task(
                        &task_id,
                        DownloadTaskPatch {
                            status: Some(DownloadTaskStatus::Downloading),
                            progress: Some(0.0),
                            ..DownloadTaskPatch::default()
                        },
                        &now_iso(),
                    );
                }
                TransportEvent::Progress { progress, .. } => {
                    self.state.update_task(
                        &task_id,
                        DownloadTaskPatch {
                            status: Some(DownloadTaskStatus::Downloading),
                            progress: Some(progress),
                            ..DownloadTaskPatch::default()
                        },
                        &now_iso(),
                    );
                }
                TransportEvent::Failed { message, .. } => {
                    self.state.update_task(
                        &task_id,
                        DownloadTaskPatch {
                            status: Some(DownloadTaskStatus::Failed),
                            progress: Some(0.0),
                            error: Some(Some(message)),
                            ..DownloadTaskPatch::default()
                        },
                        &now_iso(),
                    );
                }
                TransportEvent::Cancelled { .. } => {
                    self.state.update_task(
                        &task_id,
                        DownloadTaskPatch {
                            status: Some(DownloadTaskStatus::Failed),
                            progress: Some(0.0),
                            error: Some(Some("下载已取消".to_owned())),
                            ..DownloadTaskPatch::default()
                        },
                        &now_iso(),
                    );
                }
                TransportEvent::Completed { .. } => {}
            }
        }

        self.cancel_tokens
            .lock()
            .expect("download tokens lock")
            .remove(&task_id);

        let output = match transport_result {
            Ok(output) => output,
            Err(error) => {
                if matches!(error, AppError::Cancelled) {
                    return Err(AppError::Cancelled);
                }
                return Err(error);
            }
        };

        let finalized = finalize_song_download(SongDownloadArtifactInput {
            temporary_audio: &output.temporary_path,
            target_directory: &target_directory,
            source: &request.source,
            audio_mime_type: output.mime_type.as_deref(),
            song: request.song,
            file_name_rule: request.file_name_rule,
            lyrics: request.lyrics,
            translation: request.translation,
            romanization: request.romanization,
            word_timed_lyrics: request.word_timed_lyrics,
            cover_url: request.cover_url,
            cover: request.cover,
            cover_error: request.cover_error,
            save_external_metadata_files: request.save_external_metadata_files,
        });

        match finalized {
            Ok(SongDownloadArtifactResult {
                file_path,
                warning,
                metadata_embedded,
            }) => {
                self.state.update_task(
                    &task_id,
                    DownloadTaskPatch {
                        status: Some(DownloadTaskStatus::Completed),
                        progress: Some(100.0),
                        file_path: Some(Some(file_path.to_string_lossy().into_owned())),
                        warning: Some(warning.clone()),
                        error: Some(None),
                        ..DownloadTaskPatch::default()
                    },
                    &now_iso(),
                );
                Ok(DownloadResult {
                    task_id,
                    file_path,
                    warning,
                    metadata_embedded,
                })
            }
            Err(error) => {
                // The temporary file may still exist if the rename failed; the
                // finalizer owns cleanup of its own temporary inputs.
                let _ = std::fs::remove_file(&output.temporary_path);
                self.state.update_task(
                    &task_id,
                    DownloadTaskPatch {
                        status: Some(DownloadTaskStatus::Failed),
                        progress: Some(0.0),
                        error: Some(Some(error.to_string())),
                        ..DownloadTaskPatch::default()
                    },
                    &now_iso(),
                );
                Err(error)
            }
        }
    }

    /// Resolve an online source and execute the normal transport/finalizer
    /// path.  Providers only implement [`DownloadResolver`]; task state,
    /// cancellation, progress, metadata tags and sidecars remain centralized
    /// here.
    pub async fn run_download_with_resolver<R: DownloadOnlineResolver + ?Sized>(
        &mut self,
        mut request: DownloadSongRequest,
        resolver: &mut R,
        sink: Option<&TransportEventSink>,
    ) -> AppResult<DownloadResult> {
        if request.target_directory.as_os_str().is_empty() {
            return Err(AppError::InvalidInput("下载目录尚未初始化".to_owned()));
        }
        let resolution = resolver
            .resolve(DownloadResolveRequest {
                task_id: &request.task_id,
                song_id: &request.song_id,
                song: &request.song,
                quality: request.quality.as_deref(),
            })
            .await?;
        if resolution.source.trim().is_empty() {
            return Err(AppError::InvalidInput("下载链接为空".to_owned()));
        }
        request.source = resolution.source;
        request.source_type = resolution.source_type;
        request.quality = resolution.quality.or(request.quality);
        request.lyrics = resolution.lyrics.or(request.lyrics);
        request.translation = resolution.translation.or(request.translation);
        request.romanization = resolution.romanization.or(request.romanization);
        request.word_timed_lyrics = resolution.word_timed_lyrics.or(request.word_timed_lyrics);
        request.cover_url = resolution.cover_url.or(request.cover_url);
        request.cover = resolution.cover.or(request.cover);
        request.cover_error = resolution.cover_error.or(request.cover_error);
        self.run_download(request, sink).await
    }

    /// Alias emphasizing that the source/metadata resolution is part of the
    /// online download caller path.
    pub async fn run_online_download<R: DownloadOnlineResolver + ?Sized>(
        &mut self,
        request: DownloadSongRequest,
        resolver: &mut R,
        sink: Option<&TransportEventSink>,
    ) -> AppResult<DownloadResult> {
        self.run_download_with_resolver(request, resolver, sink)
            .await
    }
}

pub fn now_iso() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// Convenience for tests and callers that only need the sink type.
pub fn noop_sink() -> TransportEventSink {
    Arc::new(|_| {})
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::{Read as _, Write as _};
    use std::net::TcpListener;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir() -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("sollin-download-service-{unique}"));
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn song_request(
        directory: PathBuf,
        task_id: &str,
        source: String,
        source_type: DownloadSourceType,
    ) -> DownloadSongRequest {
        DownloadSongRequest::new(
            task_id,
            "song-1",
            DownloadSong {
                title: "Song".to_owned(),
                artist: "Artist".to_owned(),
                album: "Album".to_owned(),
            },
            source,
            source_type,
            directory,
        )
    }

    fn spawn_http_server(body: &'static [u8]) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut chunk = [0; 1024];
            loop {
                let size = stream.read(&mut chunk).unwrap();
                if size == 0 {
                    break;
                }
                if chunk[..size].windows(4).any(|window| window == b"\r\n\r\n") {
                    break;
                }
            }
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: audio/mpeg\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(header.as_bytes()).unwrap();
            stream.write_all(body).unwrap();
        });
        format!("http://{address}/song.mp3")
    }

    #[tokio::test]
    async fn remote_download_creates_task_completes_and_keeps_history() {
        let directory = temp_dir();
        let url = spawn_http_server(b"audio-bytes");
        let mut service = DownloadService::default();
        let events = Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink_events = events.clone();
        let sink: TransportEventSink = Arc::new(move |event| {
            sink_events.lock().unwrap().push(event);
        });
        let result = service
            .run_download(
                song_request(directory.clone(), "task-a", url, DownloadSourceType::Remote),
                Some(&sink),
            )
            .await
            .unwrap();
        assert_eq!(result.task_id, "task-a");
        assert!(result.file_path.exists());
        assert_eq!(fs::read(&result.file_path).unwrap(), b"audio-bytes");
        let task = service
            .state()
            .tasks
            .iter()
            .find(|task| task.id == "task-a")
            .unwrap();
        assert_eq!(task.status, DownloadTaskStatus::Completed);
        assert_eq!(task.progress, 100.0);
        assert_eq!(
            task.file_path.as_deref(),
            Some(result.file_path.to_string_lossy().as_ref())
        );
        assert!(matches!(
            events.lock().unwrap().last(),
            Some(TransportEvent::Completed { .. })
        ));
        fs::remove_dir_all(directory).unwrap();
    }

    #[tokio::test]
    async fn local_missing_source_returns_error_without_creating_a_task() {
        let directory = temp_dir();
        let mut service = DownloadService::default();
        let error = service
            .run_download(
                song_request(
                    directory.clone(),
                    "task-b",
                    directory.join("missing.mp3").to_string_lossy().into_owned(),
                    DownloadSourceType::Local,
                ),
                None,
            )
            .await
            .unwrap_err();
        assert!(matches!(error, AppError::Storage(_)));
        let task = service
            .state()
            .tasks
            .iter()
            .find(|task| task.id == "task-b")
            .unwrap();
        assert_eq!(task.status, DownloadTaskStatus::Failed);
        assert!(task.error.is_some());
        assert!(!directory.join("task-b.download").exists());
        fs::remove_dir_all(directory).unwrap();
    }

    #[tokio::test]
    async fn empty_source_and_directory_are_rejected_before_task_creation() {
        let mut service = DownloadService::default();
        let error = service
            .run_download(
                DownloadSongRequest::new(
                    "task-c",
                    "song",
                    DownloadSong {
                        title: "t".into(),
                        artist: "a".into(),
                        album: "b".into(),
                    },
                    " ",
                    DownloadSourceType::Remote,
                    PathBuf::from("/tmp"),
                ),
                None,
            )
            .await
            .unwrap_err();
        assert!(matches!(error, AppError::InvalidInput(_)));
        assert!(service.state().tasks.is_empty());

        let error = service
            .run_download(
                song_request(
                    PathBuf::new(),
                    "task-d",
                    "http://example.test/a.mp3".into(),
                    DownloadSourceType::Remote,
                ),
                None,
            )
            .await
            .unwrap_err();
        assert!(matches!(error, AppError::InvalidInput(_)));
        assert!(service.state().tasks.is_empty());
    }

    #[tokio::test]
    async fn cancelled_during_download_reports_cancelled_and_cleans_up() {
        let directory = temp_dir();
        // Server sends headers immediately, then stalls so the download stays active.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut chunk = [0; 1024];
            loop {
                let size = stream.read(&mut chunk).unwrap();
                if size == 0 {
                    break;
                }
                if chunk[..size].windows(4).any(|window| window == b"\r\n\r\n") {
                    break;
                }
            }
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: audio/mpeg\r\nContent-Length: 100000\r\nConnection: close\r\n\r\n")
                .unwrap();
            stream.write_all(&[b'x'; 64]).unwrap();
            stream.flush().unwrap();
            std::thread::sleep(std::time::Duration::from_secs(2));
        });
        let mut service = DownloadService::default();
        let cancel = service.cancel_handle();
        let started = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let started_flag = started.clone();
        let sink: TransportEventSink = Arc::new(move |event| {
            if matches!(event, TransportEvent::Started { .. }) {
                started_flag.store(true, std::sync::atomic::Ordering::SeqCst);
            }
        });
        let req = song_request(
            directory.clone(),
            "task-e",
            format!("http://{address}/slow.mp3"),
            DownloadSourceType::Remote,
        );
        let runner = tokio::spawn(async move {
            let result = service.run_download(req, Some(&sink)).await;
            (service, result)
        });
        while !started.load(std::sync::atomic::Ordering::SeqCst) {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert!(cancel.cancel("task-e"));
        let (mut service, result) = runner.await.unwrap();
        assert_eq!(result.unwrap_err(), AppError::Cancelled);
        let task = service
            .state()
            .tasks
            .iter()
            .find(|task| task.id == "task-e")
            .unwrap();
        assert_eq!(task.status, DownloadTaskStatus::Failed);
        assert!(!directory.join("task-e.download").exists());
        assert!(service.remove_task("task-e"));
        assert!(service.state().tasks.is_empty());
        fs::remove_dir_all(directory).unwrap();
    }
}
