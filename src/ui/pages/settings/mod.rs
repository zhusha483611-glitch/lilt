//! Settings route.  Presentation state lives here; persistence and host
//! capabilities remain owned by the storage/desktop services.

use dioxus::prelude::*;

use crate::desktop::DesktopPlatform;
use crate::model::player::PlayMode;
use crate::model::song::{AudioQuality, Platform};
use crate::settings::source_switch::SourceSwitchStageId;
use crate::ui::components::settings::BackupModal;
use crate::ui::services::ui_services;
use crate::ui::state::app_state;

const SETTINGS_SECTIONS: [(&str, &str); 10] = [
    ("appearance", "外观"),
    ("window", "窗口"),
    ("lyrics", "歌词"),
    ("audio", "音频"),
    ("cache", "缓存"),
    ("data", "数据管理"),
    ("sync", "数据同步"),
    ("sources", "音源与换源"),
    ("diagnostics", "诊断"),
    ("about", "关于"),
];

const SYSTEM_FONTS: [(&str, &str); 10] = [
    ("", "系统默认"),
    ("PingFang SC, sans-serif", "苹方"),
    ("\"Hiragino Sans GB\", sans-serif", "冬青黑体"),
    ("\"Microsoft YaHei\", sans-serif", "微软雅黑"),
    ("\"Source Han Sans SC\", sans-serif", "思源黑体"),
    ("\"Noto Sans SC\", sans-serif", "Noto Sans SC"),
    ("\"SF Pro Display\", sans-serif", "SF Pro Display"),
    ("\"Helvetica Neue\", sans-serif", "Helvetica Neue"),
    ("Georgia, serif", "Georgia"),
    ("\"Courier New\", monospace", "Courier New"),
];

fn display_theme(theme: &str) -> &'static str {
    match theme {
        "light" => "浅色",
        "system" => "跟随系统",
        _ => "深色",
    }
}

fn display_quality(quality: &AudioQuality) -> &'static str {
    match quality {
        AudioQuality::K128 => "标准 128k",
        AudioQuality::K320 => "高品 320k",
        AudioQuality::Flac => "无损 FLAC",
        AudioQuality::Flac24Bit => "Hi-Res 24bit",
        AudioQuality::Hires => "Hi-Res",
        AudioQuality::Atmos => "空间音频",
        AudioQuality::Master => "Master",
    }
}

fn persist_document(state: &mut crate::ui::state::AppState, name: &str, value: serde_json::Value) {
    state.persisted_documents.insert(name.to_owned(), value);
    state.set_notice(format!("{name} 设置已暂存；由宿主写入后在重启时生效"));
}

