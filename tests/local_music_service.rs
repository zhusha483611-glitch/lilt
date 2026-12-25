use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use lilt::error::AppError;
use lilt::local_music::service::{
    DirectorySelectionResult, INVALID_ROOT_DETAIL, INVALID_ROOT_ERROR, LocalMusicScanOutcome,
    LocalMusicScanReport, LocalMusicService, UNSUPPORTED_LOCAL_MUSIC_PLAYBACK,
    prepare_local_music_playback,
};
use lilt::local_music::state::LocalMusicState;
use lilt::model::song::{Song, SongPlatform};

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
        let path = std::env::temp_dir().join(format!("sollin-local-service-{unique}"));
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

fn local_song(id: &str, path: &str, url: Option<&str>) -> Song {
    Song {
        id: id.to_owned(),
        name: id.to_owned(),
        artist: "artist".to_owned(),
        artists: None,
        album: String::new(),
        album_id: None,
        duration: 0.0,
        cover: None,
        url: url.map(str::to_owned),
        lrc: None,
        platform: SongPlatform::Local,
        quality: None,
        lx: None,
        local_path: Some(path.to_owned()),
        local_folder: None,
        local_file_size: None,
        local_modified_at: None,
        local_track_no: None,
        local_disc_no: None,
        replay_gain: None,
    }
}

#[test]
fn cancelled_picker_returns_typed_outcome_without_touching_state() {
    let state = LocalMusicState {
        folders: vec!["/already-saved".to_owned()],
        songs: vec![local_song("old", "/already-saved/old.mp3", None)],
        last_scanned_at: Some("before".to_owned()),
        ..LocalMusicState::default()
    };
    let before = state.clone();
    let mut service = LocalMusicService::new(state);

    let outcome = service
        .pick_and_scan(|| Ok(DirectorySelectionResult::Cancelled))
        .expect("cancel is not an error");

    assert_eq!(outcome, LocalMusicScanOutcome::Cancelled);
    assert_eq!(service.state(), &before);

    let outcome = service
        .pick_and_scan(|| Err(AppError::Cancelled))
        .expect("cancelled picker error is a no-op");
    assert_eq!(outcome, LocalMusicScanOutcome::Cancelled);
    assert_eq!(service.state(), &before);
}

#[test]
fn picker_selection_merges_with_saved_roots_and_updates_state_after_scan() {
    let temp = TestDirectory::new();
    let saved = temp.path().join("saved");
    let picked = temp.path().join("picked");
    fs::create_dir_all(&saved).expect("create saved root");
    fs::create_dir_all(&picked).expect("create picked root");
    fs::write(saved.join("saved.mp3"), b"not audio").expect("create saved candidate");
    fs::write(picked.join("picked.MP3"), b"not audio").expect("create picked candidate");

    let saved = saved.to_string_lossy().into_owned();
    let picked = picked.to_string_lossy().into_owned();
    let missing = temp.path().join("missing").to_string_lossy().into_owned();
    let mut service = LocalMusicService::new(LocalMusicState {
        folders: vec![saved.clone()],
        ..LocalMusicState::default()
    });

    let outcome = service
        .pick_and_scan(|| {
            Ok(DirectorySelectionResult::Selected(vec![
                format!(" {picked} "),
                picked.clone(),
                missing.clone(),
            ]))
        })
        .expect("scan succeeds");

    let LocalMusicScanOutcome::Scanned(LocalMusicScanReport {
        result,
        invalid_roots,
    }) = outcome
    else {
        panic!("expected scanned outcome");
    };
    assert_eq!(
        invalid_roots,
        vec![lilt::local_music::service::InvalidLocalMusicRoot {
            path: missing,
            message: INVALID_ROOT_DETAIL,
        }]
    );
    assert_eq!(result.folders, vec![picked.clone(), saved.clone()]);
    assert_eq!(service.state().folders, vec![picked, saved]);
    assert_eq!(service.state().songs.len(), 2);
    assert!(service.state().last_scanned_at.is_some());
    assert!(!service.state().is_scanning);
    assert_eq!(service.state().scan_error, None);
}

#[test]
fn invalid_roots_are_dropped_and_all_invalid_roots_clear_the_library() {
    let temp = TestDirectory::new();
    let missing = temp.path().join("missing").to_string_lossy().into_owned();
    let existing = local_song("old", "/music/old.mp3", Some("file:///old"));
    let mut service = LocalMusicService::new(LocalMusicState {
        folders: vec!["/music".to_owned()],
        songs: vec![existing],
        last_scanned_at: Some("before".to_owned()),
        ..LocalMusicState::default()
    });

    let outcome = service
        .scan_roots(&[format!(" {missing} ")])
        .expect("invalid roots are ignored by the scanner");

    let LocalMusicScanOutcome::Scanned(LocalMusicScanReport {
        result,
        invalid_roots,
    }) = outcome
    else {
        panic!("expected scan report");
    };
    assert!(result.folders.is_empty());
    assert!(result.songs.is_empty());
    assert_eq!(
        invalid_roots,
        vec![lilt::local_music::service::InvalidLocalMusicRoot {
            path: missing,
            message: INVALID_ROOT_DETAIL,
        }]
    );
    assert!(service.state().folders.is_empty());
    assert!(service.state().songs.is_empty());
    assert!(service.state().last_scanned_at.is_some());
    assert_eq!(service.state().scan_error, None);
}

