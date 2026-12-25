//! Local and imported playlist detail views.

use dioxus::prelude::*;

use crate::model::catalog::{OnlinePlaylist, Playlist};
use crate::ui::components::shared::{PageFrame, StateNotice};
use crate::ui::pages::library::mutate_user_library;
use crate::ui::pages::library::{LibrarySongs, online_song_to_song};
use crate::ui::services::ui_services;
use crate::ui::state::app_state;

fn local_playlist(state: &crate::ui::state::AppState, id: &str) -> Option<Playlist> {
    state
        .library
        .playlists
        .iter()
        .chain(state.library.local_playlists.iter())
        .find(|playlist| playlist.id == id)
        .cloned()
}

fn online_playlist(state: &crate::ui::state::AppState, id: &str) -> Option<OnlinePlaylist> {
    state
        .library
        .online_playlists
        .iter()
        .find(|playlist| playlist.id == id)
        .cloned()
}

#[component]
pub fn PlaylistDetailPage(id: String) -> Element {
    let state = app_state();
    let services = ui_services();
    let navigator = use_navigator();
    let snapshot = state.read().clone();
    let playlist = local_playlist(&snapshot, &id);
    let Some(playlist) = playlist else {
        return rsx! {
            PageFrame { title: "歌单".to_owned(), subtitle: "查看本地保存的歌单。".to_owned(),
                StateNotice {
                    status: crate::ui::components::shared::PageStatus::Unavailable,
                    action_href: "/library".to_owned(),
                    action_label: "返回音乐库".to_owned(),
                }
            }
        };
    };
    let playlist_id = playlist.id.clone();
    let is_local = state
        .read()
        .library
        .local_playlists
        .iter()
        .any(|item| item.id == playlist.id);
    let mut delete_state = state;
    let delete_navigator = navigator;
    let mut edited_name = use_signal(|| playlist.name.clone());
    let mut rename_state = state;
    let rename_id = playlist.id.clone();
    let current_name = playlist.name.clone();
    rsx! {
        PageFrame { title: playlist.name.clone(), subtitle: "管理歌单歌曲与播放队列。".to_owned(),
            div { class: "detail-context",
                strong { if is_local { "本地歌单" } else { "我的歌单" } }
                if let Some(description) = playlist.description.as_deref().filter(|value| !value.is_empty()) {
                    p { "{description}" }
                }
                p { "{playlist.songs.len()} 首歌曲 · 更新于 {playlist.updated_at}" }
            }
            div { class: "page-toolbar",
                a { class: "button button-secondary", href: "/library", "返回音乐库" }
                div { class: "state-actions",
                    input {
                        class: "playlist-name-input",
                        value: "{edited_name}",
                        aria_label: "歌单名称",
                        oninput: move |event| edited_name.set(event.value()),
                    }
                    button {
                        class: "button button-secondary",
                        disabled: edited_name().trim().is_empty() || edited_name().trim() == current_name,
                        onclick: move |_| {
                            let update = crate::library::PlaylistUpdate {
                                name: Some(edited_name().trim().to_owned()),
                                ..crate::library::PlaylistUpdate::default()
                            };
                            let now = chrono::Utc::now().to_rfc3339();
                            let updated = mutate_user_library(rename_state, services, |application| {
                                match is_local {
                                    true => application.update_local_playlist(&rename_id, update, &now),
                                    false => application.update_playlist(&rename_id, update, &now),
                                }
                            });
                            if updated == Some(true) {
                                rename_state.write().set_notice("歌单名称已更新");
                            }
                        },
                        "保存名称"
                    }
                }
                button {
                    class: "button button-quiet",
                    onclick: move |_| {
                        let deleted = mutate_user_library(delete_state, services, |application| {
                            match is_local {
                                true => application.delete_local_playlist(&playlist_id),
                                false => application.delete_playlist(&playlist_id),
                            }
                        });
                        if deleted.is_some() {
                            delete_state.write().set_notice("歌单已删除");
                            delete_navigator.push("/library");
                        }
                    },
                    "删除歌单"
                }
            }
            LibrarySongs {
                heading: "歌单歌曲".to_owned(),
                songs: playlist.songs,
                playlist_id: playlist.id,
                playlist_name: playlist.name,
                remove_from_playlist: true,
                local_playlist: is_local,
            }
        }
    }
}