#[component]
pub fn Settings() -> Element {
    let mut state = app_state();
    let mut active_section = use_signal(|| "appearance".to_owned());
    let mut show_backup = use_signal(|| false);
    let draft_dislike_rules = use_signal(|| state.read().feature.dislike_rules.clone());
    let mut save_message = use_signal(|| None::<(bool, String)>);
    let open_backup = move |_| show_backup.set(true);

    let section = active_section();
    let writeback_errors = state
        .read()
        .document_errors
        .iter()
        .filter(|error| error.starts_with("app state writeback failed:"))
        .cloned()
        .collect::<Vec<_>>();
    let save_ui = move |_| {
        let mut guard = state.write();
        let document = guard.ui.to_persisted();
        persist_document(&mut guard, "ui", document);
        save_message.set(Some((
            true,
            "外观和窗口设置已更新，等待宿主写盘。".to_owned(),
        )));
    };
    let save_lyrics = move |_| {
        let mut guard = state.write();
        let document = guard.ui.to_persisted();
        persist_document(&mut guard, "ui", document);
        save_message.set(Some((true, "歌词设置已更新，等待宿主写盘。".to_owned())));
    };
    let save_audio = move |_| {
        let mut guard = state.write();
        let document = serde_json::json!({ "state": guard.player.to_persisted(), "version": 0 });
        persist_document(&mut guard, "player", document);
        save_message.set(Some((true, "音频设置已更新，等待宿主写盘。".to_owned())));
    };
    let save_rules = move |_| {
        let mut guard = state.write();
        guard.feature.set_dislike_rules(&draft_dislike_rules());
        let document = guard.feature.to_persisted();
        persist_document(&mut guard, "feature", document);
        save_message.set(Some((
            true,
            "屏蔽规则已规范化并更新，等待宿主写盘。".to_owned(),
        )));
    };

    rsx! {
        style { {include_str!("../../components/settings/styles.css")} }
        section { class: "settings-page", aria_labelledby: "settings-title",
            div { class: "settings-shell",
                header { class: "settings-header",
                    div {
                        h1 { id: "settings-title", "设置" }
                        p { "调整外观、播放和数据；每个保存操作都会先反馈结果。" }
                    }
                    a { href: "/", "返回首页" }
                }
                div { class: "settings-layout",
                    nav { class: "settings-nav", aria_label: "设置分类",
                        for (id, label) in SETTINGS_SECTIONS {
                            button {
                                class: if section == id { "active" } else { "" },
                                aria_current: if section == id { "page" } else { "false" },
                                onclick: move |_| active_section.set(id.to_owned()),
                                "{label}"
                            }
                        }
                    }
                    main { class: "settings-content",
                        if section == "appearance" {
                            AppearanceSection { state: state, on_save: save_ui }
                        } else if section == "window" {
                            WindowSection { state: state, on_save: save_ui }
                        } else if section == "lyrics" {
                            LyricsSection { state: state, on_save: save_lyrics }
                        } else if section == "audio" {
                            AudioSection { state: state, on_save: save_audio }
                        } else if section == "cache" {
                            CacheSection { state: state }
                        } else if section == "data" {
                            DataSection { state: state, draft: draft_dislike_rules, on_save: save_rules, on_open_backup: open_backup }
                        } else if section == "sync" {
                            SyncSection {}
                        } else if section == "sources" {
                            SourceSection { state: state }
                        } else if section == "diagnostics" {
                            DiagnosticsSection { state: state }
                        } else {
                            AboutSection {}
                        }
                        if !writeback_errors.is_empty() {
                            div { class: "settings-status error", role: "alert",
                                strong { "设置写盘失败" }
                                ul { class: "settings-error-list",
                                    for error in writeback_errors {
                                        li { "{error}" }
                                    }
                                }
                            }
                        }
                        if let Some((success, message)) = save_message() {
                            div { class: if success { "settings-status success" } else { "settings-status error" }, role: "status", "{message}" }
                        }
                    }
                }
            }
        }
        BackupModal {
            is_open: show_backup(),
            on_close: move |_| show_backup.set(false),
        }
    }
}

#[derive(Props, Clone, PartialEq)]
struct SaveProps {
    state: crate::ui::state::AppStateSignal,
    on_save: EventHandler<()>,
}

#[component]
fn AppearanceSection(props: SaveProps) -> Element {
    let mut state = props.state;
    let ui = state.read().ui.clone();
    rsx! {
        section { class: "settings-card",
            h2 { "外观" }
            p { "设置主题、系统字体和字号；更改保存在 ui 文档。" }
            div { class: "settings-stack",
                div { class: "settings-row",
                    div { div { class: "settings-label", "字体" }, p { class: "settings-help", "选择系统字体，或在下方填写已安装字体名称。" } }
                    div { class: "settings-control",
                        select {
                            value: "{ui.font_family}",
                            onchange: move |event| state.write().ui.font_family = event.value(),
                            for (font, label) in SYSTEM_FONTS {
                                option { value: "{font}", "{label}" }
                            }
                        }
                    }
                }
                div { class: "settings-row",
                    div { div { class: "settings-label", "自定义字体" }, p { class: "settings-help", "输入系统已安装的字体族名称。" } }
                    div { class: "settings-control",
                        input {
                            r#type: "text",
                            value: "{ui.font_family}",
                            placeholder: "例如：Noto Sans CJK SC",
                            oninput: move |event| state.write().ui.font_family = event.value(),
                        }
                    }
                }
                div { class: "settings-row",
                    div { div { class: "settings-label", "主题" }, p { class: "settings-help", "保存主题偏好；全局主题应用尚未接入。" } }
                    div { class: "settings-choice-group",
                        for theme in ["light", "dark", "system"] {
                            button {
                                class: if ui.theme == theme { "settings-choice active" } else { "settings-choice" },
                                onclick: move |_| state.write().ui.theme = theme.to_owned(),
                                "{display_theme(theme)}"
                            }
                        }
                    }
                }
                div { class: "settings-row",
                    div { div { class: "settings-label", "全局字号" }, p { class: "settings-help", "范围 12–30 px。" } }
                    div { class: "settings-control",
                        input {
                            r#type: "number",
                            min: "12",
                            max: "30",
                            value: "{ui.global_font_size}",
                            oninput: move |event| {
                                if let Ok(value) = event.parsed::<f64>() {
                                    state.write().ui.global_font_size = value.clamp(12.0, 30.0);
                                }
                            },
                        }
                    }
                }
            }
            div { class: "settings-actions",
                button { class: "button button-primary", onclick: move |_| props.on_save.call(()), "保存外观设置" }
            }
            div { class: "settings-capability unsupported",
                strong { "字体文件导入" }
                span { "文件选择和自定义字体文件嵌入尚未接入；这里可保存系统已安装字体的名称。" }
            }
        }
    }
}

