//! Library-facing routes.
//!
//! Views render [`AppState`] projections and route persisted library changes
//! through the application service; local music services own scanning rules.

use dioxus::prelude::*;

use crate::model::song::{Song, SongPlatform};
use crate::ui::components::shared::{PageFrame, StateNotice};
use crate::ui::services::{UiLibraryApplication, UiServicesSignal, ui_services};
use crate::ui::state::app_state;

fn apply_local_music_outcome(
    mut state: crate::ui::state::AppStateSignal,
    outcome: &crate::local_music::service::LocalMusicScanOutcome,
    success_message: &str,
) {
    match outcome {
        crate::local_music::service::LocalMusicScanOutcome::Cancelled
        | crate::local_music::service::LocalMusicScanOutcome::Noop => {}
        crate::local_music::service::LocalMusicScanOutcome::Cleared => {
            state.write().set_notice("本地音乐目录已清空");
        }
        crate::local_music::service::LocalMusicScanOutcome::Scanned(report) => {
            if report.invalid_roots.is_empty() {
                state.write().set_notice(success_message);
                return;
            }
            let paths = report
                .invalid_roots
                .iter()
                .map(|root| root.path.as_str())
                .collect::<Vec<_>>()
                .join("、");
            state
                .write()
                .set_error(format!("这些目录无法读取，已从曲库中排除：{paths}"));
        }
    }
}

