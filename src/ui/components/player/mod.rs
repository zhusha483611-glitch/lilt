//! Playback controls rendered by the shared shell.
//!
//! The controls operate on the same [`PlaybackSession`] used by the audio host.
//! They intentionally do not resolve URLs or touch an audio element; those
//! effects are consumed by `playback-host` through the session contract.

use dioxus::prelude::*;

// DOM host modules are public so integration tests and the shell can consume
// the same typed playback bridge.
pub mod audio_element;
pub mod audio_element_bridge;
pub use audio_element::AudioElement;

use crate::model::song::AudioQuality;
use crate::model::song::Song;
use crate::playback::session::{MediaCommand, MediaMetadata, quality_to_label};
use crate::playback::source_switch::{
    SourceSwitchAlternative, SourceSwitchChoice, SourceSwitchPopoverState,
};

const QUALITY_OPTIONS: [AudioQuality; 7] = [
    AudioQuality::K128,
    AudioQuality::K320,
    AudioQuality::Flac,
    AudioQuality::Flac24Bit,
    AudioQuality::Hires,
    AudioQuality::Atmos,
    AudioQuality::Master,
];

/// User intents that the shell's playback service must resolve and dispatch.
/// Selecting a song or requesting an effect is not proof that playback began.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum PlayerAction {
    PlaySong(Song),
    MediaCommand(MediaCommand),
    Seek(f64),
    SetVolume(f64),
    ToggleMute,
    SetQuality(AudioQuality),
    SourceSwitchChoice(SourceSwitchChoice),
}

fn quality_name(quality: &AudioQuality) -> &'static str {
    match quality {
        AudioQuality::K128 => "标准 128k",
        AudioQuality::K320 => "高品质 320k",
        AudioQuality::Flac => "无损 FLAC",
        AudioQuality::Flac24Bit => "高解析 FLAC",
        AudioQuality::Hires => "Hi-Res",
        AudioQuality::Atmos => "杜比全景声",
        AudioQuality::Master => "Master",
    }
}

fn format_time(seconds: f64) -> String {
    if !seconds.is_finite() || seconds <= 0.0 {
        return "0:00".to_owned();
    }
    let total = seconds.floor() as u64;
    format!("{}:{:02}", total / 60, total % 60)
}

fn quality_feedback(preferred: &AudioQuality, actual: Option<&AudioQuality>) -> Option<String> {
    let actual = actual?;
    let actual_name = quality_name(actual);
    if actual == preferred {
        return Some(format!("当前音质：{actual_name}"));
    }
    Some(format!(
        "当前音质：{actual_name}（偏好 {}）",
        quality_name(preferred)
    ))
}

