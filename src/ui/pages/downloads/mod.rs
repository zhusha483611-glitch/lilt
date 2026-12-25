//! Download queue and persisted task history.

use dioxus::prelude::*;

use crate::download::state::{DownloadTask, DownloadTaskPatch, DownloadTaskStatus};
use crate::model::song::Song;
use crate::ui::components::shared::{PageFrame, StateNotice};
use crate::ui::services::ui_services;
use crate::ui::state::{AppState, AppStateSignal, app_state};

#[cfg(not(target_arch = "wasm32"))]
fn reveal_download_in_file_manager(file_path: &str) -> Result<(), String> {
    use std::process::Command;

    let path = std::path::Path::new(file_path);
    #[cfg(target_os = "windows")]
    let status = Command::new("explorer.exe")
        .arg("/select,")
        .arg(path)
        .status();
    #[cfg(target_os = "macos")]
    let status = Command::new("open").arg("-R").arg(path).status();
    #[cfg(target_os = "linux")]
    let status = Command::new("xdg-open")
        .arg(
            path.parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or(std::path::Path::new(".")),
        )
        .status();
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    return Err("当前桌面平台不支持在文件夹中显示下载文件".to_owned());

    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    {
        let status = status.map_err(|error| format!("无法启动文件管理器：{error}"))?;
        if !status.success() {
            return Err(format!("文件管理器启动失败（退出码 {:?}）", status.code()));
        }
        Ok(())
    }
}

fn download_source(song: &Song) -> Option<(String, bool)> {
    if let Some(path) = song
        .local_path
        .as_deref()
        .filter(|path| !path.trim().is_empty())
    {
        return Some((path.to_owned(), true));
    }
    song.url
        .as_deref()
        .filter(|url| !url.trim().is_empty())
        .map(|url| (url.to_owned(), false))
}

pub(crate) fn can_download_song(song: &Song) -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = song;
        false
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        download_source(song).is_some()
    }
}

pub(crate) fn start_song_download(
    app_state: AppStateSignal,
    services: crate::ui::services::UiServicesSignal,
    song: Song,
) {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (services, song);
        let mut app_state = app_state;
        app_state
            .write()
            .set_error(crate::download::state::WEB_DOWNLOAD_UNSUPPORTED_MESSAGE);
    }
    #[cfg(not(target_arch = "wasm32"))]
    start_native_song_download(app_state, services, song, None);
}

