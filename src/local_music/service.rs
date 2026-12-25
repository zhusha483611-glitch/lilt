use crate::error::{AppError, AppResult};
#[cfg(not(target_arch = "wasm32"))]
use crate::local_music::library::normalize_folders;
#[cfg(not(target_arch = "wasm32"))]
use crate::local_music::metadata::{read_local_song_metadata, update_local_song_metadata};
use crate::local_music::state::LocalMusicState;
use crate::model::local_metadata::{
    LocalSongMetadataDetail, LocalSongMetadataRequest, LocalSongMetadataUpdatePayload,
};
use crate::model::song::Song;
#[cfg(not(target_arch = "wasm32"))]
use icu_collator::{CollatorBorrowed, CollatorPreferences};
#[cfg(not(target_arch = "wasm32"))]
use icu_locale::locale;

/// User-facing message used when a chooser reports an invalid root.
pub const INVALID_ROOT_ERROR: &str = "未找到可用的本地音乐目录";
/// User-facing explanation for a root rejected during a scan.
pub const INVALID_ROOT_DETAIL: &str = "目录不存在或不是文件夹";
pub const UNSUPPORTED_LOCAL_MUSIC_PLAYBACK: &str = "当前系统暂不支持本地音频转码兜底";
pub const UNSUPPORTED_LOCAL_MUSIC_WEB: &str = "当前环境不支持本地音乐能力";

/// Result returned by the native directory chooser.
///
/// Cancellation is a successful no-op: callers keep the current local library
/// and do not show a scan error. The chooser itself owns all OS-specific UI.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DirectorySelectionResult {
    Cancelled,
    InvalidRoot(String),
    Selected(Vec<String>),
}

/// Observable result of a local-library operation.
#[derive(Clone, Debug, PartialEq)]
pub enum LocalMusicScanOutcome {
    Cancelled,
    Noop,
    Cleared,
    Scanned(LocalMusicScanReport),
}

#[derive(Clone, Debug, PartialEq)]
pub struct LocalMusicScanReport {
    pub result: super::scan::LocalMusicScanResult,
    pub invalid_roots: Vec<InvalidLocalMusicRoot>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InvalidLocalMusicRoot {
    pub path: String,
    pub message: &'static str,
}

/// Application boundary for selecting local roots and updating local-library state.
///
/// The picker is injected so desktop integrations can supply their native chooser
/// without coupling this service to a window toolkit. Scanning and state updates
/// stay in one place, preserving the old store's cancellation, replacement, and
/// error semantics.
#[derive(Clone, Debug, Default)]
pub struct LocalMusicService {
    state: LocalMusicState,
}

impl LocalMusicService {
    pub fn new(state: LocalMusicState) -> Self {
        Self { state }
    }

    pub fn state(&self) -> &LocalMusicState {
        &self.state
    }

    /// Runs the injected directory chooser and scans selected roots.
    ///
    /// A cancelled chooser is deliberately not an error and leaves state
    /// untouched. Errors crossing the chooser boundary become a scan error so
    /// the UI can display the same user-visible message returned to its caller.
    pub fn pick_and_scan<F>(&mut self, picker: F) -> AppResult<LocalMusicScanOutcome>
    where
        F: FnOnce() -> AppResult<DirectorySelectionResult>,
    {
        let selection = match picker() {
            Ok(selection) => selection,
            Err(AppError::Cancelled) => return Ok(LocalMusicScanOutcome::Cancelled),
            Err(error) => {
                self.state.fail_scan(error.to_string());
                return Err(error);
            }
        };

        match selection {
            DirectorySelectionResult::Cancelled => Ok(LocalMusicScanOutcome::Cancelled),
            DirectorySelectionResult::InvalidRoot(message) => {
                let message = if message.trim().is_empty() {
                    INVALID_ROOT_ERROR.to_owned()
                } else {
                    message
                };
                let error = AppError::InvalidInput(message);
                self.state.fail_scan(error.to_string());
                Err(error)
            }
            DirectorySelectionResult::Selected(roots) if roots.is_empty() => {
                Ok(LocalMusicScanOutcome::Noop)
            }
            DirectorySelectionResult::Selected(roots) => {
                let mut merged = self.state.folders.clone();
                merged.extend(roots);
                self.scan_roots(&merged)
            }
        }
    }

