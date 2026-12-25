#[cfg(target_arch = "wasm32")]
use lilt::download::state::WEB_DOWNLOAD_UNSUPPORTED_MESSAGE;
use lilt::download::state::{
    DownloadFileNamePart, DownloadState, DownloadTask, DownloadTaskPatch, DownloadTaskStatus,
    download_supported, ensure_download_supported, normalize_download_file_name_parts,
    normalize_download_file_name_separator,
};
use serde_json::json;

fn task(id: &str, created_at: &str, status: DownloadTaskStatus) -> DownloadTask {
    DownloadTask {
        id: id.to_owned(),
        song_id: format!("song-{id}"),
        song_name: format!("song {id}"),
        artist: "artist".to_owned(),
        album: "album".to_owned(),
        quality: None,
        status,
        progress: 0.0,
        target_directory: "/downloads".to_owned(),
        file_path: None,
        error: None,
        warning: None,
        created_at: created_at.to_owned(),
        updated_at: created_at.to_owned(),
    }
}

#[test]
fn filename_parts_and_separator_keep_existing_defaults_and_normalization() {
    assert_eq!(
        normalize_download_file_name_parts(None),
        vec![DownloadFileNamePart::Artist, DownloadFileNamePart::Title]
    );
    assert_eq!(
        normalize_download_file_name_parts(Some(&json!(["album", "artist", "album", "other"]))),
        vec![DownloadFileNamePart::Album, DownloadFileNamePart::Artist]
    );
    assert_eq!(
        normalize_download_file_name_parts(Some(&json!(["unknown"]))),
        vec![DownloadFileNamePart::Artist, DownloadFileNamePart::Title]
    );
    assert_eq!(
        normalize_download_file_name_separator(Some(&json!(" /|<>*"))),
        " ｜"
    );
    assert_eq!(
        normalize_download_file_name_separator(Some(&json!("////"))),
        "-"
    );
    assert_eq!(normalize_download_file_name_separator(None), "-");
}

#[test]
fn directory_defaults_and_filename_rule_reset_keep_current_settings_semantics() {
    let mut state = DownloadState::default();
    state.set_default_download_directory("/music".to_owned());
    assert_eq!(state.default_download_directory, "/music");
    assert_eq!(state.download_directory, "/music");
    state.set_download_directory("/custom".to_owned());
    state.set_default_download_directory("/new-default".to_owned());
    assert_eq!(state.download_directory, "/custom");

    state.set_download_file_name_rule_enabled(true);
    state.set_download_file_name_parts(Some(&json!(["album"])));
    state.set_download_file_name_separator(Some(&json!("+")));
    state.set_save_external_metadata_files(true);
    state.reset_download_file_name_rule();
    assert!(state.download_file_name_rule_enabled);
    assert!(state.save_external_metadata_files);
    assert_eq!(
        state.download_file_name_parts,
        vec![DownloadFileNamePart::Artist, DownloadFileNamePart::Title]
    );
    assert_eq!(state.download_file_name_separator, "-");
}

#[test]
fn task_history_sorts_newest_first_and_caps_at_one_hundred() {
    let mut state = DownloadState::default();
    for index in 0..101 {
        let created_at = if index == 0 {
            "2025-01-01T00:00:00Z".to_owned()
        } else {
            format!("2026-01-{:02}T00:00:00Z", index % 31 + 1)
        };
        state.upsert_task(task(
            &index.to_string(),
            &created_at,
            DownloadTaskStatus::Pending,
        ));
    }

    assert_eq!(state.tasks.len(), 100);
    assert_eq!(state.tasks[0].created_at, "2026-01-31T00:00:00Z");
    assert!(!state.tasks.iter().any(|task| task.id == "0"));
}

#[test]
fn upsert_replaces_same_id_and_update_uses_now_when_timestamp_is_empty() {
    let mut state = DownloadState::default();
    state.upsert_task(task(
        "one",
        "2026-01-01T00:00:00Z",
        DownloadTaskStatus::Pending,
    ));
    state.upsert_task(task(
        "two",
        "2026-01-02T00:00:00Z",
        DownloadTaskStatus::Pending,
    ));
    let mut replacement = task("one", "2026-01-03T00:00:00Z", DownloadTaskStatus::Failed);
    replacement.error = Some("broken".to_owned());
    state.upsert_task(replacement);

    assert_eq!(state.tasks.len(), 2);
    assert_eq!(state.tasks[0].id, "one");
    assert_eq!(state.tasks[0].status, DownloadTaskStatus::Failed);

    state.update_task(
        "one",
        DownloadTaskPatch {
            status: Some(DownloadTaskStatus::Completed),
            updated_at: Some(String::new()),
            ..DownloadTaskPatch::default()
        },
        "2026-01-04T00:00:00Z",
    );
    assert_eq!(state.tasks[0].status, DownloadTaskStatus::Completed);
    assert_eq!(state.tasks[0].updated_at, "2026-01-04T00:00:00Z");
}