/// Detail page for imported online playlists.  Refresh itself is owned by the
/// S4 application service; this view exposes the persisted sync state and the
/// existing toggle/remove mutations without inventing another network caller.
#[component]
pub fn MyOnlinePlaylistDetailPage(id: String) -> Element {
    let state = app_state();
    let services = ui_services();
    let navigator = use_navigator();
    let snapshot = state.read().clone();
    let playlist = online_playlist(&snapshot, &id);
    let Some(playlist) = playlist else {
        return rsx! {
            PageFrame { title: "在线歌单".to_owned(), subtitle: "查看已导入的在线歌单。".to_owned(),
                StateNotice {
                    status: crate::ui::components::shared::PageStatus::Unavailable,
                    action_href: "/library".to_owned(),
                    action_label: "返回音乐库".to_owned(),
                }
            }
        };
    };
    let songs = playlist
        .songs
        .iter()
        .map(online_song_to_song)
        .collect::<Vec<_>>();
    let can_refresh = !playlist.source_id.trim().is_empty();
    let auto_update = playlist.auto_update.unwrap_or(false);
    let playlist_id = playlist.id.clone();
    let mut mutation_state = state;
    let delete_navigator = navigator;
    let conversion_songs = songs.clone();
    let conversion_id = playlist.id.clone();
    let conversion_name = playlist.name.clone();
    let remove_playlist_id = playlist_id.clone();
    rsx! {
        PageFrame { title: playlist.name.clone(), subtitle: "查看已导入的在线歌单。".to_owned(),
            div { class: "detail-context",
                strong { "在线来源：{playlist.source:?}" }
                p { "{playlist.song_count} 首歌曲 · 导入于 {playlist.imported_at}" }
                if let Some(last_synced) = playlist.last_synced_at.as_ref().and_then(Option::as_deref) {
                    p { "最近同步：{last_synced}" }
                }
                if let Some(error) = playlist.last_sync_error.as_ref().and_then(Option::as_deref) {
                    p { "同步失败：{error}" }
                }
            }
            div { class: "page-toolbar",
                a { class: "button button-secondary", href: "/library", "返回音乐库" }
                button {
                    class: "button button-quiet",
                    disabled: !can_refresh,
                    onclick: move |_| {
                        mutate_user_library(mutation_state, services, |application| {
                            application.set_online_playlist_auto_update(&playlist_id, !auto_update)
                        });
                    },
                    if auto_update { "关闭自动更新" } else { "开启自动更新" }
                }
                button {
                    class: "button button-secondary",
                    disabled: conversion_songs.is_empty(),
                    onclick: move |_| {
                        let now = chrono::Utc::now().to_rfc3339();
                        let new_id = format!("local_playlist_{}", chrono::Utc::now().timestamp_millis());
                        let converted = mutate_user_library(mutation_state, services, |application| {
                            application.convert_online_playlist_to_local(&conversion_id, &conversion_songs, &new_id, &now)
                        });
                        if converted.is_some_and(|playlist| playlist.is_some()) {
                            mutation_state.write().set_notice(format!("已将「{}」保存为本地歌单", conversion_name));
                        }
                    },
                    "保存为本地歌单"
                }
                button {
                    class: "button button-quiet",
                    onclick: move |_| {
                        if mutate_user_library(mutation_state, services, |application| application.remove_online_playlist(&remove_playlist_id)).is_some_and(|removed| removed) {
                            mutation_state.write().set_notice("已移除导入的歌单");
                            delete_navigator.push("/library");
                        }
                    },
                    "移除导入"
                }
            }
            LibrarySongs {
                heading: "在线歌曲".to_owned(),
                songs,
                playlist_id: format!("my-online-playlist-{}", playlist.id),
                playlist_name: playlist.name,
            }
        }
    }
}