    /// Scans roots and replaces the state with the complete result.
    ///
    /// Blank and duplicate roots are ignored by the scanner. Missing or
    /// inaccessible roots are dropped; if no usable root remains, the result is
    /// an empty library (matching the Electron store contract).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn scan_roots(&mut self, roots: &[String]) -> AppResult<LocalMusicScanOutcome> {
        let mut roots = normalize_folders(roots);
        if roots.is_empty() {
            self.state.clear_folders();
            return Ok(LocalMusicScanOutcome::Cleared);
        }
        let collator = CollatorBorrowed::try_new(
            CollatorPreferences::from(locale!("zh-CN")),
            Default::default(),
        )
        .expect("the compiled zh-CN collation data is available");
        roots.sort_by(|left, right| collator.compare(left, right));

        self.state.begin_scan();
        let mut seen = std::collections::HashSet::new();
        let mut invalid_roots = Vec::new();
        for root in &roots {
            if !seen.insert(root.to_owned()) {
                continue;
            }
            if !std::path::Path::new(root).is_dir() {
                invalid_roots.push(InvalidLocalMusicRoot {
                    path: root.clone(),
                    message: INVALID_ROOT_DETAIL,
                });
            }
        }
        let result = super::scan::scan_local_music_folders(&roots, self.state.tag_priority);
        self.state.complete_scan(
            result.folders.clone(),
            result.songs.clone(),
            result.scanned_at.clone(),
        );
        Ok(LocalMusicScanOutcome::Scanned(LocalMusicScanReport {
            result,
            invalid_roots,
        }))
    }