#[test]
fn picker_invalid_root_sets_user_visible_error_and_preserves_previous_library() {
    let existing = local_song("old", "/music/old.mp3", None);
    let mut service = LocalMusicService::new(LocalMusicState {
        songs: vec![existing.clone()],
        ..LocalMusicState::default()
    });

    let error = service
        .pick_and_scan(|| Ok(DirectorySelectionResult::InvalidRoot(String::new())))
        .expect_err("invalid picker root is surfaced");

    assert_eq!(error, AppError::InvalidInput(INVALID_ROOT_ERROR.to_owned()));
    assert_eq!(service.state().songs, [existing]);
    assert_eq!(
        service.state().scan_error.as_deref(),
        Some(INVALID_ROOT_ERROR)
    );
}

#[test]
fn empty_scan_clears_state_without_leaving_a_scan_error() {
    let mut service = LocalMusicService::new(LocalMusicState {
        folders: vec!["/music".to_owned()],
        songs: vec![local_song("old", "/music/old.mp3", None)],
        last_scanned_at: Some("before".to_owned()),
        ..LocalMusicState::default()
    });

    let outcome = service
        .scan_roots(&[])
        .expect("empty roots clear the library");

    assert!(matches!(outcome, LocalMusicScanOutcome::Cleared));
    assert_eq!(service.state(), &LocalMusicState::default());
}

#[test]
fn removing_last_folder_clears_state_and_other_removals_rescan() {
    let temp = TestDirectory::new();
    let first = temp.path().join("first");
    let second = temp.path().join("second");
    fs::create_dir_all(&first).expect("create first root");
    fs::create_dir_all(&second).expect("create second root");
    fs::write(first.join("first.mp3"), b"not audio").expect("create first candidate");
    fs::write(second.join("second.mp3"), b"not audio").expect("create second candidate");
    let first = first.to_string_lossy().into_owned();
    let second = second.to_string_lossy().into_owned();
    let mut service = LocalMusicService::new(LocalMusicState {
        folders: vec![first.clone(), second.clone()],
        ..LocalMusicState::default()
    });

    let outcome = service
        .remove_folder(&first)
        .expect("remaining root rescans successfully");
    assert!(matches!(outcome, LocalMusicScanOutcome::Scanned(_)));
    assert_eq!(
        service.state().folders.as_slice(),
        std::slice::from_ref(&second)
    );
    assert_eq!(service.state().songs.len(), 1);

    let outcome = service
        .remove_folder(&second)
        .expect("removing the last root clears the library");
    assert_eq!(outcome, LocalMusicScanOutcome::Cleared);
    assert_eq!(service.state(), &LocalMusicState::default());
}

#[test]
fn replacing_song_delegates_to_state_and_keeps_existing_url() {
    let mut service = LocalMusicService::new(LocalMusicState {
        songs: vec![local_song("old", "/music/a.mp3", Some("file:///cached"))],
        ..LocalMusicState::default()
    });
    let updated = local_song("new", "/music/a.mp3", Some("file:///fresh"));

    assert!(service.replace_song(&updated));
    assert_eq!(service.state().songs[0].id, "new");
    assert_eq!(
        service.state().songs[0].url.as_deref(),
        Some("file:///cached")
    );
}

#[test]
fn picker_failure_sets_scan_error_and_keeps_existing_library() {
    let existing = local_song("old", "/music/old.mp3", None);
    let mut service = LocalMusicService::new(LocalMusicState {
        songs: vec![existing.clone()],
        ..LocalMusicState::default()
    });

    let error = service
        .pick_and_scan(|| Err(AppError::Platform("dialog unavailable".to_owned())))
        .expect_err("picker failure is surfaced");

    assert_eq!(error, AppError::Platform("dialog unavailable".to_owned()));
    assert_eq!(service.state().songs, [existing]);
    assert_eq!(
        service.state().scan_error.as_deref(),
        Some("dialog unavailable")
    );
}

#[cfg(not(target_os = "macos"))]
#[test]
fn local_playback_boundary_reports_non_macos_transcode_as_unsupported() {
    let temp = TestDirectory::new();
    let file = temp.path().join("track.wav");
    fs::write(&file, b"audio fixture").expect("write playback fixture");

    assert_eq!(
        prepare_local_music_playback(file.to_str().expect("fixture path")),
        Err(AppError::Platform(
            UNSUPPORTED_LOCAL_MUSIC_PLAYBACK.to_owned()
        ))
    );
}

#[test]
fn local_playback_boundary_rejects_blank_paths_before_platform_fallback() {
    assert_eq!(
        prepare_local_music_playback("  "),
        Err(AppError::InvalidInput("无效的本地文件路径".to_owned()))
    );
}