#[component]
fn WindowSection(props: SaveProps) -> Element {
    let mut state = props.state;
    let ui = state.read().ui.clone();
    rsx! {
        section { class: "settings-card",
            h2 { "窗口行为" }
            p { "保存关闭行为和置顶偏好。" }
            div { class: "settings-stack",
                div { class: "settings-row",
                    div { div { class: "settings-label", "关闭窗口" }, p { class: "settings-help", "询问、隐藏到后台或直接退出。" } }
                    div { class: "settings-control",
                        select {
                            value: "{ui.close_behavior}",
                            onchange: move |event| state.write().ui.close_behavior = event.value(),
                            option { value: "ask", "关闭前询问" }
                            option { value: "background", "隐藏到后台" }
                            option { value: "quit", "直接退出" }
                        }
                    }
                }
                label { class: "settings-check",
                    input {
                        r#type: "checkbox",
                        checked: ui.main_window_always_on_top,
                        onchange: move |event| state.write().ui.main_window_always_on_top = event.checked(),
                    }
                    "窗口置顶偏好"
                }
            }
            div { class: "settings-capability unsupported",
                strong { "窗口控制" }
                span { "当前 native host 只提供关闭决策规则，尚未把关闭设置和置顶偏好接到实际窗口事件。" }
            }
            div { class: "settings-actions", button { class: "button button-primary", onclick: move |_| props.on_save.call(()), "保存窗口设置" } }
        }
    }
}

#[component]
fn LyricsSection(props: SaveProps) -> Element {
    let mut state = props.state;
    let ui = state.read().ui.clone();
    rsx! {
        section { class: "settings-card",
            h2 { "歌词" }
            p { "选择歌词播放器和背景偏好；当前没有独立歌词面板用于实时预览这些设置。" }
            div { class: "settings-stack",
                div { class: "settings-row",
                    div { div { class: "settings-label", "歌词播放器" }, p { class: "settings-help", "支持默认、Apple Music 风格和 Mineradio。" } }
                    div { class: "settings-control",
                        select {
                            value: "{ui.lyrics_player_mode}",
                            onchange: move |event| state.write().ui.lyrics_player_mode = event.value(),
                            option { value: "default", "默认歌词" }
                            option { value: "amll", "Apple Music 风格" }
                            option { value: "mineradio", "Mineradio" }
                        }
                    }
                }
                div { class: "settings-row",
                    div { div { class: "settings-label", "播放器背景" }, p { class: "settings-help", "当前 UI 只保存偏好，不会伪报宿主渲染已启用。" } }
                    div { class: "settings-control",
                        select {
                            value: "{ui.player_backdrop_mode}",
                            onchange: move |event| state.write().ui.player_backdrop_mode = event.value(),
                            option { value: "dynamic", "动态背景" }
                            option { value: "static", "静态背景" }
                            option { value: "amll", "歌词背景" }
                        }
                    }
                }
                label { class: "settings-check",
                    input {
                        r#type: "checkbox",
                        checked: ui.amll_lyric_settings.enable_blur,
                        onchange: move |event| state.write().ui.amll_lyric_settings.enable_blur = event.checked(),
                    }
                    "Apple Music 歌词模糊背景"
                }
                label { class: "settings-check",
                    input {
                        r#type: "checkbox",
                        checked: ui.amll_lyric_settings.enable_scale,
                        onchange: move |event| state.write().ui.amll_lyric_settings.enable_scale = event.checked(),
                    }
                    "Apple Music 歌词缩放动画"
                }
                div { class: "settings-row",
                    div { div { class: "settings-label", "AMLL 字号" }, p { class: "settings-help", "范围 24–72。" } }
                    div { class: "settings-control", input { r#type: "number", min: "24", max: "72", value: "{ui.amll_lyric_settings.font_size}", onchange: move |event| if let Ok(value) = event.parsed::<f64>() {
                        state.write().ui.amll_lyric_settings.font_size = value.clamp(24.0, 72.0);
                    } } }
                }
                div { class: "settings-row",
                    div { div { class: "settings-label", "行高" }, p { class: "settings-help", "范围 1.0–1.8。" } }
                    div { class: "settings-control", input { r#type: "number", min: "1", max: "1.8", step: "0.1", value: "{ui.amll_lyric_settings.line_height}", onchange: move |event| if let Ok(value) = event.parsed::<f64>() {
                        state.write().ui.amll_lyric_settings.line_height = value.clamp(1.0, 1.8);
                    } } }
                }
                div { class: "settings-row",
                    div { div { class: "settings-label", "行间距" }, p { class: "settings-help", "范围 0.2–1.2。" } }
                    div { class: "settings-control", input { r#type: "number", min: "0.2", max: "1.2", step: "0.1", value: "{ui.amll_lyric_settings.line_gap}", onchange: move |event| if let Ok(value) = event.parsed::<f64>() {
                        state.write().ui.amll_lyric_settings.line_gap = value.clamp(0.2, 1.2);
                    } } }
                }
                div { class: "settings-row",
                    div { div { class: "settings-label", "当前行位置" }, p { class: "settings-help", "范围 0.25–0.65。" } }
                    div { class: "settings-control", input { r#type: "number", min: "0.25", max: "0.65", step: "0.01", value: "{ui.amll_lyric_settings.align_position}", onchange: move |event| if let Ok(value) = event.parsed::<f64>() {
                        state.write().ui.amll_lyric_settings.align_position = value.clamp(0.25, 0.65);
                    } } }
                }
            }
            div { class: "settings-actions", button { class: "button button-primary", onclick: move |_| props.on_save.call(()), "保存歌词设置" } }
        }
    }
}

