//! Streaming download transport for native hosts.
//!
//! The transport writes incoming bytes to a `<taskId>.download` temporary file,
//! reports throttled progress, honours cancellation and removes partial files
//! on failure or cancellation.  The finalizer in [`super::files`] renames the
//! temporary file and embeds metadata; this module never mutates the target
//! directory beyond the temporary file.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use reqwest::Client;
use tokio::sync::Notify;
use url::Url;

use crate::error::{AppError, AppResult};

/// How often (in bytes) progress is reported while downloading.
pub const PROGRESS_REPORT_STEP_BYTES: u64 = 256 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub enum TransportEvent {
    /// Download started. `total_bytes` is `None` when the response had no
    /// content length.
    Started {
        task_id: String,
        total_bytes: Option<u64>,
    },
    Progress {
        task_id: String,
        downloaded_bytes: u64,
        total_bytes: Option<u64>,
        progress: f64,
    },
    Completed {
        task_id: String,
        temporary_path: PathBuf,
        downloaded_bytes: u64,
        total_bytes: Option<u64>,
    },
    Cancelled {
        task_id: String,
    },
    Failed {
        task_id: String,
        message: String,
    },
}

pub type TransportEventSink = Arc<dyn Fn(TransportEvent) + Send + Sync>;

/// Shared cancellation token for one download task.
#[derive(Clone, Debug, Default)]
pub struct CancelToken {
    cancelled: Arc<AtomicBool>,
    notify: Arc<Notify>,
}

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    /// Resolve once cancellation is requested.
    pub async fn cancelled(&self) {
        if self.is_cancelled() {
            return;
        }
        let notified = self.notify.notified();
        if self.is_cancelled() {
            return;
        }
        notified.await;
    }
}

#[derive(Clone, Debug)]
pub struct DownloadTransport {
    task_id: String,
    target_directory: PathBuf,
    source: String,
    source_type: DownloadSourceType,
    client: Client,
    progress_step: u64,
    cancel: CancelToken,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DownloadSourceType {
    Remote,
    Local,
}

impl DownloadSourceType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Remote => "remote",
            Self::Local => "local",
        }
    }
}

#[derive(Clone, Debug)]
pub struct DownloadTransportOutput {
    pub temporary_path: PathBuf,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub mime_type: Option<String>,
}

impl DownloadTransport {
    pub fn new(
        task_id: impl Into<String>,
        target_directory: impl AsRef<Path>,
        source: impl Into<String>,
        source_type: DownloadSourceType,
    ) -> Self {
        Self {
            task_id: task_id.into(),
            target_directory: target_directory.as_ref().to_path_buf(),
            source: source.into(),
            source_type,
            client: Client::new(),
            progress_step: PROGRESS_REPORT_STEP_BYTES,
            cancel: CancelToken::new(),
        }
    }

    pub fn with_progress_step(mut self, step: u64) -> Self {
        self.progress_step = step.max(1);
        self
    }

    pub fn cancel_token(&self) -> CancelToken {
        self.cancel.clone()
    }

    /// The temporary path for this task; `remove_temporary_file` uses the same
    /// naming rule.
    pub fn temporary_path(&self) -> PathBuf {
        temporary_path_for(&self.target_directory, &self.task_id)
    }

    pub async fn run(&self, sink: &TransportEventSink) -> AppResult<DownloadTransportOutput> {
        let temporary_path = self.temporary_path();
        fs::create_dir_all(&self.target_directory)
            .map_err(|error| AppError::Storage(format!("无法创建下载目录：{error}")))?;
        let result = match self.source_type {
            DownloadSourceType::Local => self.copy_local(&temporary_path, sink).await,
            // A resolver may return a `file://` URL for a local song while the
            // request still carries the remote source type.  Keep the same
            // native file boundary as the legacy Electron flow instead of
            // asking reqwest to fetch a file URL.
            DownloadSourceType::Remote if is_file_url(&self.source) => {
                self.copy_local(&temporary_path, sink).await
            }
            DownloadSourceType::Remote => self.fetch_remote(&temporary_path, sink).await,
        };
        match result {
            Ok(output) => {
                sink(TransportEvent::Completed {
                    task_id: self.task_id.clone(),
                    temporary_path: output.temporary_path.clone(),
                    downloaded_bytes: output.downloaded_bytes,
                    total_bytes: output.total_bytes,
                });
                Ok(output)
            }
            Err(error) => {
                let _ = fs::remove_file(&temporary_path);
                if self.cancel.is_cancelled() || matches!(error, AppError::Cancelled) {
                    sink(TransportEvent::Cancelled {
                        task_id: self.task_id.clone(),
                    });
                    Err(AppError::Cancelled)
                } else {
                    sink(TransportEvent::Failed {
                        task_id: self.task_id.clone(),
                        message: error.to_string(),
                    });
                    Err(error)
                }
            }
        }
    }