#[component]
pub fn PlayerBar(
    #[props(default)] on_action: Option<EventHandler<PlayerAction>>,
    #[props(default)] source_switch_state: Option<SourceSwitchPopoverState>,
) -> Element {
    let state = crate::ui::state::app_state();
    let snapshot = state.read().player_state.clone();
    let session = state.read().player.clone();
    let mut queue_open = use_signal(|| false);
    let now_playing = snapshot.current_song.clone();
    let switch_on_choice = move |choice| {
        if let Some(on_action) = on_action {
            on_action.call(PlayerAction::SourceSwitchChoice(choice));
        }
    };

    match now_playing {
        Some(song) => {
            let title = song.name.clone();
            let artist = song.artist.clone();
            let cover = song.cover.clone();
            rsx! {
                footer {
                    class: "player-bar",
                    role: "region",
                    aria_label: "正在播放 {title} - {artist}",
                    div { class: "player-progress-strip",
                        input {
                            type: "range",
                            min: "0",
                            max: "{snapshot.duration.max(0.0)}",
                            step: "0.1",
                            value: "{snapshot.current_time}",
                            aria_label: "播放进度",
                            disabled: snapshot.duration <= 0.0 || on_action.is_none(),
                            oninput: move |event| {
                                if let Ok(time) = event.value().parse::<f64>()
                                    && let Some(on_action) = on_action
                                {
                                    on_action.call(PlayerAction::Seek(time));
                                }
                            },
                        }
                    }
                    div { class: "player-main",
                        crate::ui::components::shared::CoverImage {
                            src: cover,
                            alt: title.clone(),
                        }
                        div { class: "player-current",
                            strong { "{title}" }
                            span { "{artist}" }
                            div { class: "player-time",
                                "{format_time(snapshot.current_time)} / {format_time(snapshot.duration)}"
                            }
                        }
                        PlayerControls {
                            state,
                            on_action,
                        }
                        button {
                            class: "button button-secondary player-queue-toggle",
                            aria_label: "播放队列",
                            aria_expanded: "{queue_open()}",
                            onclick: move |_| queue_open.toggle(),
                            "队列 ({snapshot.queue_len})"
                        }
                    }
                    if queue_open() {
                        QueuePanel { state, on_action }
                    }
                    if let Some(feedback) = quality_feedback(&session.quality, session.current_quality.as_ref()) {
                        p { class: "player-quality-feedback", role: "status", "{feedback}" }
                    }
                    if on_action.is_none() {
                        p { class: "player-service-status", role: "status", "播放与音频服务尚未连接" }
                    }
                    if let Some(notice) = state.read().notice.clone() {
                        p { class: "player-notice", role: "status", "{notice}" }
                    }
                    if let Some(error) = state.read().error.clone() {
                        p { class: "player-error", role: "alert", "{error}" }
                    }
                    if let Some(switch_state) = source_switch_state {
                        SourceSwitchPopover {
                            state: switch_state,
                            on_choice: switch_on_choice,
                            actions_available: on_action.is_some(),
                        }
                    }
                }
            }
        }
        None => rsx! {
            footer { class: "player-bar empty", role: "region", aria_label: "播放器",
                span { "未在播放" }
                button {
                    class: "button button-secondary",
                    aria_label: "打开播放队列",
                    onclick: move |_| queue_open.toggle(),
                    "播放队列"
                }
                if queue_open() { QueuePanel { state, on_action } }
                if on_action.is_none() {
                    p { class: "player-service-status", role: "status", "播放与音频服务尚未连接" }
                }
            }
        },
    }
}

#[component]
fn PlayerControls(
    state: crate::ui::state::AppStateSignal,
    on_action: Option<EventHandler<PlayerAction>>,
) -> Element {
    let mut state_for_mode = state;
    let state_for_quality = state;
    let snapshot = state.read().player_state.clone();
    let session = state.read().player.clone();
    let play_mode_label = snapshot.play_mode.clone().label();
    let volume = if snapshot.is_muted {
        0.0
    } else {
        snapshot.volume
    };

    rsx! {
        div { class: "player-controls",
            button {
                class: "button button-secondary",
                aria_label: "上一首",
                disabled: on_action.is_none(),
                onclick: move |_| {
                    if let Some(on_action) = on_action {
                        on_action.call(PlayerAction::MediaCommand(MediaCommand::Previous));
                    }
                },
                "上一首"
            }
            button {
                class: "button button-primary",
                aria_label: if snapshot.is_playing { "暂停" } else { "播放" },
                disabled: snapshot.is_loading || on_action.is_none(),
                onclick: move |_| {
                    if let Some(on_action) = on_action {
                        on_action.call(PlayerAction::MediaCommand(MediaCommand::TogglePlayPause));
                    }
                },
                if snapshot.is_loading { "加载中" } else if snapshot.is_playing { "暂停" } else { "播放" }
            }
            button {
                class: "button button-secondary",
                aria_label: "下一首",
                disabled: on_action.is_none(),
                onclick: move |_| {
                    if let Some(on_action) = on_action {
                        on_action.call(PlayerAction::MediaCommand(MediaCommand::Next));
                    }
                },
                "下一首"
            }
            button {
                class: "button button-quiet",
                aria_label: "播放模式",
                title: "{play_mode_label}",
                onclick: move |_| {
                    let mut guard = state_for_mode.write();
                    guard.player.cycle_play_mode();
                    guard.sync_player_snapshot();
                },
                "{play_mode_label}"
            }
            button {
                class: "button button-quiet",
                aria_label: if snapshot.is_muted { "取消静音" } else { "静音" },
                disabled: on_action.is_none(),
                onclick: move |_| {
                    if let Some(on_action) = on_action {
                        on_action.call(PlayerAction::ToggleMute);
                    }
                },
                if snapshot.is_muted { "取消静音" } else { "静音" }
            }
            label { class: "player-volume",
                span { "音量" }
                input {
                    type: "range",
                    min: "0",
                    max: "1",
                    step: "0.01",
                    value: "{volume}",
                    aria_label: "音量",
                    disabled: on_action.is_none(),
                    oninput: move |event| {
                        if let Ok(value) = event.value().parse::<f64>()
                            && let Some(on_action) = on_action
                        {
                            on_action.call(PlayerAction::SetVolume(value));
                        }
                    },
                }
            }
            QualityControl {
                state: state_for_quality,
                quality: session.quality,
                on_action,
            }
        }
    }
}