#[component]
fn AudioSection(props: SaveProps) -> Element {
    let mut state = props.state;
    let session = state.read().player.clone();
    let play_mode_value = match &session.play_mode {
        PlayMode::Sequence => "sequence",
        PlayMode::Loop => "loop",
        PlayMode::Single => "single",
        PlayMode::Shuffle => "shuffle",
    };
    rsx! {
        section { class: "settings-card",
            h2 { "音频" }
            p { "音质、音量、播放模式和预加载选项会更新当前播放状态。" }
            div { class: "settings-stack",
                div { class: "settings-row",
                    div { div { class: "settings-label", "默认音质" }, p { class: "settings-help", "当前：{display_quality(&session.quality)}" } }
                    div { class: "settings-control",
                        select {
                            value: "{session.quality_label}",
                            onchange: move |event| {
                                let quality = match event.value().as_str() {
                                    "128k" => AudioQuality::K128,
                                    "flac" => AudioQuality::Flac,
                                    "flac24bit" => AudioQuality::Flac24Bit,
                                    "hires" => AudioQuality::Hires,
                                    "atmos" => AudioQuality::Atmos,
                                    "master" => AudioQuality::Master,
                                    _ => AudioQuality::K320,
                                };
                                let mut guard = state.write();
                                guard.player.set_quality(quality);
                                guard.sync_player_snapshot();
                            },
                            option { value: "128k", "标准 128k" }
                            option { value: "320k", "高品 320k" }
                            option { value: "flac", "无损 FLAC" }
                            option { value: "flac24bit", "Hi-Res 24bit" }
                            option { value: "hires", "Hi-Res" }
                            option { value: "atmos", "空间音频" }
                            option { value: "master", "Master" }
                        }
                    }
                }
                div { class: "settings-row",
                    div { div { class: "settings-label", "预加载歌曲" }, p { class: "settings-help", "范围 0–3 首，减少连续播放等待。" } }
                    div { class: "settings-control",
                        input {
                            r#type: "number", min: "0", max: "3",
                            value: "{session.preload_song_count}",
                            oninput: move |event| {
                                if let Ok(value) = event.parsed::<u32>() {
                                    state.write().player.preload_song_count = value.min(3);
                                }
                            },
                        }
                    }
                }
                div { class: "settings-row",
                    div { div { class: "settings-label", "音量" }, p { class: "settings-help", "当前播放音量。" } }
                    div { class: "settings-control", input { r#type: "range", min: "0", max: "1", step: "0.01", value: "{session.volume}", onchange: move |event| if let Ok(value) = event.parsed::<f64>() {
                        let mut guard = state.write();
                        guard.player.set_volume(value);
                        guard.sync_player_snapshot();
                    } } }
                }
                div { class: "settings-row",
                    div { div { class: "settings-label", "播放模式" }, p { class: "settings-help", "选择当前队列的播放顺序。" } }
                    div { class: "settings-control", select { value: "{play_mode_value}", onchange: move |event| {
                        let mode = match event.value().as_str() {
                            "loop" => PlayMode::Loop,
                            "single" => PlayMode::Single,
                            "shuffle" => PlayMode::Shuffle,
                            _ => PlayMode::Sequence,
                        };
                        let mut guard = state.write();
                        guard.player.play_mode = mode;
                        guard.sync_player_snapshot();
                    },
                        option { value: "sequence", "顺序播放" }
                        option { value: "loop", "列表循环" }
                        option { value: "single", "单曲循环" }
                        option { value: "shuffle", "随机播放" }
                    } }
                }
                label { class: "settings-check",
                    input {
                        r#type: "checkbox",
                        checked: session.auto_temporary_source_switch,
                        onchange: move |event| state.write().player.auto_temporary_source_switch = event.checked(),
                    }
                    "播放失败时临时换源"
                }
                div { class: "settings-capability unsupported",
                    strong { "输出设备" }
                    span { "当前 Web/Desktop UI 尚未接入真实 setSinkId；不会把设备切换显示为成功。" }
                }
                div { class: "settings-capability unsupported",
                    strong { "均衡器、混响与空间音效" }
                    span { "偏好字段已在播放器状态中，但 audio host 还没有消费处理链配置。" }
                }
            }
            div { class: "settings-actions", button { class: "button button-primary", onclick: move |_| props.on_save.call(()), "保存音频设置" } }
        }
    }
}