    async fn copy_local(
        &self,
        temporary_path: &Path,
        sink: &TransportEventSink,
    ) -> AppResult<DownloadTransportOutput> {
        if self.cancel.is_cancelled() {
            return Err(AppError::Cancelled);
        }
        let source_path = local_path_from_source(&self.source)?;
        let metadata = fs::metadata(&source_path)
            .map_err(|error| AppError::Storage(format!("无法读取本地音频文件：{error}")))?;
        let total = metadata.len();
        sink(TransportEvent::Started {
            task_id: self.task_id.clone(),
            total_bytes: Some(total),
        });
        let mut input = File::open(&source_path)
            .map_err(|error| AppError::Storage(format!("无法打开本地音频文件：{error}")))?;
        let mut output = File::create(temporary_path)
            .map_err(|error| AppError::Storage(format!("无法创建临时下载文件：{error}")))?;
        let mut downloaded = 0_u64;
        let mut reported = 0_u64;
        let mut buffer = vec![0_u8; 64 * 1024];
        loop {
            if self.cancel.is_cancelled() {
                return Err(AppError::Cancelled);
            }
            use std::io::Read;
            let read = input
                .read(&mut buffer)
                .map_err(|error| AppError::Storage(format!("读取本地音频失败：{error}")))?;
            if read == 0 {
                break;
            }
            output
                .write_all(&buffer[..read])
                .map_err(|error| AppError::Storage(format!("写入临时文件失败：{error}")))?;
            downloaded += read as u64;
            if downloaded.saturating_sub(reported) >= self.progress_step {
                reported = downloaded;
                sink(progress_event(&self.task_id, downloaded, Some(total)));
            }
        }
        sink(progress_event(&self.task_id, downloaded, Some(total)));
        output
            .flush()
            .map_err(|error| AppError::Storage(format!("刷新临时文件失败：{error}")))?;
        Ok(DownloadTransportOutput {
            temporary_path: temporary_path.to_path_buf(),
            downloaded_bytes: downloaded,
            total_bytes: Some(total),
            mime_type: None,
        })
    }

    async fn fetch_remote(
        &self,
        temporary_path: &Path,
        sink: &TransportEventSink,
    ) -> AppResult<DownloadTransportOutput> {
        if self.cancel.is_cancelled() {
            return Err(AppError::Cancelled);
        }
        let response = tokio::select! {
            _ = self.cancel.cancelled() => return Err(AppError::Cancelled),
            response = self.client.get(&self.source).send() => {
                response.map_err(|error| AppError::Network(format!("下载请求失败：{error}")))?
            }
        };
        if !response.status().is_success() {
            return Err(AppError::Network(format!(
                "下载请求失败，HTTP {}",
                response.status().as_u16()
            )));
        }
        let total = response.content_length().or_else(|| {
            response
                .headers()
                .get("content-length")
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.parse().ok())
        });
        let mime_type = response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        sink(TransportEvent::Started {
            task_id: self.task_id.clone(),
            total_bytes: total,
        });
        let mut response = response;
        let mut output = File::create(temporary_path)
            .map_err(|error| AppError::Storage(format!("无法创建临时下载文件：{error}")))?;
        let mut downloaded = 0_u64;
        let mut reported = 0_u64;
        loop {
            let chunk = tokio::select! {
                _ = self.cancel.cancelled() => return Err(AppError::Cancelled),
                chunk = response.chunk() => chunk,
            };
            let bytes = match chunk {
                Ok(Some(bytes)) => bytes,
                Ok(None) => break,
                Err(error) => {
                    return Err(AppError::Network(format!("下载流读取失败：{error}")));
                }
            };
            output
                .write_all(&bytes)
                .map_err(|error| AppError::Storage(format!("写入临时文件失败：{error}")))?;
            downloaded += bytes.len() as u64;
            if downloaded.saturating_sub(reported) >= self.progress_step {
                reported = downloaded;
                sink(progress_event(&self.task_id, downloaded, total));
            }
        }
        sink(progress_event(&self.task_id, downloaded, total));
        output
            .flush()
            .map_err(|error| AppError::Storage(format!("刷新临时文件失败：{error}")))?;
        Ok(DownloadTransportOutput {
            temporary_path: temporary_path.to_path_buf(),
            downloaded_bytes: downloaded,
            total_bytes: total,
            mime_type,
        })
    }
}