#[component]
fn QualityControl(
    mut state: crate::ui::state::AppStateSignal,
    quality: AudioQuality,
    on_action: Option<EventHandler<PlayerAction>>,
) -> Element {
    let mut expanded = use_signal(|| false);
    rsx! {
        div { class: "quality-control",
            button {
                class: "button button-quiet",
                aria_label: "音质偏好",
                aria_expanded: "{expanded()}",
                onclick: move |_| expanded.toggle(),
                "{quality_to_label(&quality)}"
            }
            if expanded() {
                div { class: "quality-menu", role: "menu",
                    for option in QUALITY_OPTIONS {
                        {
                            let selected = option == quality;
                            let option_label = quality_name(&option);
                            let option_for_click = option.clone();
                            rsx! {
                                button {
                                    class: if selected { "quality-option selected" } else { "quality-option" },
                                    role: "menuitemradio",
                                    aria_checked: "{selected}",
                                    onclick: move |_| {
                                        let mut guard = state.write();
                                        let changed = guard.player.set_quality(option_for_click.clone());
                                        guard.sync_player_snapshot();
                                        if changed && let Some(on_action) = on_action {
                                            on_action.call(PlayerAction::SetQuality(option_for_click.clone()));
                                        }
                                        expanded.set(false);
                                    },
                                    "{option_label}"
                                }
                            }
                        }
                    }
                    p { class: "quality-preference-note", "影响后续播放" }
                }
            }
        }
    }
}