#[component]
fn CacheSection(state: crate::ui::state::AppStateSignal) -> Element {
    let services = ui_services();
    let cache_handle = services.read().cache.clone();
    let audio_cache_handle = services.read().audio_cache.clone();
    let cache_settings = state
        .read()
        .persisted_document("cache-settings")
        .cloned()
        .unwrap_or_else(|| cache_handle.borrow().to_document());
    let audio_settings = state
        .read()
        .persisted_document("audio-cache-settings")
        .cloned()
        .unwrap_or_else(|| audio_cache_handle.borrow().to_document());
    let enabled = cache_settings
        .get("enabled")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(true);
    let max_size = cache_settings
        .get("maxSizeMB")
        .and_then(serde_json::Value::as_f64)
        .unwrap_or(128.0);
    let audio_enabled = audio_settings
        .get("enabled")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(true);
    let audio_max_size = audio_settings
        .get("maxSizeMB")
        .and_then(serde_json::Value::as_f64)
        .unwrap_or(512.0);
    let audio_stats = audio_cache_handle.borrow_mut().stats();
    let api_stats = cache_handle.borrow_mut().stats();
    let mut status = use_signal(|| None::<(bool, String)>);
    let mut state = state;
    let api_toggle_cache = cache_handle.clone();
    let api_limit_cache = cache_handle.clone();
    let api_clear_cache = cache_handle;
    let audio_toggle_cache = audio_cache_handle.clone();
    let audio_limit_cache = audio_cache_handle.clone();
    let audio_clear_cache = audio_cache_handle;
    rsx! {
        section { class: "settings-card",
            h2 { "缓存管理" }
            p { "API 缓存与音频缓存分开控制；API 缓存当前 {api_stats.entries} 条，占用约 {api_stats.size_bytes} B。" }
            div { class: "settings-stack",
                div { class: "settings-row",
                    div { div { class: "settings-label", "API 缓存" }, p { class: "settings-help", "当前上限 {max_size:.0} MB。" } }
                    label { class: "settings-check", input { r#type: "checkbox", checked: enabled, onchange: move |event| {
                        let mut service = api_toggle_cache.borrow_mut();
                        service.update_settings(Some(event.checked()), Some(max_size));
                        state.write().persisted_documents.insert("cache-settings".to_owned(), service.to_document());
                    } }, "启用" }
                }
                div { class: "settings-row",
                    div { div { class: "settings-label", "API 缓存上限" }, p { class: "settings-help", "最小值由 cache service 归一化。" } }
                    div { class: "settings-control", input { r#type: "number", min: "1", value: "{max_size}", onchange: move |event| if let Ok(value) = event.parsed::<f64>() {
                        let mut service = api_limit_cache.borrow_mut();
                        service.update_settings(Some(enabled), Some(value));
                        state.write().persisted_documents.insert("cache-settings".to_owned(), service.to_document());
                    } } }
                }
                div { class: "settings-row",
                    div { div { class: "settings-label", "音频缓存" }, p { class: "settings-help", "当前上限 {audio_max_size:.0} MB；已缓存 {audio_stats.as_ref().map_or(0, |stats| stats.count)} 首歌曲。" } }
                    label { class: "settings-check", input { r#type: "checkbox", checked: audio_enabled, onchange: move |event| {
                        let mut audio = audio_toggle_cache.borrow_mut();
                        let mut config = audio.config();
                        config.enabled = event.checked();
                        match audio.set_config(config) {
                            Ok(()) => { state.write().persisted_documents.insert("audio-cache-settings".to_owned(), audio.to_document()); },
                            Err(error) => status.set(Some((false, format!("音频缓存设置失败：{error}")))),
                        }
                    } }, "启用" }
                }
                div { class: "settings-row",
                    div { div { class: "settings-label", "音频缓存上限" }, p { class: "settings-help", "最小值由缓存服务归一化。" } }
                    div { class: "settings-control", input { r#type: "number", min: "1", value: "{audio_max_size}", onchange: move |event| if let Ok(value) = event.parsed::<f64>() {
                        let mut audio = audio_limit_cache.borrow_mut();
                        let mut config = audio.config();
                        config.max_size_bytes = (value.max(1.0) * 1024.0 * 1024.0) as usize;
                        match audio.set_config(config) {
                            Ok(()) => { state.write().persisted_documents.insert("audio-cache-settings".to_owned(), audio.to_document()); },
                            Err(error) => status.set(Some((false, format!("音频缓存设置失败：{error}")))),
                        }
                    } } }
                }
                if let Err(error) = &audio_stats {
                    div { class: "settings-status error", role: "alert", "读取音频缓存统计失败：{error}" }
                }
                if audio_stats.is_ok() {
                    div { class: "settings-capability available",
                        strong { "音频缓存运行时" }
                        span { "当前 host 已提供缓存策略和清理接口；浏览器端仍受存储配额影响，失败会直接反馈。" }
                    }
                }
            }
            if let Some((success, message)) = status() {
                div { class: if success { "settings-status success" } else { "settings-status error" }, role: "status", "{message}" }
            }
            div { class: "settings-actions",
                button { class: "button button-secondary", onclick: move |_| {
                    let removed = api_clear_cache.borrow_mut().clear_all();
                    status.set(Some((true, format!("已清理 {removed} 个 API 缓存条目"))));
                }, "清理 API 缓存" }
                button { class: "button button-secondary", onclick: move |_| match audio_clear_cache.borrow_mut().clear() {
                    Ok(()) => status.set(Some((true, "已清理音频缓存".to_owned()))),
                    Err(error) => status.set(Some((false, format!("清理音频缓存失败：{error}")))),
                }, "清理音频缓存" }
            }
        }
    }
}