pub fn progress_event(task_id: &str, downloaded: u64, total: Option<u64>) -> TransportEvent {
    let progress = match total {
        Some(total) if total > 0 => ((downloaded as f64 / total as f64) * 100.0).clamp(0.0, 100.0),
        _ => 0.0,
    };
    TransportEvent::Progress {
        task_id: task_id.to_owned(),
        downloaded_bytes: downloaded,
        total_bytes: total,
        progress,
    }
}

pub fn temporary_path_for(directory: &Path, task_id: &str) -> PathBuf {
    directory.join(format!("{task_id}.download"))
}

/// Removes a leftover temporary file for a task (used by remove/clear actions).
pub fn remove_temporary_file(directory: &Path, task_id: &str) -> bool {
    fs::remove_file(temporary_path_for(directory, task_id)).is_ok()
}

/// Return the native path represented by a local download source.
///
/// Plain paths are accepted for compatibility with the desktop caller.  A
/// `file://` URL is decoded with the URL crate so spaces and non-ASCII paths
/// round-trip correctly.  HTTP/data sources are not local files and produce a
/// clear input error rather than being interpreted as a relative path.
pub fn local_path_from_source(source: &str) -> AppResult<PathBuf> {
    let source = source.trim();
    if source.is_empty() {
        return Err(AppError::InvalidInput("本地歌曲缺少文件路径".to_owned()));
    }
    if is_file_url(source) {
        return Url::parse(source)
            .map_err(|error| AppError::InvalidInput(format!("无效的本地文件 URL：{error}")))?
            .to_file_path()
            .map_err(|_| AppError::InvalidInput("无效的本地文件 URL".to_owned()));
    }
    if Url::parse(source)
        .ok()
        .is_some_and(|url| matches!(url.scheme(), "http" | "https" | "data"))
    {
        return Err(AppError::InvalidInput("本地歌曲缺少文件路径".to_owned()));
    }
    Ok(PathBuf::from(source))
}

