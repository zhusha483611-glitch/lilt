use lilt::local_music::scan_rules::{
    SCAN_CONCURRENCY, ScanEntryKind, ScanEntryResult, ScannableAudioFile, classify_entry,
    unique_audio_files,
};

#[test]
fn supported_audio_extensions_are_case_insensitive_and_exact() {
    for extension in ["mp3", "flac", "m4a", "aac", "wav", "ogg", "opus", "wma"] {
        let result = classify_entry(
            &format!("track.{extension}"),
            "/music/track.audio",
            "/music",
            ScanEntryKind::File,
        );
        assert!(
            matches!(result, ScanEntryResult::AudioFile(_)),
            "{extension}"
        );
    }

    assert!(matches!(
        classify_entry(
            "LIVE.FLAC",
            "/music/LIVE.FLAC",
            "/music",
            ScanEntryKind::File
        ),
        ScanEntryResult::AudioFile(_)
    ));
    assert_eq!(
        classify_entry(
            "track.mp4",
            "/music/track.mp4",
            "/music",
            ScanEntryKind::File
        ),
        ScanEntryResult::Ignore
    );
}

#[test]
fn hidden_entries_are_ignored_before_directory_or_file_handling() {
    assert_eq!(
        classify_entry(
            ".hidden",
            "/music/.hidden",
            "/music",
            ScanEntryKind::Directory
        ),
        ScanEntryResult::Ignore
    );
    assert_eq!(
        classify_entry(
            ".hidden.flac",
            "/music/.hidden.flac",
            "/music",
            ScanEntryKind::File
        ),
        ScanEntryResult::Ignore
    );
    assert_eq!(
        classify_entry(
            "subfolder",
            "/music/subfolder",
            "/music",
            ScanEntryKind::Directory
        ),
        ScanEntryResult::RecurseDirectory
    );
    assert_eq!(
        classify_entry("special", "/music/special", "/music", ScanEntryKind::Other),
        ScanEntryResult::Ignore
    );
}

#[test]
fn duplicate_paths_keep_the_first_root_folder_owner_and_input_order() {
    let candidates = vec![
        ScannableAudioFile {
            file_path: "/music/one.flac".to_owned(),
            root_folder: "/music".to_owned(),
        },
        ScannableAudioFile {
            file_path: "/other/one.flac".to_owned(),
            root_folder: "/other".to_owned(),
        },
        ScannableAudioFile {
            file_path: "/music/one.flac".to_owned(),
            root_folder: "/other".to_owned(),
        },
    ];

    assert_eq!(
        unique_audio_files(candidates),
        vec![
            ScannableAudioFile {
                file_path: "/music/one.flac".to_owned(),
                root_folder: "/music".to_owned(),
            },
            ScannableAudioFile {
                file_path: "/other/one.flac".to_owned(),
                root_folder: "/other".to_owned(),
            },
        ]
    );
}

#[test]
fn scan_concurrency_matches_the_existing_desktop_setting() {
    assert_eq!(SCAN_CONCURRENCY, 6);
}