    /// Re-scans saved roots. An empty saved-root list is a no-op.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn rescan(&mut self) -> AppResult<LocalMusicScanOutcome> {
        if self.state.folders.is_empty() {
            return Ok(LocalMusicScanOutcome::Noop);
        }
        let roots = self.state.folders.clone();
        self.scan_roots(&roots)
    }

    pub fn set_tag_priority(&mut self, priority: crate::local_music::state::LocalMusicTagPriority) {
        self.state.tag_priority = priority;
    }

    /// Removes one saved root and rescans the remaining roots.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn remove_folder(&mut self, folder: &str) -> AppResult<LocalMusicScanOutcome> {
        let next_roots = self
            .state
            .folders
            .iter()
            .filter(|current| current.as_str() != folder)
            .cloned()
            .collect::<Vec<_>>();
        self.scan_roots(&next_roots)
    }

    pub fn clear_folders(&mut self) -> LocalMusicScanOutcome {
        self.state.clear_folders();
        LocalMusicScanOutcome::Cleared
    }

    pub fn replace_song(&mut self, song: &Song) -> bool {
        self.state.replace_song(song)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn get_song_metadata(
        &self,
        request: &LocalSongMetadataRequest,
    ) -> AppResult<LocalSongMetadataDetail> {
        read_local_song_metadata(
            std::path::Path::new(&request.file_path),
            request.root_folder_path.as_deref(),
            self.state.tag_priority
                == crate::local_music::state::LocalMusicTagPriority::ExternalFirst,
            request.skip_external_fallback.unwrap_or(false),
        )
    }

    #[cfg(target_arch = "wasm32")]
    pub fn get_song_metadata(
        &self,
        request: &LocalSongMetadataRequest,
    ) -> AppResult<LocalSongMetadataDetail> {
        let _ = request;
        Err(AppError::Platform(UNSUPPORTED_LOCAL_MUSIC_WEB.to_owned()))
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn update_song_metadata(
        &self,
        payload: &LocalSongMetadataUpdatePayload,
    ) -> AppResult<LocalSongMetadataDetail> {
        update_local_song_metadata(
            payload,
            self.state.tag_priority
                == crate::local_music::state::LocalMusicTagPriority::ExternalFirst,
        )
    }

    #[cfg(target_arch = "wasm32")]
    pub fn update_song_metadata(
        &self,
        payload: &LocalSongMetadataUpdatePayload,
    ) -> AppResult<LocalSongMetadataDetail> {
        let _ = payload;
        Err(AppError::Platform(UNSUPPORTED_LOCAL_MUSIC_WEB.to_owned()))
    }

    /// Prepare a local file for an audio host after direct playback fails.
    ///
    /// macOS uses the same `afconvert` WAV fallback as the legacy desktop
    /// process. Other native systems report the explicit unsupported result;
    /// the caller can keep the original playback error visible.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn prepare_playback(&self, file_path: &str) -> AppResult<String> {
        prepare_local_music_playback(file_path)
    }

    /// Browser builds cannot access local filesystem paths or invoke a native
    /// converter. Keep this as an explicit capability error rather than a
    /// silent no-op.
    #[cfg(target_arch = "wasm32")]
    pub fn prepare_playback(&self, file_path: &str) -> AppResult<String> {
        let _ = file_path;
        Err(AppError::Platform(UNSUPPORTED_LOCAL_MUSIC_WEB.to_owned()))
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn prepare_local_music_playback(file_path: &str) -> AppResult<String> {
    use std::fs;
    use std::path::PathBuf;
    use std::process::Command;

    use sha1::{Digest, Sha1};
    use url::Url;

    let normalized_path = file_path.trim();
    if normalized_path.is_empty() {
        return Err(AppError::InvalidInput("无效的本地文件路径".to_owned()));
    }
    if !cfg!(target_os = "macos") {
        return Err(AppError::Platform(
            UNSUPPORTED_LOCAL_MUSIC_PLAYBACK.to_owned(),
        ));
    }
    let path = PathBuf::from(normalized_path);
    if !path.is_file() {
        return Err(AppError::Playback("本地音频文件不存在或不可读".to_owned()));
    }

    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .ok_or_else(|| AppError::Platform("无法确定本地音乐缓存目录".to_owned()))?;
    let cache = home.join(".sollin").join("local-music-playback-cache");
    fs::create_dir_all(&cache).map_err(|error| AppError::Platform(error.to_string()))?;
    let output = cache.join(format!(
        "{:x}.wav",
        Sha1::digest(normalized_path.as_bytes())
    ));
    if fs::metadata(&output)
        .ok()
        .is_some_and(|metadata| metadata.is_file() && metadata.len() > 0)
    {
        return Url::from_file_path(output)
            .map(|url| url.to_string())
            .map_err(|_| AppError::Platform("无法生成本地音频播放地址".to_owned()));
    }

    let status = Command::new("/usr/bin/afconvert")
        .args(["-f", "WAVE", "-d", "LEI16"])
        .arg(&path)
        .arg(&output)
        .status()
        .map_err(|error| AppError::Playback(error.to_string()))?;
    if !status.success() {
        let _ = fs::remove_file(&output);
        return Err(AppError::Playback(format!(
            "本地音频转码失败（afconvert 退出码 {:?}）",
            status.code()
        )));
    }
    let metadata = fs::metadata(&output).map_err(|error| AppError::Playback(error.to_string()))?;
    if metadata.len() == 0 {
        let _ = fs::remove_file(&output);
        return Err(AppError::Playback(
            "本地音频转码未生成可播放文件".to_owned(),
        ));
    }
    Url::from_file_path(output)
        .map(|url| url.to_string())
        .map_err(|_| AppError::Platform("无法生成本地音频播放地址".to_owned()))
}

#[cfg(target_arch = "wasm32")]
pub fn prepare_local_music_playback(_file_path: &str) -> AppResult<String> {
    Err(AppError::Platform(UNSUPPORTED_LOCAL_MUSIC_WEB.to_owned()))
}

#[cfg(target_arch = "wasm32")]
impl LocalMusicService {
    pub fn scan_roots(&mut self, roots: &[String]) -> AppResult<LocalMusicScanOutcome> {
        if roots.iter().all(|root| root.trim().is_empty()) {
            self.state.clear_folders();
            return Ok(LocalMusicScanOutcome::Cleared);
        }
        let error = AppError::Platform("当前环境不支持本地音乐扫描".to_owned());
        self.state.fail_scan(error.to_string());
        Err(error)
    }

    pub fn remove_folder(&mut self, folder: &str) -> AppResult<LocalMusicScanOutcome> {
        let next_roots = self
            .state
            .folders
            .iter()
            .filter(|current| current.as_str() != folder)
            .cloned()
            .collect::<Vec<_>>();
        self.scan_roots(&next_roots)
    }

    pub fn rescan(&mut self) -> AppResult<LocalMusicScanOutcome> {
        if self.state.folders.is_empty() {
            return Ok(LocalMusicScanOutcome::Noop);
        }
        let roots = self.state.folders.clone();
        self.scan_roots(&roots)
    }
}