#[derive(Props, Clone, PartialEq)]
struct DataProps {
    state: crate::ui::state::AppStateSignal,
    draft: Signal<String>,
    on_save: EventHandler<()>,
    on_open_backup: EventHandler<()>,
}

#[component]
fn DataSection(props: DataProps) -> Element {
    let mut state = props.state;
    let mut draft = props.draft;
    let feature = state.read().feature.clone();
    let library = state.read().library.clone();
    rsx! {
        section { class: "settings-card",
            h2 { "数据管理" }
            p { "屏蔽规则在保存前会按规则服务规范化；清空搜索历史只影响当前会话。" }
            div { class: "settings-list",
                li { span { "在线收藏" } small { "{library.favorites.len()} 首" } }
                li { span { "本地收藏" } small { "{library.local_favorites.len()} 首" } }
                li { span { "自建歌单" } small { "{library.playlists.len()} 个" } }
                li { span { "最近播放" } small { "{library.recently_played.len()} 首" } }
                li { span { "搜索历史" } small { "{feature.search_history.len()} 条" } }
            }
            label { class: "settings-label", "屏蔽规则"
                textarea {
                    value: "{draft}",
                    placeholder: "歌名@歌手，每行一条…",
                    oninput: move |event| draft.set(event.value()),
                }
            }
            div { class: "settings-actions",
                button { class: "button button-primary", onclick: move |_| props.on_save.call(()), "保存屏蔽规则" }
                button { class: "button button-secondary", onclick: move |_| props.on_open_backup.call(()), "备份与恢复" }
                button { class: "button button-secondary", onclick: move |_| {
                    let mut guard = state.write();
                    guard.feature.clear_search_history();
                    guard.set_notice("搜索历史已清空");
                }, "清空搜索历史" }
            }
        }
    }
}

#[component]
fn SyncSection() -> Element {
    rsx! {
        section { class: "settings-card",
            h2 { "数据同步" }
            p { "局域网同步需要设备身份、连接状态和冲突处理 runtime。" }
            div { class: "settings-capability unsupported",
                strong { "同步 runtime 未连接" }
                span { "Rust 协议和 WebSocket runtime 已定义，但当前 app shell 尚未提供连接、设备状态及冲突处理 facade。" }
            }
            div { class: "settings-actions",
                button { class: "button button-secondary", disabled: true, "连接设备" }
            }
        }
    }
}