pub(crate) fn mutate_user_library<R>(
    mut state: crate::ui::state::AppStateSignal,
    services: UiServicesSignal,
    mutate: impl FnOnce(
        &mut UiLibraryApplication,
    ) -> Result<R, crate::services::library_application::LibraryApplicationError>,
) -> Option<R> {
    let Some(application) = services.read().library_application.clone() else {
        state.write().set_error("曲库服务不可用");
        return None;
    };
    let result = {
        let mut application = application.borrow_mut();
        mutate(&mut application)
    };
    match result {
        Ok(value) => {
            state.write().library = application.borrow().library().clone();
            Some(value)
        }
        Err(error) => {
            state.write().set_error(error.to_string());
            None
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct TagEditor {
    request: crate::model::local_metadata::LocalSongMetadataRequest,
    tags: crate::model::local_metadata::LocalSongEmbeddedTags,
    year: String,
    track_no: String,
    track_total: String,
    disc_no: String,
    disc_total: String,
    error: Option<String>,
}

fn matches_song(song: &Song, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty()
        || song.name.to_lowercase().contains(&query)
        || song.artist.to_lowercase().contains(&query)
        || song.album.to_lowercase().contains(&query)
}

fn split_tag_values(value: &str) -> Vec<String> {
    let mut values = Vec::new();
    for value in value.split([',', '，', ';', '；', '\n']) {
        let value = value.trim();
        if !value.is_empty() && !values.iter().any(|existing| existing == value) {
            values.push(value.to_owned());
        }
    }
    values
}

fn parse_optional_tag_number(value: &str) -> Result<Option<u32>, String> {
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }
    value
        .parse::<u32>()
        .ok()
        .filter(|number| *number > 0)
        .map(Some)
        .ok_or_else(|| "数字字段只能填写正整数".to_owned())
}

fn tags_from_editor(
    editor: &TagEditor,
) -> Result<crate::model::local_metadata::LocalSongEmbeddedTags, String> {
    let mut tags = editor.tags.clone();
    tags.year = parse_optional_tag_number(&editor.year)?;
    tags.track_no = parse_optional_tag_number(&editor.track_no)?;
    tags.track_total = parse_optional_tag_number(&editor.track_total)?;
    tags.disc_no = parse_optional_tag_number(&editor.disc_no)?;
    tags.disc_total = parse_optional_tag_number(&editor.disc_total)?;
    Ok(tags)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(name: &str, artist: &str, album: &str) -> Song {
        Song {
            id: name.to_owned(),
            name: name.to_owned(),
            artist: artist.to_owned(),
            artists: None,
            album: album.to_owned(),
            album_id: None,
            duration: 0.0,
            cover: None,
            url: None,
            lrc: None,
            platform: SongPlatform::Local,
            quality: None,
            lx: None,
            local_path: None,
            local_folder: None,
            local_file_size: None,
            local_modified_at: None,
            local_track_no: None,
            local_disc_no: None,
            replay_gain: None,
        }
    }

    #[test]
    fn song_filter_matches_title_artist_album_and_blank_query() {
        let song = song("晚风", "陈粒", "如也");
        assert!(matches_song(&song, ""));
        assert!(matches_song(&song, "晚风"));
        assert!(matches_song(&song, "陈粒"));
        assert!(matches_song(&song, "如也"));
        assert!(!matches_song(&song, "不存在"));
        assert_eq!(split_tag_values("A，B; A\nC"), vec!["A", "B", "C"]);
        assert_eq!(parse_optional_tag_number("").unwrap(), None);
        assert_eq!(parse_optional_tag_number("2025").unwrap(), Some(2025));
        assert!(parse_optional_tag_number("0.5").is_err());
        assert!(parse_optional_tag_number("0").is_err());
    }
}

/// Render one of the persisted song collections.
#[component]
pub(crate) fn LibrarySongs(
    heading: String,
    songs: Vec<Song>,
    playlist_id: String,
    playlist_name: String,
    #[props(default)] removable: bool,
    #[props(default)] remove_from_playlist: bool,
    #[props(default)] local_playlist: bool,
    #[props(default)] editable_tags: bool,
) -> Element {
    let mut state = app_state();
    let services = ui_services();
    let mut search_query = use_signal(String::new);
    let mut tag_editor = use_signal(|| None::<TagEditor>);
    let filtered_songs = songs
        .iter()
        .filter(|song| matches_song(song, &search_query()))
        .cloned()
        .collect::<Vec<_>>();
    let search_value = search_query.read().clone();
    let empty = filtered_songs.is_empty();
    let queue_songs = filtered_songs.clone();
    let queue_id = playlist_id.clone();
    let queue_name = playlist_name.clone();
    rsx! {
        section { class: "song-list library-song-list",
            div { class: "page-toolbar",
                h2 { "{heading}" }
                div { class: "state-actions",
                    if !songs.is_empty() {
                        input {
                            class: "library-song-search",
                            value: "{search_value}",
                            placeholder: "搜索歌曲、歌手或专辑",
                            aria_label: "搜索歌曲、歌手或专辑",
                            oninput: move |event| search_query.set(event.value()),
                        }
                    }
                    if !empty {
                        button {
                            class: "button button-primary",
                            onclick: move |_| {
                                let mut guard = state.write();
                                guard.player.set_queue(
                                    queue_songs.clone(),
                                    queue_songs.first().cloned(),
                                    Some(queue_id.clone()),
                                    Some(queue_name.clone()),
                                );
                                guard.player.status = crate::playback::session::SessionStatus::Loading;
                                guard.sync_player_snapshot();
                            },
                            "播放列表"
                        }
                    }
                }
            }
            if empty {
                StateNotice {
                    status: crate::ui::components::shared::PageStatus::Empty,
                    action_href: "/search".to_owned(),
                    action_label: "去搜索歌曲".to_owned(),
                }
            } else {
                ol { class: "song-list-items",
                    for (index, song) in filtered_songs.iter().enumerate() {
                        {
                            let song_id = song.id.clone();
                            let platform = song.platform.clone();
                            let song_name = song.name.clone();
                            let artist = song.artist.clone();
                            let album = song.album.clone();
                            let song_local_path = song.local_path.clone();
                            let song_local_folder = song.local_folder.clone();
                            let download_song = song.clone();
                            let mut row_state = state;
                            let row_services = services;
                            let play_song_id = song_id.clone();
                            let play_platform = platform.clone();
                            let play_songs = filtered_songs.clone();
                            let play_playlist_id = playlist_id.clone();
                            let play_playlist_name = playlist_name.clone();
                            let favorite_song_id = song_id.clone();
                            let favorite_platform = platform.clone();
                            let favorite_songs = songs.clone();
                            let remove_playlist_id = song_id.clone();
                            let remove_playlist_platform = platform.clone();
                            let remove_playlist_target = playlist_id.clone();
                            let favorite_label = if state.read().library.is_favorite(&song_id, &platform) {
                                "取消收藏"
                            } else {
                                "收藏"
                            };
                            rsx! {
                                li { class: "song-row", key: "{song_id}-{index}",
                                    button {
                                        class: "song-play-button",
                                        aria_label: "播放 {song_name}",
                                        onclick: move |_| {
                                            let mut guard = row_state.write();
                                            guard.player.set_queue(
                                                play_songs.clone(),
                                                play_songs.iter().find(|item| item.id == play_song_id && item.platform == play_platform).cloned(),
                                                Some(play_playlist_id.clone()),
                                                Some(play_playlist_name.clone()),
                                            );
                                            guard.player.status = crate::playback::session::SessionStatus::Loading;
                                            guard.sync_player_snapshot();
                                        },
                                        "播放"
                                    }
                                    span { class: "song-index", "{index + 1}" }
                                    div { class: "song-main",
                                        strong { "{song_name}" }
                                        span { "{artist} · {album}" }
                                    }
                                    if crate::ui::pages::downloads::can_download_song(song) {
                                        button {
                                            class: "button button-quiet",
                                            aria_label: "下载 {song_name}",
                                            onclick: move |_| crate::ui::pages::downloads::start_song_download(
                                                row_state,
                                                row_services,
                                                download_song.clone(),
                                            ),
                                            "下载"
                                        }
                                    }
                                    button {
                                        class: "button button-quiet",
                                        onclick: move |_| {
                                            if removable || row_state.read().library.is_favorite(&favorite_song_id, &favorite_platform) {
                                                mutate_user_library(row_state, row_services, |application| {
                                                    application.remove_from_favorites(&favorite_song_id, &favorite_platform)
                                                });
                                                return;
                                            }
                                            if let Some(song) = favorite_songs.iter().find(|item| item.id == favorite_song_id && item.platform == favorite_platform) {
                                                mutate_user_library(row_state, row_services, |application| {
                                                    application.add_to_favorites(song.clone())
                                                });
                                            }
                                        },
                                        "{favorite_label}"
                                    }
                                    if remove_from_playlist {
                                        button {
                                            class: "button button-quiet",
                                            onclick: move |_| {
                                                let now = chrono::Utc::now().to_rfc3339();
                                                mutate_user_library(row_state, row_services, |application| {
                                                    match local_playlist {
                                                        true => application.remove_from_local_playlist(&remove_playlist_target, &remove_playlist_id, &remove_playlist_platform, &now),
                                                        false => application.remove_from_playlist(&remove_playlist_target, &remove_playlist_id, &remove_playlist_platform, &now),
                                                    }
                                                });
                                            },
                                            "移出歌单"
                                        }
                                    }
                                    if editable_tags && !cfg!(target_arch = "wasm32") && song.platform == SongPlatform::Local {
                                        if let Some(file_path) = song_local_path.clone() {
                                            button {
                                                class: "button button-quiet",
                                                onclick: move |_| {
                                                    let request = crate::model::local_metadata::LocalSongMetadataRequest {
                                                        file_path: file_path.clone(),
                                                        root_folder_path: song_local_folder.clone(),
                                                        skip_external_fallback: None,
                                                    };
                                                    let local_service = row_services.read().local_music.clone();
                                let detail = local_service.borrow().get_song_metadata(&request);
                                match detail {
                                                    Ok(detail) => tag_editor.set(Some(TagEditor {
                                                        request,
                                                        year: detail.tags.year.map(|value| value.to_string()).unwrap_or_default(),
                                                        track_no: detail.tags.track_no.map(|value| value.to_string()).unwrap_or_default(),
                                                        track_total: detail.tags.track_total.map(|value| value.to_string()).unwrap_or_default(),
                                                        disc_no: detail.tags.disc_no.map(|value| value.to_string()).unwrap_or_default(),
                                                        disc_total: detail.tags.disc_total.map(|value| value.to_string()).unwrap_or_default(),
                                                        tags: detail.tags,
                                                        error: None,
                                                    })),
                                                        Err(error) => row_state.write().set_error(error.to_string()),
                                                    }
                                                },
                                                "编辑标签"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(editor) = tag_editor() {
                section { class: "detail-context tag-editor",
                    strong { "编辑歌曲标签" }
                    label { "标题"
                        input {
                            value: "{editor.tags.title.clone().unwrap_or_default()}",
                            oninput: move |event| {
                                if let Some(current) = tag_editor.write().as_mut() { current.tags.title = Some(event.value()); }
                            },
                        }
                    }
                    label { "歌手"
                        input {
                            value: "{editor.tags.artist.clone().unwrap_or_default()}",
                            oninput: move |event| {
                                if let Some(current) = tag_editor.write().as_mut() { current.tags.artist = Some(event.value()); }
                            },
                        }
                    }
                    label { "专辑"
                        input {
                            value: "{editor.tags.album.clone().unwrap_or_default()}",
                            oninput: move |event| {
                                if let Some(current) = tag_editor.write().as_mut() { current.tags.album = Some(event.value()); }
                            },
                        }
                    }
                    label { "专辑艺术家"
                        input {
                            value: "{editor.tags.album_artist.clone().unwrap_or_default()}",
                            oninput: move |event| {
                                if let Some(current) = tag_editor.write().as_mut() { current.tags.album_artist = Some(event.value()); }
                            },
                        }
                    }
                    label { "作曲者"
                        input {
                            value: editor.tags.composers.clone().unwrap_or_default().join(", "),
                            oninput: move |event| {
                                if let Some(current) = tag_editor.write().as_mut() { current.tags.composers = Some(split_tag_values(&event.value())); }
                            },
                        }
                    }
                    label { "流派"
                        input {
                            value: editor.tags.genres.clone().unwrap_or_default().join(", "),
                            oninput: move |event| {
                                if let Some(current) = tag_editor.write().as_mut() { current.tags.genres = Some(split_tag_values(&event.value())); }
                            },
                        }
                    }
                    label { "年份"
                        input {
                            value: "{editor.year}",
                            oninput: move |event| {
                                if let Some(current) = tag_editor.write().as_mut() {
                                    current.year = event.value();
                                    current.error = None;
                                }
                            },
                        }
                    }
                    label { "曲目号"
                        input {
                            value: "{editor.track_no}",
                            oninput: move |event| {
                                if let Some(current) = tag_editor.write().as_mut() {
                                    current.track_no = event.value();
                                    current.error = None;
                                }
                            },
                        }
                    }
                    label { "曲目总数"
                        input {
                            value: "{editor.track_total}",
                            oninput: move |event| {
                                if let Some(current) = tag_editor.write().as_mut() {
                                    current.track_total = event.value();
                                    current.error = None;
                                }
                            },
                        }
                    }
                    label { "碟号"
                        input {
                            value: "{editor.disc_no}",
                            oninput: move |event| {
                                if let Some(current) = tag_editor.write().as_mut() {
                                    current.disc_no = event.value();
                                    current.error = None;
                                }
                            },
                        }
                    }
                    label { "碟片总数"
                        input {
                            value: "{editor.disc_total}",
                            oninput: move |event| {
                                if let Some(current) = tag_editor.write().as_mut() {
                                    current.disc_total = event.value();
                                    current.error = None;
                                }
                            },
                        }
                    }
                    label { "备注"
                        textarea {
                            value: "{editor.tags.comment.clone().unwrap_or_default()}",
                            oninput: move |event| {
                                if let Some(current) = tag_editor.write().as_mut() { current.tags.comment = Some(event.value()); }
                            },
                        }
                    }
                    label { "内嵌歌词"
                        textarea {
                            value: "{editor.tags.lyrics.clone().unwrap_or_default()}",
                            oninput: move |event| {
                                if let Some(current) = tag_editor.write().as_mut() { current.tags.lyrics = Some(event.value()); }
                            },
                        }
                    }
                    if let Some(error) = editor.error.as_deref() {
                        p { class: "state-error", role: "alert", "{error}" }
                    }
                    div { class: "state-actions",
                        button {
                            class: "button button-primary",
                            onclick: move |_| {
                                let Some(current) = tag_editor() else { return; };
                                let tags = match tags_from_editor(&current) {
                                    Ok(tags) => tags,
                                    Err(message) => {
                                        if let Some(editor) = tag_editor.write().as_mut() {
                                            editor.error = Some(message);
                                        }
                                        return;
                                    }
                                };
                                let local_service = services.read().local_music.clone();
                                let payload = crate::model::local_metadata::LocalSongMetadataUpdatePayload {
                                    request: current.request.clone(),
                                    tags,
                                };
                                let result = local_service.borrow().update_song_metadata(&payload);
                                match result {
                                    Ok(detail) => {
                                        {
                                            let mut guard = state.write();
                                            let mut local_music = local_service.borrow_mut();
                                            local_music.replace_song(&detail.song);
                                            guard.local_music = local_music.state().clone();
                                            if let Some(current_song) = &mut guard.player.current_song
                                                && current_song.local_path == detail.song.local_path
                                            {
                                                let old_url = current_song.url.clone();
                                                *current_song = detail.song.clone();
                                                if current_song.url.is_none() {
                                                    current_song.url = old_url;
                                                }
                                            }
                                            for song in &mut guard.player.playlist {
                                                if song.local_path == detail.song.local_path {
                                                    let old_url = song.url.clone();
                                                    *song = detail.song.clone();
                                                    if song.url.is_none() {
                                                        song.url = old_url;
                                                    }
                                                }
                                            }
                                            guard.sync_player_snapshot();
                                        }
                                        if mutate_user_library(state, services, |application| {
                                            application.replace_song(&detail.song)
                                        }).is_some() {
                                            state.write().set_notice("歌曲标签已保存");
                                        }
                                        tag_editor.set(None);
                                    }
                                    Err(error) => state.write().set_error(error.to_string()),
                                }
                            },
                            "保存标签"
                        }
                        button {
                            class: "button button-secondary",
                            onclick: move |_| tag_editor.set(None),
                            "取消"
                        }
                    }
                }
            }
        }
    }
}

/// Local folder/song view.  Folder state remains visible on Web, where the
/// native picker and filesystem scanner are intentionally unavailable.
#[component]
pub fn LocalMusicPage() -> Element {
    let mut state = app_state();
    let services = ui_services();
    let local = state.read().local_music.clone();
    let status = if local.is_scanning {
        "正在扫描目录"
    } else if let Some(error) = local.scan_error.as_deref() {
        error
    } else if local.folders.is_empty() {
        "尚未添加本地音乐目录"
    } else {
        "目录状态已保存"
    };
    rsx! {
        PageFrame { title: "本地音乐".to_owned(), subtitle: "浏览扫描后的本地曲目与目录。".to_owned(),
            div { class: "page-toolbar",
                span { class: "state-controls", "{status} · {local.songs.len()} 首歌曲" }
                if !cfg!(target_arch = "wasm32") {
                    button {
                        class: "button button-primary",
                        onclick: move |_| {
                            #[cfg(not(target_arch = "wasm32"))]
                            {
                                let initial = state.read().local_music.folders.first().cloned();
                                let picker = services.read().directory_picker.clone();
                                let selection = match picker.pick_directories(initial.as_deref()) {
                                    Ok(Some(folders)) => crate::local_music::service::DirectorySelectionResult::Selected(folders),
                                    Ok(None) => crate::local_music::service::DirectorySelectionResult::Cancelled,
                                    Err(error) => {
                                        state.write().set_error(error.to_string());
                                        return;
                                    }
                                };
                                let local_service = services.read().local_music.clone();
                                let result = local_service.borrow_mut().pick_and_scan(|| Ok(selection));
                                match result {
                                    Ok(outcome) => {
                                        state.write().local_music = local_service.borrow().state().clone();
                                        apply_local_music_outcome(state, &outcome, "本地音乐目录已更新");
                                    }
                                    Err(error) => {
                                        state.write().local_music = local_service.borrow().state().clone();
                                        state.write().set_error(error.to_string());
                                    }
                                }
                            }
                        },
                        "添加目录"
                    }
                    button {
                        class: "button button-secondary",
                        disabled: local.folders.is_empty(),
                        onclick: move |_| {
                            #[cfg(not(target_arch = "wasm32"))]
                            {
                                let local_service = services.read().local_music.clone();
                                let result = local_service.borrow_mut().rescan();
                                match result {
                                    Ok(outcome) => {
                                        state.write().local_music = local_service.borrow().state().clone();
                                        apply_local_music_outcome(state, &outcome, "本地音乐已重新扫描");
                                    }
                                    Err(error) => {
                                        state.write().local_music = local_service.borrow().state().clone();
                                        state.write().set_error(error.to_string());
                                    }
                                }
                            }
                        },
                        "重新扫描"
                    }
                }
            }
            if cfg!(target_arch = "wasm32") {
                StateNotice {
                    status: crate::ui::components::shared::PageStatus::Unavailable,
                    action_href: "/library".to_owned(),
                    action_label: "查看已保存音乐".to_owned(),
                }
                p { class: "page-subtitle", "Web 可以查看已保存曲目；添加目录、扫描和编辑标签请在桌面端完成。" }
            }
            section { class: "detail-context",
                strong { "已保存目录" }
                if local.folders.is_empty() {
                    p { "没有目录记录。请在桌面端选择音乐目录后重新扫描。" }
                } else {
                    ul {
                        for folder in local.folders.iter() {
                            li {
                                span { "{folder}" }
                                if !cfg!(target_arch = "wasm32") {
                                    {
                                        let mut state = state;
                                        let folder = folder.clone();
                                        rsx! {
                                            button {
                                                class: "button button-quiet",
                                                onclick: move |_| {
                                                    #[cfg(not(target_arch = "wasm32"))]
                                                    {
                                                        let local_service = services.read().local_music.clone();
                                                        let result = local_service.borrow_mut().remove_folder(&folder);
                                                        match result {
                                                            Ok(outcome) => {
                                                                state.write().local_music = local_service.borrow().state().clone();
                                                                apply_local_music_outcome(state, &outcome, "本地音乐目录已移除");
                                                            }
                                                            Err(error) => {
                                                                state.write().local_music = local_service.borrow().state().clone();
                                                                state.write().set_error(error.to_string());
                                                            }
                                                        }
                                                    }
                                                },
                                                "移除"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if let Some(scanned_at) = local.last_scanned_at.as_deref() {
                    p { "最近扫描：{scanned_at}" }
                }
            }
            LibrarySongs {
                heading: "本地曲目".to_owned(),
                songs: local.songs,
                playlist_id: "local-library".to_owned(),
                playlist_name: "本地音乐".to_owned(),
                editable_tags: true,
            }
        }
    }
}

/// Unified local library view.  It is backed by the same local-music snapshot
/// as [`LocalMusicPage`], so a restart cannot show divergent song counts.
#[component]
pub fn LibraryPage() -> Element {
    let state = app_state();
    let services = ui_services();
    let local = state.read().local_music.clone();
    let library = state.read().library.clone();
    let mut new_playlist_name = use_signal(String::new);
    let mut playlist_kind = use_signal(|| "custom".to_owned());
    let mut create_state = state;
    let new_playlist_value = new_playlist_name.read().clone();
    let playlist_kind_value = playlist_kind.read().clone();
    rsx! {
        PageFrame { title: "音乐库".to_owned(), subtitle: "浏览本地音乐并开始播放。".to_owned(),
            div { class: "page-toolbar",
                span { class: "state-controls", "{local.folders.len()} 个目录 · {local.songs.len()} 首歌曲" }
                a { class: "button button-secondary", href: "/local", "管理本地目录" }
            }
            LibrarySongs {
                heading: "全部本地歌曲".to_owned(),
                songs: local.songs,
                playlist_id: "local-library".to_owned(),
                playlist_name: "本地音乐".to_owned(),
                editable_tags: true,
            }
            section { class: "playlist-collection",
                div { class: "page-toolbar",
                    h2 { "我的歌单" }
                    div { class: "state-actions",
                        input {
                            class: "playlist-name-input",
                            value: "{new_playlist_value}",
                            placeholder: "新歌单名称",
                            aria_label: "新歌单名称",
                            oninput: move |event| new_playlist_name.set(event.value()),
                        }
                        select {
                            aria_label: "歌单类型",
                            value: "{playlist_kind_value}",
                            onchange: move |event| playlist_kind.set(event.value()),
                            option { value: "custom", "自建歌单" }
                            option { value: "local", "本地歌单" }
                        }
                        button {
                            class: "button button-primary",
                            disabled: new_playlist_name().trim().is_empty(),
                            onclick: move |_| {
                                let name = new_playlist_name().trim().to_owned();
                                if name.is_empty() { return; }
                                let now = chrono::Utc::now().to_rfc3339();
                                let id_prefix = if playlist_kind() == "local" { "local_playlist" } else { "playlist" };
                                let id = format!("{id_prefix}_{}", chrono::Utc::now().timestamp_millis());
                                let created = mutate_user_library(create_state, services, |application| {
                                    match playlist_kind().as_str() {
                                        "local" => application.create_local_playlist(id, name, None, now),
                                        _ => application.create_playlist(id, name, None, now),
                                    }
                                });
                                if created.is_some() {
                                    create_state.write().set_notice("歌单已创建");
                                    new_playlist_name.set(String::new());
                                }
                            },
                            "创建歌单"
                        }
                    }
                }
                if library.playlists.is_empty() && library.local_playlists.is_empty() && library.online_playlists.is_empty() {
                    p { class: "state-controls", "创建歌单后会显示在这里。" }
                }
                if !library.playlists.is_empty() {
                    section { class: "detail-context",
                        strong { "自建歌单" }
                        ul {
                            for playlist in library.playlists.iter() {
                                li { key: "custom-{playlist.id}",
                                    a { href: "/playlist/{playlist.id}", "{playlist.name}" }
                                    span { " · {playlist.songs.len()} 首" }
                                }
                            }
                        }
                    }
                }
                if !library.local_playlists.is_empty() {
                    section { class: "detail-context",
                        strong { "本地歌单" }
                        ul {
                            for playlist in library.local_playlists.iter() {
                                li { key: "local-{playlist.id}",
                                    a { href: "/playlist/{playlist.id}", "{playlist.name}" }
                                    span { " · {playlist.songs.len()} 首" }
                                }
                            }
                        }
                    }
                }
                if !library.online_playlists.is_empty() {
                    section { class: "detail-context",
                        strong { "导入的在线歌单" }
                        ul {
                            for playlist in library.online_playlists.iter() {
                                li { key: "online-{playlist.id}",
                                    a { href: "/my-online-playlist/{playlist.id}", "{playlist.name}" }
                                    span { " · {playlist.song_count} 首" }
                                }
                            }
                        }
                    }
                }
                section { class: "online-playlist-import",
                    h3 { "导入在线歌单" }
                    StateNotice {
                        status: crate::ui::components::shared::PageStatus::Unavailable,
                        action_href: "/playlist-explore".to_owned(),
                        action_label: "发现在线歌单".to_owned(),
                    }
                }
            }
        }
    }
}

#[component]
pub fn FavoritesPage() -> Element {
    let state = app_state();
    let songs = state.read().library.favorites.clone();
    rsx! {
        PageFrame { title: "收藏".to_owned(), subtitle: "你标记喜欢的在线歌曲。".to_owned(),
            LibrarySongs {
                heading: "在线收藏".to_owned(),
                songs,
                playlist_id: "favorites".to_owned(),
                playlist_name: "在线收藏".to_owned(),
                removable: true,
            }
        }
    }
}

#[component]
pub fn LocalFavoritesPage() -> Element {
    let state = app_state();
    let songs = state.read().library.local_favorites.clone();
    rsx! {
        PageFrame { title: "本地收藏".to_owned(), subtitle: "单独管理本地文件的收藏。".to_owned(),
            LibrarySongs {
                heading: "本地收藏".to_owned(),
                songs,
                playlist_id: "local-favorites".to_owned(),
                playlist_name: "本地收藏".to_owned(),
                removable: true,
            }
        }
    }
}

/// Keep the platform conversion in the page boundary where online playlist
/// DTOs become the common [`Song`] rows used by the shared player queue.
pub(crate) fn online_song_to_song(song: &crate::model::catalog::OnlinePlaylistSong) -> Song {
    Song {
        id: song.id.clone(),
        name: song.name.clone(),
        artist: song.artist.clone(),
        artists: None,
        album: song.album.clone(),
        album_id: None,
        duration: song.duration,
        cover: song.cover.clone(),
        url: song.url.clone(),
        lrc: None,
        platform: match &song.platform {
            crate::model::song::Platform::Netease => SongPlatform::Netease,
            crate::model::song::Platform::Kuwo => SongPlatform::Kuwo,
            crate::model::song::Platform::Qq => SongPlatform::Qq,
            crate::model::song::Platform::Kugou => SongPlatform::Kugou,
            crate::model::song::Platform::Migu => SongPlatform::Migu,
        },
        quality: None,
        lx: None,
        local_path: None,
        local_folder: None,
        local_file_size: None,
        local_modified_at: None,
        local_track_no: None,
        local_disc_no: None,
        replay_gain: None,
    }
}