#[component]
fn QueuePanel(
    mut state: crate::ui::state::AppStateSignal,
    on_action: Option<EventHandler<PlayerAction>>,
) -> Element {
    let snapshot = state.read().player_state.clone();
    rsx! {
        section { class: "queue-panel", aria_label: "播放队列",
            header { class: "queue-header",
                h2 { "播放队列" }
                span { "{snapshot.queue_len} 首" }
                button {
                    class: "button button-quiet",
                    aria_label: "清空播放队列",
                    onclick: move |_| {
                        let mut guard = state.write();
                        guard.player.clear_queue();
                        guard.sync_player_snapshot();
                    },
                    "清空"
                }
            }
            if snapshot.playlist.is_empty() {
                p { class: "queue-empty", "播放队列为空" }
            } else {
                ol { class: "queue-items",
                    for (index, song) in snapshot.playlist.iter().enumerate() {
                        {
                            let song_id = song.id.clone();
                            let is_current = snapshot.current_song.as_ref().is_some_and(|current| {
                                current.id == song.id && current.platform == song.platform
                            });
                            let song_for_click = song.clone();
                            rsx! {
                                li { key: "queue-{song_id}-{index}",
                                    div { class: "queue-item-row",
                                        button {
                                            class: if is_current { "queue-song current" } else { "queue-song" },
                                            aria_label: "播放 {song.name}",
                                            aria_current: if is_current { "true" } else { "false" },
                                            disabled: on_action.is_none(),
                                            onclick: move |_| {
                                                if let Some(on_action) = on_action {
                                                    on_action.call(PlayerAction::PlaySong(song_for_click.clone()));
                                                }
                                            },
                                            span { class: "song-index", "{index + 1}" }
                                            span { class: "queue-song-name", "{song.name}" }
                                            span { class: "queue-song-artist", "{song.artist}" }
                                        }
                                        button {
                                            class: "queue-remove",
                                            aria_label: "从队列移除 {song.name}",
                                            onclick: move |_| {
                                                let mut guard = state.write();
                                                guard.player.remove_from_queue(index);
                                                guard.sync_player_snapshot();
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
        }
    }
}

/// Render source-switch details from the playback resolver's state machine.
/// The choice event is injected by the caller that owns the resolver/session.
#[component]
pub fn SourceSwitchPopover(
    state: SourceSwitchPopoverState,
    #[props(default = move |_choice: SourceSwitchChoice| {})] on_choice: EventHandler<
        SourceSwitchChoice,
    >,
    #[props(default)] actions_available: bool,
) -> Element {
    if !state.open {
        return rsx! {};
    }
    let info = state.info.clone();
    let alternatives = state.alternatives.clone();
    rsx! {
        aside { class: "source-switch-popover", role: "dialog", aria_label: "临时换源",
            if let Some(info) = info {
                p { class: "source-switch-title",
                    "{info.from_platform:?} → {info.to_platform:?}"
                }
                p { "已切换到《{info.to_song_name}》" }
                p { class: "source-switch-detail", "{info.to_song_artist}" }
            }
            button {
                class: "button button-secondary",
                disabled: !actions_available,
                onclick: move |_| on_choice.call(SourceSwitchChoice::RejectAutoSwitch),
                "拒绝自动换源"
            }
            if alternatives.is_empty() {
                p { class: "source-switch-empty", "没有其他可用音源" }
            } else {
                h3 { "其他候选" }
                for alternative in alternatives {
                    {
                        let key = format!("{:?}-{}", alternative.platform, alternative.id);
                        let alternative_for_click = alternative.clone();
                        rsx! {
                            button {
                                key: "{key}",
                                class: "source-switch-option",
                                disabled: !actions_available,
                                onclick: move |_| on_choice.call(SourceSwitchChoice::Pick(alternative_for_click.clone())),
                                "{alternative.name} · {alternative.artist} ({alternative.platform:?})"
                            }
                        }
                    }
                }
            }
            button {
                class: "button button-quiet",
                disabled: !actions_available,
                onclick: move |_| on_choice.call(SourceSwitchChoice::Dismiss),
                "关闭"
            }
        }
    }
}

/// Public helper for callers that need to map a selected alternative to the
/// resolver state without duplicating the playback contract.
pub fn source_switch_alternative_key(alternative: &SourceSwitchAlternative) -> String {
    format!("{:?}:{}", alternative.platform, alternative.id)
}

/// Keep the media-session metadata contract available to host adapters.
pub fn media_session_title(song: &crate::model::song::Song) -> String {
    crate::playback::session::media_metadata_for_song(song).title
}

/// Full browser Media Session metadata, when the host supports that API.
pub fn media_session_metadata(song: &Song) -> MediaMetadata {
    crate::playback::session::media_metadata_for_song(song)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::song::{Song, SongPlatform};

    fn song(id: &str) -> Song {
        Song {
            id: id.to_owned(),
            name: id.to_owned(),
            artist: "artist".to_owned(),
            artists: None,
            album: "album".to_owned(),
            album_id: None,
            duration: 61.2,
            cover: None,
            url: None,
            lrc: None,
            platform: SongPlatform::Netease,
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
    fn format_time_uses_minute_and_second_parts() {
        assert_eq!(format_time(61.2), "1:01");
        assert_eq!(format_time(-1.0), "0:00");
    }

    #[test]
    fn quality_labels_match_session_persistence_labels() {
        assert_eq!(quality_to_label(&AudioQuality::Flac24Bit), "flac24bit");
        assert_eq!(quality_name(&AudioQuality::K320), "高品质 320k");
        assert_eq!(
            crate::playback::session::quality_from_label("master"),
            Some(AudioQuality::Master)
        );
    }

    #[test]
    fn quality_feedback_reports_the_quality_actually_served() {
        assert_eq!(
            quality_feedback(&AudioQuality::Master, Some(&AudioQuality::K320)),
            Some("当前音质：高品质 320k（偏好 Master）".to_owned())
        );
        assert_eq!(
            quality_feedback(&AudioQuality::K320, Some(&AudioQuality::K320)),
            Some("当前音质：高品质 320k".to_owned())
        );
        assert_eq!(quality_feedback(&AudioQuality::K320, None), None);
    }

    #[test]
    fn media_session_metadata_uses_all_shared_song_fields() {
        let mut current = song("title");
        current.artist = "artist name".to_owned();
        current.album = "album name".to_owned();
        current.cover = Some("https://example.test/cover.jpg".to_owned());
        assert_eq!(
            media_session_metadata(&current),
            crate::playback::session::MediaMetadata {
                title: "title".to_owned(),
                artist: "artist name".to_owned(),
                album: "album name".to_owned(),
                artwork_url: Some("https://example.test/cover.jpg".to_owned()),
            }
        );
    }

    #[test]
    fn media_session_title_comes_from_shared_song_contract() {
        assert_eq!(media_session_title(&song("title")), "title");
    }
}