#[test]
fn clears_filter_by_status_without_changing_other_tasks() {
    let mut state = DownloadState::default();
    state.upsert_task(task(
        "pending",
        "2026-01-01T00:00:00Z",
        DownloadTaskStatus::Pending,
    ));
    state.upsert_task(task(
        "downloading",
        "2026-01-02T00:00:00Z",
        DownloadTaskStatus::Downloading,
    ));
    state.upsert_task(task(
        "completed",
        "2026-01-03T00:00:00Z",
        DownloadTaskStatus::Completed,
    ));
    state.upsert_task(task(
        "failed",
        "2026-01-04T00:00:00Z",
        DownloadTaskStatus::Failed,
    ));

    state.clear_completed();
    assert_eq!(state.tasks.len(), 3);
    state.clear_failed();
    assert_eq!(state.tasks.len(), 2);
    state.clear_downloading();
    assert!(state.tasks.is_empty());
    state.upsert_task(task(
        "completed-again",
        "2026-01-05T00:00:00Z",
        DownloadTaskStatus::Completed,
    ));
    assert_eq!(state.tasks.len(), 1);
    state.remove_task("completed-again");
    assert!(state.tasks.is_empty());
}

#[test]
fn invalid_date_ordering_is_stable_and_task_json_keeps_camel_case() {
    let mut state = DownloadState::default();
    state.upsert_task(task(
        "older",
        "2026-01-01T00:00:00Z",
        DownloadTaskStatus::Pending,
    ));
    state.upsert_task(task("invalid", "not-a-date", DownloadTaskStatus::Pending));
    state.upsert_task(task(
        "newer",
        "2026-01-03T00:00:00Z",
        DownloadTaskStatus::Pending,
    ));

    assert_eq!(
        state
            .tasks
            .iter()
            .map(|task| task.id.as_str())
            .collect::<Vec<_>>(),
        ["older", "invalid", "newer"]
    );
    let stored = serde_json::to_value(&state.tasks[0]).unwrap();
    assert_eq!(stored["songId"], "song-older");
    assert_eq!(stored["targetDirectory"], "/downloads");
    assert!(stored.get("filePath").is_none());
}

#[test]
fn invalid_dates_stably_partition_adjacent_valid_date_sorts() {
    let permutations = [
        (["older", "invalid", "newer"], ["older", "invalid", "newer"]),
        (["newer", "invalid", "older"], ["newer", "invalid", "older"]),
        (["invalid", "older", "newer"], ["invalid", "newer", "older"]),
        (["newer", "older", "invalid"], ["newer", "older", "invalid"]),
    ];
    let timestamps = [
        ("older", "2026-01-01T00:00:00Z"),
        ("invalid", "not-a-date"),
        ("newer", "2026-01-03T00:00:00Z"),
    ];

    for (input_order, expected_order) in permutations {
        let mut state = DownloadState::default();
        for id in input_order {
            let created_at = timestamps
                .iter()
                .find_map(|(task_id, timestamp)| (*task_id == id).then_some(*timestamp))
                .unwrap();
            state.upsert_task(task(id, created_at, DownloadTaskStatus::Pending));
        }
        assert_eq!(
            state
                .tasks
                .iter()
                .map(|task| task.id.as_str())
                .collect::<Vec<_>>(),
            expected_order
        );
    }
}

#[test]
fn persisted_tasks_can_omit_optional_fields() {
    let task: DownloadTask = serde_json::from_value(json!({
        "id": "minimal",
        "songId": "42",
        "songName": "song",
        "artist": "artist",
        "album": "album",
        "status": "pending",
        "progress": 0,
        "targetDirectory": "/downloads",
        "createdAt": "2026-01-01T00:00:00Z",
        "updatedAt": "2026-01-01T00:00:00Z"
    }))
    .unwrap();

    assert_eq!(task.quality, None);
    assert_eq!(task.file_path, None);
    assert_eq!(task.error, None);
    assert_eq!(task.warning, None);
}

#[test]
fn download_capability_matches_the_native_web_boundary() {
    #[cfg(not(target_arch = "wasm32"))]
    {
        assert!(download_supported());
        assert!(ensure_download_supported().is_ok());
    }

    #[cfg(target_arch = "wasm32")]
    {
        assert!(!download_supported());
        let error = ensure_download_supported().unwrap_err();
        assert_eq!(error.to_string(), WEB_DOWNLOAD_UNSUPPORTED_MESSAGE);
    }
}