#[component]
fn SourceSection(state: crate::ui::state::AppStateSignal) -> Element {
    let mut state = state;
    let mut save_message = use_signal(|| None::<String>);
    let snapshot = state.read().clone();
    let source_switch = snapshot.source_switch;
    let lx_sources = snapshot.lx_library.sources().to_vec();
    let mut script_order = source_switch.script_order.clone();
    for source in &lx_sources {
        if !script_order.contains(&source.id) {
            script_order.push(source.id.clone());
        }
    }
    let labels = [
        (SourceSwitchStageId::Origin, "原音源"),
        (SourceSwitchStageId::FindMusic, "查找音乐"),
        (SourceSwitchStageId::Scripts, "LX 脚本"),
    ];
    rsx! {
        section { class: "settings-card",
            h2 { "音源与换源" }
            p { "智能换源设置消费 source-switch 文档；脚本导入和运行由 LX host 负责。" }
            label { class: "settings-check",
                input { r#type: "checkbox", checked: source_switch.enabled, onchange: move |event| state.write().source_switch.set_enabled(event.checked()) }
                "启用智能换源"
            }
            label { class: "settings-check",
                input { r#type: "checkbox", checked: source_switch.remember_toggle_choices, onchange: move |event| state.write().source_switch.set_remember_toggle_choices(event.checked()) }
                "记住跨平台换源结果"
            }
            div { class: "settings-stack",
                for (stage_id, label) in labels {
                    {
                        let stage = source_switch.stages.iter().find(|stage| stage.id == stage_id);
                        let enabled = stage.is_some_and(|stage| stage.enabled);
                        let stage_index = source_switch.stages.iter().position(|stage| stage.id == stage_id).unwrap_or(0);
                        let stage_count = source_switch.stages.len();
                        rsx! {
                            div { class: "settings-row",
                                label { class: "settings-check",
                                    input {
                                        r#type: "checkbox",
                                        checked: enabled,
                                        onchange: move |event| state.write().source_switch.set_stage_enabled(stage_id, event.checked()),
                                    }
                                    "{label}"
                                }
                                div { class: "settings-actions",
                                    button { class: "button button-secondary", disabled: stage_index == 0, aria_label: "上移{label}", onclick: move |_| state.write().source_switch.move_stage(stage_id, -1), "上移" }
                                    button { class: "button button-secondary", disabled: stage_index + 1 >= stage_count, aria_label: "下移{label}", onclick: move |_| state.write().source_switch.move_stage(stage_id, 1), "下移" }
                                }
                            }
                        }
                    }
                }
            }
            h3 { "跨平台顺序" }
            p { class: "settings-muted", "查找音乐阶段按此顺序尝试其他平台。" }
            ul { class: "settings-list",
                for (index, platform) in source_switch.platform_order.iter().enumerate() {
                    {
                        let key = match platform {
                            Platform::Netease => "netease",
                            Platform::Qq => "qq",
                            Platform::Kuwo => "kuwo",
                            Platform::Kugou => "kugou",
                            Platform::Migu => "migu",
                        };
                        let name = match platform {
                            Platform::Netease => "网易云音乐",
                            Platform::Qq => "QQ 音乐",
                            Platform::Kuwo => "酷我音乐",
                            Platform::Kugou => "酷狗音乐",
                            Platform::Migu => "咪咕音乐",
                        };
                        let enabled = source_switch.platform_enabled.get(key).and_then(serde_json::Value::as_bool).unwrap_or(true);
                        let item = platform.clone();
                        let item_up = platform.clone();
                        let item_down = platform.clone();
                        rsx! {
                            li {
                                label { class: "settings-check",
                                    input { r#type: "checkbox", checked: enabled, onchange: move |event| state.write().source_switch.set_platform_enabled(item.clone(), event.checked()) }
                                    "{index + 1}. {name}"
                                }
                                div { class: "settings-actions",
                                    button { class: "button button-secondary", disabled: index == 0, aria_label: "上移{name}", onclick: move |_| state.write().source_switch.move_platform(item_up.clone(), -1), "上移" }
                                    button { class: "button button-secondary", disabled: index + 1 == source_switch.platform_order.len(), aria_label: "下移{name}", onclick: move |_| state.write().source_switch.move_platform(item_down.clone(), 1), "下移" }
                                }
                            }
                        }
                    }
                }
            }
            h3 { "LX 脚本顺序" }
            label { class: "settings-check",
                input {
                    r#type: "checkbox",
                    checked: snapshot.lx_library.global_allow_update_alert(),
                    onchange: move |event| state.write().lx_library.set_global_allow_update_alert(event.checked()),
                }
                "允许 LX 音源更新提醒"
            }
            if script_order.is_empty() {
                p { class: "settings-muted", "尚未导入 LX 脚本。" }
            } else {
                ul { class: "settings-list",
                    for (index, script_id) in script_order.iter().enumerate() {
                        {
                            let script = lx_sources.iter().find(|source| source.id == *script_id);
                            let name = script.map(|source| source.script_info.name.as_str()).unwrap_or(script_id.as_str());
                            let enabled = source_switch.script_enabled.get(script_id).and_then(serde_json::Value::as_bool).unwrap_or(true);
                            let updates_enabled = script.is_some_and(|source| source.allow_show_update_alert);
                            let id = script_id.clone();
                            let update_id = script_id.clone();
                            let id_up = script_id.clone();
                            let id_down = script_id.clone();
                            rsx! {
                                li {
                                    label { class: "settings-check",
                                        input { r#type: "checkbox", checked: enabled, onchange: move |event| state.write().source_switch.set_script_enabled(&id, event.checked()) }
                                        "{index + 1}. {name}"
                                    }
                                    if script.is_some() {
                                        label { class: "settings-check",
                                            input { r#type: "checkbox", checked: updates_enabled, onchange: move |event| { let _ = state.write().lx_library.set_source_allow_update_alert(&update_id, event.checked()); } }
                                            "更新提醒"
                                        }
                                    }
                                    div { class: "settings-actions",
                                        button { class: "button button-secondary", disabled: index == 0, aria_label: "上移{name}", onclick: move |_| state.write().source_switch.move_script(&id_up, -1), "上移" }
                                        button { class: "button button-secondary", disabled: index + 1 == script_order.len(), aria_label: "下移{name}", onclick: move |_| state.write().source_switch.move_script(&id_down, 1), "下移" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            div { class: "settings-capability unsupported",
                strong { "LX 脚本管理" }
                span { "此处可以调整已记录脚本的备用顺序；导入、激活、删除、脚本运行和更新检查等待 LX host facade。" }
            }
            div { class: "settings-actions",
                button { class: "button button-secondary", onclick: move |_| state.write().source_switch.reset_platform_order(), "恢复平台顺序" }
                button { class: "button button-primary", onclick: move |_| {
                    let mut guard = state.write();
                    let script_ids = guard.lx_library.sources().iter().map(|source| source.id.clone()).collect::<Vec<_>>();
                    guard.source_switch.sync_scripts(&script_ids);
                    guard.player.source_switch = guard.source_switch.clone();
                    let document = guard.source_switch.to_persisted();
                    persist_document(&mut guard, "source-switch", document);
                    save_message.set(Some("换源设置已更新，等待宿主写盘。".to_owned()));
                }, "保存换源设置" }
            }
            if let Some(message) = save_message() {
                div { class: "settings-status success", role: "status", "{message}" }
            }
        }
    }
}

#[component]
fn DiagnosticsSection(state: crate::ui::state::AppStateSignal) -> Element {
    let snapshot = state.read().clone();
    let platform = DesktopPlatform::current().as_str();
    rsx! {
        section { class: "settings-card",
            h2 { "诊断" }
            p { "这里显示启动时可见的文档和能力状态，不会把未接入的服务标记为成功。" }
            ul { class: "settings-list",
                li { span { "运行平台" } small { "{platform}" } }
                li { span { "已水合文档" } small { "{snapshot.persisted_documents.len()} 个" } }
                li { span { "LX 音源" } small { "{snapshot.lx_library.sources().len()} 个" } }
                li { span { "播放器队列" } small { "{snapshot.player.playlist.len()} 首" } }
            }
            if !snapshot.document_errors.is_empty() {
                div { class: "settings-status error", "水合错误" }
                ul { class: "settings-error-list",
                    for error in snapshot.document_errors { li { "{error}" } }
                }
            } else {
                div { class: "settings-status success", role: "status", "已水合文档没有错误" }
            }
            if let Some(error) = snapshot.error {
                div { class: "settings-status error", role: "alert", "{error}" }
            }
        }
    }
}

#[component]
fn AboutSection() -> Element {
    rsx! {
        section { class: "settings-card",
            h2 { "关于 Lilt" }
            p { "Rust UI 设置页正在逐步接入各平台 host 能力。" }
            div { class: "settings-capability available",
                strong { "当前 UI" }
                span { "设置状态、错误反馈、备份选择和明确的 Web/Desktop 能力范围已可见。" }
            }
            div { class: "settings-list",
                li { span { "版本" } small { {env!("CARGO_PKG_VERSION")} } }
                li { span { "项目" } small { "Lilt" } }
            }
        }
    }
}