#[cfg(not(target_arch = "wasm32"))]
fn start_native_song_download(
    mut app_state: AppStateSignal,
    services: crate::ui::services::UiServicesSignal,
    song: Song,
    retry_task: Option<DownloadTask>,
) {
    let Some((source, is_local)) = download_source(&song) else {
        app_state.write().set_error("这首歌曲没有可用的下载来源");
        return;
    };
    let Some(target_directory) = app_state
        .read()
        .download
        .resolve_target_directory()
        .map(std::path::PathBuf::from)
    else {
        app_state.write().set_error("请先设置下载目录");
        return;
    };
    let now = retry_task
        .as_ref()
        .map(|task| task.created_at.clone())
        .unwrap_or_else(|| chrono::Utc::now().to_rfc3339());
    let quality = song
        .quality
        .as_ref()
        .map(|quality| crate::playback::session::quality_to_label(quality).to_owned());
    let task = DownloadTask {
        id: retry_task
            .as_ref()
            .map(|task| task.id.clone())
            .unwrap_or_else(|| format!("download_{}", chrono::Utc::now().timestamp_micros())),
        song_id: song.id.clone(),
        song_name: song.name.clone(),
        artist: song.artist.clone(),
        album: song.album.clone(),
        quality: quality.clone(),
        status: DownloadTaskStatus::Pending,
        progress: 0.0,
        target_directory: target_directory.to_string_lossy().into_owned(),
        file_path: None,
        error: None,
        warning: None,
        created_at: now.clone(),
        updated_at: now.clone(),
    };
    let download_state = app_state.read().download.clone();
    let mut request = crate::download::service::DownloadSongRequest::new(
        task.id.clone(),
        song.id.clone(),
        crate::download::files::DownloadSong {
            title: song.name,
            artist: song.artist,
            album: song.album,
        },
        source,
        if is_local {
            crate::download::transport::DownloadSourceType::Local
        } else {
            crate::download::transport::DownloadSourceType::Remote
        },
        target_directory,
    );
    request.quality = quality;
    request.created_at = now;
    request.file_name_rule = Some(download_state.file_name_rule());
    request.save_external_metadata_files = download_state.save_external_metadata_files;

    let service = services.read().downloads.clone();
    service.borrow_mut().state_mut().upsert_task(task.clone());
    services
        .read()
        .download_state
        .borrow_mut()
        .upsert_task(task.clone());
    app_state.write().download.upsert_task(task.clone());
    let mut worker = service.borrow().clone();

    spawn(async move {
        let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
        let sink: crate::download::transport::TransportEventSink =
            std::sync::Arc::new(move |event| {
                let _ = sender.send(event);
            });
        let result = {
            let download = worker.run_download(request, Some(&sink));
            tokio::pin!(download);
            let mut receiving_events = true;
            loop {
                tokio::select! {
                    result = &mut download => break result,
                    event = receiver.recv(), if receiving_events => match event {
                    Some(event) => {
                        let patch = match event {
                            crate::download::transport::TransportEvent::Started { .. } => DownloadTaskPatch {
                                status: Some(DownloadTaskStatus::Downloading),
                                progress: Some(0.0),
                                ..Default::default()
                            },
                            crate::download::transport::TransportEvent::Progress { progress, .. } => DownloadTaskPatch {
                                status: Some(DownloadTaskStatus::Downloading),
                                progress: Some(progress),
                                ..Default::default()
                            },
                            crate::download::transport::TransportEvent::Completed { .. } => DownloadTaskPatch {
                                progress: Some(100.0),
                                ..Default::default()
                            },
                            crate::download::transport::TransportEvent::Failed { message, .. } => DownloadTaskPatch {
                                status: Some(DownloadTaskStatus::Failed),
                                progress: Some(0.0),
                                error: Some(Some(message)),
                                ..Default::default()
                            },
                            crate::download::transport::TransportEvent::Cancelled { .. } => DownloadTaskPatch {
                                status: Some(DownloadTaskStatus::Failed),
                                progress: Some(0.0),
                                error: Some(Some("下载已取消".to_owned())),
                                ..Default::default()
                            },
                        };
                        update_download_task(app_state, services, &task.id, patch);
                    }
                    None => receiving_events = false,
                    }
                }
            }
        };

        if app_state
            .read()
            .download
            .tasks
            .iter()
            .any(|item| item.id == task.id)
        {
            if let Some(final_task) = worker
                .state()
                .tasks
                .iter()
                .find(|item| item.id == task.id)
                .cloned()
            {
                upsert_download_task(app_state, services, final_task);
            }
            if let Err(error) = result {
                update_download_task(
                    app_state,
                    services,
                    &task.id,
                    DownloadTaskPatch {
                        status: Some(DownloadTaskStatus::Failed),
                        progress: Some(0.0),
                        error: Some(Some(error.to_string())),
                        ..Default::default()
                    },
                );
                app_state.write().set_error(error.to_string());
            }
        }
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn upsert_download_task(
    mut app_state: AppStateSignal,
    services: crate::ui::services::UiServicesSignal,
    task: DownloadTask,
) {
    services
        .read()
        .downloads
        .borrow_mut()
        .state_mut()
        .upsert_task(task.clone());
    services
        .read()
        .download_state
        .borrow_mut()
        .upsert_task(task.clone());
    app_state.write().download.upsert_task(task);
}

#[cfg(not(target_arch = "wasm32"))]
fn update_download_task(
    mut app_state: AppStateSignal,
    services: crate::ui::services::UiServicesSignal,
    task_id: &str,
    patch: DownloadTaskPatch,
) {
    let now = chrono::Utc::now().to_rfc3339();
    services
        .read()
        .downloads
        .borrow_mut()
        .state_mut()
        .update_task(task_id, patch.clone(), &now);
    services
        .read()
        .download_state
        .borrow_mut()
        .update_task(task_id, patch.clone(), &now);
    app_state.write().download.update_task(task_id, patch, &now);
}

fn retry_song(task: &DownloadTask, state: &AppState) -> Option<Song> {
    let mut candidates = state.local_music.songs.clone();
    candidates.extend(state.library.favorites.clone());
    candidates.extend(state.library.local_favorites.clone());
    candidates.extend(state.library.recently_played.clone());
    candidates.extend(state.library.play_history.clone());
    candidates.extend(
        state
            .library
            .playlists
            .iter()
            .chain(state.library.local_playlists.iter())
            .flat_map(|playlist| playlist.songs.clone()),
    );
    candidates.extend(
        state
            .library
            .online_playlists
            .iter()
            .flat_map(|playlist| playlist.songs.iter())
            .map(crate::ui::pages::library::online_song_to_song),
    );
    let mut match_song: Option<Song> = None;
    for song in candidates {
        if song.id != task.song_id
            || song.name != task.song_name
            || song.artist != task.artist
            || song.album != task.album
            || download_source(&song).is_none()
        {
            continue;
        }
        if let Some(existing) = &match_song {
            if existing.id != song.id
                || existing.platform != song.platform
                || existing.local_path != song.local_path
                || existing.url != song.url
            {
                return None;
            }
            continue;
        }
        match_song = Some(song);
    }
    match_song
}

fn status_label(status: DownloadTaskStatus) -> &'static str {
    match status {
        DownloadTaskStatus::Pending => "等待中",
        DownloadTaskStatus::Downloading => "下载中",
        DownloadTaskStatus::Completed => "已完成",
        DownloadTaskStatus::Failed => "失败",
    }
}

fn status_class(status: DownloadTaskStatus) -> &'static str {
    match status {
        DownloadTaskStatus::Pending => "state-loading",
        DownloadTaskStatus::Downloading => "state-loading",
        DownloadTaskStatus::Completed => "state-empty",
        DownloadTaskStatus::Failed => "state-error",
    }
}

fn task_actions(status: DownloadTaskStatus) -> (bool, bool) {
    let cancelable = matches!(
        status,
        DownloadTaskStatus::Pending | DownloadTaskStatus::Downloading
    );
    let removable = matches!(
        status,
        DownloadTaskStatus::Completed | DownloadTaskStatus::Failed
    );
    (cancelable, removable)
}

#[cfg(not(target_arch = "wasm32"))]
fn project_download_state(
    mut app_state: AppStateSignal,
    services: crate::ui::services::UiServicesSignal,
) {
    let service = services.read().downloads.clone();
    let download = service.borrow().state().clone();
    *services.read().download_state.borrow_mut() = download.clone();
    app_state.write().download = download;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_actions_match_download_lifecycle_states() {
        assert_eq!(task_actions(DownloadTaskStatus::Pending), (true, false));
        assert_eq!(task_actions(DownloadTaskStatus::Downloading), (true, false));
        assert_eq!(task_actions(DownloadTaskStatus::Completed), (false, true));
        assert_eq!(task_actions(DownloadTaskStatus::Failed), (false, true));
    }
}

#[component]
pub fn DownloadsPage() -> Element {
    let app_state = app_state();
    let services = ui_services();
    let download = app_state.read().download.clone();
    let tasks = download.tasks.clone();
    let active_count = tasks
        .iter()
        .filter(|task| {
            matches!(
                task.status,
                DownloadTaskStatus::Pending | DownloadTaskStatus::Downloading
            )
        })
        .count();
    let has_tasks = !tasks.is_empty();
    let snapshot = app_state.read().clone();
    let download_directory = if download.download_directory.is_empty() {
        "未设置"
    } else {
        download.download_directory.as_str()
    };

    let clear_completed = {
        move |_| {
            #[cfg(not(target_arch = "wasm32"))]
            {
                services.read().downloads.borrow_mut().clear_completed();
                project_download_state(app_state, services);
            }
        }
    };
    let clear_failed = {
        move |_| {
            #[cfg(not(target_arch = "wasm32"))]
            {
                services.read().downloads.borrow_mut().clear_failed();
                project_download_state(app_state, services);
            }
        }
    };
    let clear_active = {
        let mut app_state = app_state;
        move |_| {
            #[cfg(not(target_arch = "wasm32"))]
            {
                services.read().downloads.borrow_mut().clear_downloading();
                project_download_state(app_state, services);
                app_state.write().set_notice("已取消并清除进行中的下载任务");
            }
        }
    };
    let choose_directory = {
        let mut app_state = app_state;
        let mut services = services;
        move |_| {
            #[cfg(not(target_arch = "wasm32"))]
            {
                let current = app_state.read().download.download_directory.clone();
                let picker = services.read().directory_picker.clone();
                match picker.pick_directory((!current.is_empty()).then_some(current.as_str())) {
                    Ok(Some(directory)) => {
                        services
                            .write()
                            .downloads
                            .borrow_mut()
                            .state_mut()
                            .set_download_directory(directory.clone());
                        services
                            .write()
                            .download_state
                            .borrow_mut()
                            .set_download_directory(directory.clone());
                        let mut guard = app_state.write();
                        guard.download.set_download_directory(directory);
                        guard.set_notice("下载目录已更新");
                    }
                    Ok(None) => {}
                    Err(error) => app_state.write().set_error(error.to_string()),
                }
            }
        }
    };

    rsx! {
        PageFrame { title: "下载".to_owned(), subtitle: "查看下载任务和已保存文件。".to_owned(),
            if cfg!(target_arch = "wasm32") {
                StateNotice {
                    status: crate::ui::components::shared::PageStatus::Unavailable,
                    action_href: "/library".to_owned(),
                    action_label: "返回音乐库".to_owned(),
                }
                p { class: "page-subtitle", "Web 可以查看已保存的下载记录；开始、取消、重试和打开文件请在桌面端完成。" }
            }
            section { class: "download-directory",
                div { class: "download-directory-copy",
                    strong { "下载目录" }
                    p { "{download_directory}" }
                    if !download.default_download_directory.is_empty() && download.download_directory != download.default_download_directory {
                        span { "默认目录：{download.default_download_directory}" }
                    }
                }
                if !cfg!(target_arch = "wasm32") {
                    button { class: "button button-secondary", onclick: choose_directory, "选择目录" }
                }
            }
            div { class: "page-toolbar",
                span { class: "state-controls", "{active_count} 个进行中 · {tasks.len()} 条历史" }
                if !cfg!(target_arch = "wasm32") {
                    div { class: "state-actions",
                        button { class: "button button-quiet", disabled: active_count == 0, onclick: clear_active, "取消并清除进行中" }
                        button { class: "button button-quiet", disabled: !tasks.iter().any(|task| task.status == DownloadTaskStatus::Completed), onclick: clear_completed, "清除已完成" }
                        button { class: "button button-quiet", disabled: !tasks.iter().any(|task| task.status == DownloadTaskStatus::Failed), onclick: clear_failed, "清除失败" }
                    }
                }
            }
            if !has_tasks {
                StateNotice {
                    status: crate::ui::components::shared::PageStatus::Empty,
                    action_href: "/search".to_owned(),
                    action_label: "去搜索歌曲".to_owned(),
                }
            } else {
                section { class: "download-task-list", aria_label: "下载任务",
                    for task in tasks.iter() {
                        DownloadTaskRow {
                            task: task.clone(),
                            retry_song: retry_song(task, &snapshot),
                            app_state,
                            services,
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn DownloadTaskRow(
    task: DownloadTask,
    retry_song: Option<Song>,
    mut app_state: crate::ui::state::AppStateSignal,
    services: crate::ui::services::UiServicesSignal,
) -> Element {
    let task_id = task.id.clone();
    let (cancelable, removable) = task_actions(task.status);
    let task_for_action = task_id.clone();
    let can_retry = retry_song.is_some();
    let retry_value = retry_song.clone();
    let retry_task = task.clone();
    let file_path = task.file_path.clone();
    let quality = task
        .quality
        .as_deref()
        .map(|quality| format!(" · {quality}"))
        .unwrap_or_default();
    rsx! {
        article { class: "download-task {status_class(task.status)}",
            div { class: "download-task-main",
                strong { "{task.song_name}" }
                span { "{task.artist} · {task.album}" }
                span { class: "download-task-meta", "{status_label(task.status)} · {task.progress:.0}%{quality}" }
                progress { class: "download-task-progress", max: "100", value: "{task.progress}" }
                span { class: "download-task-meta", "{task.target_directory}" }
                if let Some(path) = task.file_path.as_deref() {
                    code { "{path}" }
                    if !cfg!(target_arch = "wasm32") {
                        if let Some(reveal_path) = file_path.clone() {
                            button {
                                class: "button button-secondary",
                                onclick: move |_| {
                                    #[cfg(not(target_arch = "wasm32"))]
                                    match reveal_download_in_file_manager(&reveal_path) {
                                        Ok(()) => app_state.write().set_notice("已在文件夹中显示下载文件"),
                                        Err(error) => app_state.write().set_error(error),
                                    }
                                },
                                "在文件夹中显示"
                            }
                        }
                    }
                }
                span { class: "download-task-meta", "创建于 {task.created_at}" }
                if let Some(error) = task.error.as_deref() {
                    p { class: "download-task-error", "{error}" }
                }
                if let Some(warning) = task.warning.as_deref() {
                    p { class: "download-task-warning", "{warning}" }
                }
            }
            div { class: "state-actions",
                if !cfg!(target_arch = "wasm32") {
                    if cancelable {
                        button {
                            class: "button button-secondary",
                            onclick: move |_| {
                                #[cfg(not(target_arch = "wasm32"))]
                                if services.read().downloads.borrow().cancel(&task_for_action) {
                                    app_state.write().set_notice("已请求取消下载");
                                } else {
                                    app_state.write().set_error("此任务当前没有可取消的下载操作");
                                }
                            },
                            "取消"
                        }
                    }
                    if removable {
                        button {
                            class: "button button-quiet",
                            onclick: move |_| {
                                #[cfg(not(target_arch = "wasm32"))]
                                {
                                    let removed = services.read().downloads.borrow_mut().remove_task(&task_id);
                                    if removed {
                                        project_download_state(app_state, services);
                                    }
                                }
                            },
                            "移除"
                        }
                    }
                    if task.status == DownloadTaskStatus::Failed && can_retry {
                        button {
                            class: "button button-secondary",
                            onclick: move |_| {
                                if let Some(song) = retry_value.clone() {
                                    #[cfg(not(target_arch = "wasm32"))]
                                    start_native_song_download(app_state, services, song, Some(retry_task.clone()));
                                }
                            },
                            "重试"
                        }
                    }
                    if task.status == DownloadTaskStatus::Failed && !can_retry {
                        small { class: "download-task-meta", "当前曲库里没有这首歌曲的可用下载来源。" }
                    }
                }
            }
        }
    }
}