fn is_file_url(source: &str) -> bool {
    Url::parse(source)
        .ok()
        .is_some_and(|url| url.scheme().eq_ignore_ascii_case("file"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read as _;
    use std::net::TcpListener;
    use std::sync::Mutex;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir() -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("sollin-download-transport-{unique}"));
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn collect() -> (TransportEventSink, Arc<Mutex<Vec<TransportEvent>>>) {
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink_events = events.clone();
        let sink: TransportEventSink = Arc::new(move |event| {
            sink_events.lock().unwrap().push(event);
        });
        (sink, events)
    }

    fn spawn_http_server(body: &'static [u8], content_type: &'static str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut chunk = [0; 1024];
            loop {
                let size = stream.read(&mut chunk).unwrap();
                if size == 0 {
                    break;
                }
                request.extend_from_slice(&chunk[..size]);
                if request.windows(4).any(|window| window == b"\r\n\r\n") {
                    break;
                }
            }
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(header.as_bytes()).unwrap();
            stream.write_all(body).unwrap();
        });
        format!("http://{address}/song.mp3")
    }

    #[tokio::test]
    async fn remote_download_streams_to_temp_file_and_reports_progress() {
        let directory = temp_dir();
        let url = spawn_http_server(b"abcdefghijklmnopqrstuvwxyz", "audio/mpeg");
        let transport =
            DownloadTransport::new("task-1", &directory, url, DownloadSourceType::Remote)
                .with_progress_step(10);
        let (sink, events) = collect();
        let output = transport.run(&sink).await.unwrap();
        assert_eq!(output.downloaded_bytes, 26);
        assert_eq!(output.total_bytes, Some(26));
        assert_eq!(output.mime_type.as_deref(), Some("audio/mpeg"));
        assert_eq!(
            fs::read(&output.temporary_path).unwrap(),
            b"abcdefghijklmnopqrstuvwxyz"
        );
        let events = events.lock().unwrap();
        assert!(matches!(
            events.first(),
            Some(TransportEvent::Started { .. })
        ));
        let last_progress = events
            .iter()
            .rev()
            .find_map(|event| match event {
                TransportEvent::Progress { progress, .. } => Some(*progress),
                _ => None,
            })
            .unwrap();
        assert_eq!(last_progress, 100.0);
        assert!(matches!(
            events.last(),
            Some(TransportEvent::Completed { .. })
        ));
        fs::remove_dir_all(directory).unwrap();
    }

    #[tokio::test]
    async fn http_error_removes_the_temporary_file_and_reports_failure() {
        let directory = temp_dir();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut chunk = [0; 1024];
            let _ = stream.read(&mut chunk);
            stream
                .write_all(b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .unwrap();
        });
        let transport = DownloadTransport::new(
            "task-2",
            &directory,
            format!("http://{address}/song.mp3"),
            DownloadSourceType::Remote,
        );
        let temporary = transport.temporary_path();
        let (sink, events) = collect();
        let error = transport.run(&sink).await.unwrap_err();
        assert!(matches!(error, AppError::Network(_)));
        assert!(!temporary.exists());
        let events = events.lock().unwrap();
        assert!(matches!(events.last(), Some(TransportEvent::Failed { .. })));
        fs::remove_dir_all(directory).unwrap();
    }

    #[tokio::test]
    async fn local_download_copies_bytes_and_rejects_missing_source() {
        let directory = temp_dir();
        let source = directory.join("source.mp3");
        fs::write(&source, b"localsong").unwrap();
        let transport = DownloadTransport::new(
            "task-3",
            &directory,
            source.to_string_lossy(),
            DownloadSourceType::Local,
        );
        let (sink, _) = collect();
        let output = transport.run(&sink).await.unwrap();
        assert_eq!(fs::read(&output.temporary_path).unwrap(), b"localsong");

        let missing = DownloadTransport::new(
            "task-4",
            &directory,
            directory.join("missing.mp3").to_string_lossy(),
            DownloadSourceType::Local,
        );
        let (sink, events) = collect();
        assert!(missing.run(&sink).await.is_err());
        assert!(!missing.temporary_path().exists());
        assert!(matches!(
            events.lock().unwrap().last(),
            Some(TransportEvent::Failed { .. })
        ));
        fs::remove_dir_all(directory).unwrap();
    }

    #[tokio::test]
    async fn cancel_token_stops_before_writing_and_cleans_up() {
        let directory = temp_dir();
        let transport = DownloadTransport::new(
            "task-5",
            &directory,
            "http://127.0.0.1:9/never.mp3",
            DownloadSourceType::Remote,
        );
        transport.cancel_token().cancel();
        let (sink, events) = collect();
        let error = transport.run(&sink).await.unwrap_err();
        assert_eq!(error, AppError::Cancelled);
        assert!(!transport.temporary_path().exists());
        assert!(matches!(
            events.lock().unwrap().last(),
            Some(TransportEvent::Cancelled { .. })
        ));
        assert!(!remove_temporary_file(&directory, "task-5"));
        fs::remove_dir_all(directory).unwrap();
    }
}
