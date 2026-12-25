//! Adapter from playback lyric state to the published desktop window contract.

use dioxus::prelude::*;

use super::LyricsPanel;

use crate::desktop::lyrics::{
    DesktopLyricData, DesktopLyricsBackend, DesktopLyricsPayload, DesktopLyricsSong,
    DesktopLyricsState, LyricsBackendError, LyricsBackendStatus, LyricsWindowCommand,
};
use crate::lyrics::parse::{parse_lrc, parse_qrc, parse_yrc};
use crate::lyrics::playback::{
    DesktopLyricsController, DesktopLyricsPayload as PlaybackLyricsPayload, DesktopLyricsSettings,
    DesktopLyricsWindowCommand,
};
use crate::lyrics::service::ResolvedLyrics;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DesktopLyricsAdapterError<E> {
    Backend(E),
}

/// Bridges the pure playback controller to the Desktop/Web host contract.
pub struct DesktopLyricsAdapter<B> {
    pub controller: DesktopLyricsController,
    backend: B,
}

impl<B> DesktopLyricsAdapter<B> {
    pub fn new(controller: DesktopLyricsController, backend: B) -> Self {
        Self {
            controller,
            backend,
        }
    }

    pub fn backend(&self) -> &B {
        &self.backend
    }

    pub fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }
}

impl<B: DesktopLyricsBackend> DesktopLyricsAdapter<B> {
    pub fn status(&self) -> LyricsBackendStatus {
        self.backend.status()
    }

    pub fn desktop_state(&self) -> &DesktopLyricsState {
        self.backend.state()
    }

    fn apply_commands(
        &mut self,
        commands: impl IntoIterator<Item = DesktopLyricsWindowCommand>,
    ) -> Result<(), DesktopLyricsAdapterError<LyricsBackendError>> {
        for command in commands {
            self.backend
                .apply(map_window_command(command))
                .map_err(DesktopLyricsAdapterError::Backend)?;
        }
        Ok(())
    }

    pub fn toggle(&mut self) -> Result<(), DesktopLyricsAdapterError<LyricsBackendError>> {
        let commands = self.controller.toggle();
        self.apply_commands(commands)?;
        self.sync_payload()
    }

    pub fn apply_window_command(
        &mut self,
        command: LyricsWindowCommand,
    ) -> Result<(), DesktopLyricsAdapterError<LyricsBackendError>> {
        self.backend
            .apply(command)
            .map_err(DesktopLyricsAdapterError::Backend)
    }

    pub fn set_position(
        &mut self,
        x: f64,
        y: f64,
    ) -> Result<(), DesktopLyricsAdapterError<LyricsBackendError>> {
        self.apply_window_command(LyricsWindowCommand::SetPosition(x, y))
    }

    pub fn set_size(
        &mut self,
        width: f64,
        height: f64,
    ) -> Result<(), DesktopLyricsAdapterError<LyricsBackendError>> {
        self.apply_window_command(LyricsWindowCommand::SetSize(width, height))
    }

    pub fn apply_window_commands(
        &mut self,
        commands: Vec<DesktopLyricsWindowCommand>,
    ) -> Result<(), DesktopLyricsAdapterError<LyricsBackendError>> {
        self.apply_commands(commands)
    }

    pub fn sync_payload(&mut self) -> Result<(), DesktopLyricsAdapterError<LyricsBackendError>> {
        self.backend
            .update(to_backend_payload(&self.controller.payload))
            .map_err(DesktopLyricsAdapterError::Backend)
    }

    pub fn sync_timing(
        &mut self,
        current_time: f64,
        is_playing: bool,
    ) -> Result<(), DesktopLyricsAdapterError<LyricsBackendError>> {
        self.controller.sync_timing(current_time, is_playing);
        self.sync_payload()
    }

    pub fn update_settings(
        &mut self,
        settings: DesktopLyricsSettings,
    ) -> Result<(), DesktopLyricsAdapterError<LyricsBackendError>> {
        let commands = self.controller.update_settings(settings);
        self.apply_window_commands(commands)
    }

    pub fn set_song(
        &mut self,
        song: Option<&crate::model::song::Song>,
        lyric_data: Option<crate::model::lyrics_comments::LyricData>,
        lyrics: Option<String>,
    ) -> Result<(), DesktopLyricsAdapterError<LyricsBackendError>> {
        self.controller.set_song(song, lyric_data, lyrics);
        self.sync_payload()
    }

    pub fn clear_song(&mut self) -> Result<(), DesktopLyricsAdapterError<LyricsBackendError>> {
        self.controller.clear_song();
        self.sync_payload()
    }
}

fn map_window_command(command: DesktopLyricsWindowCommand) -> LyricsWindowCommand {
    match command {
        DesktopLyricsWindowCommand::Show => LyricsWindowCommand::SetVisible(true),
        DesktopLyricsWindowCommand::Hide => LyricsWindowCommand::SetVisible(false),
        DesktopLyricsWindowCommand::SetAlwaysOnTop(enabled) => {
            LyricsWindowCommand::SetAlwaysOnTop(enabled)
        }
        DesktopLyricsWindowCommand::SetIgnoreMouse(ignore) => {
            LyricsWindowCommand::SetIgnoreMouse(ignore)
        }
        DesktopLyricsWindowCommand::SetInteractive(interactive) => {
            LyricsWindowCommand::SetInteractive(interactive)
        }
        DesktopLyricsWindowCommand::SetLocked(locked) => LyricsWindowCommand::SetLocked(locked),
    }
}

fn to_backend_payload(payload: &PlaybackLyricsPayload) -> DesktopLyricsPayload {
    DesktopLyricsPayload {
        song: payload.song.as_ref().map(|song| DesktopLyricsSong {
            id: song.id.clone(),
            name: song.name.clone(),
            artist: song.artist.clone(),
            album: song.album.clone(),
            platform: song.platform.clone(),
        }),
        lyric_data: payload.lyric_data.as_ref().map(|data| DesktopLyricData {
            lyric: data.lyric.clone(),
            tlyric: data.tlyric.clone(),
            rlyric: data.rlyric.clone(),
            lxlyric: data.lxlyric.clone(),
        }),
        lyrics: payload.lyrics.clone(),
        current_time: payload.current_time,
        is_playing: payload.is_playing,
    }
}

fn desktop_payload_view_model(payload: &DesktopLyricsPayload) -> super::LyricsViewModel {
    let lyric_data = payload.lyric_data.as_ref();
    let raw_lyrics = lyric_data
        .map(|data| data.lyric.as_str())
        .filter(|lyrics| !lyrics.trim().is_empty())
        .or(payload.lyrics.as_deref());
    let lyrics = raw_lyrics.and_then(|raw| {
        let translated = lyric_data.and_then(|data| data.tlyric.as_deref());
        let romanization = lyric_data.and_then(|data| data.rlyric.as_deref());
        if raw.lines().any(|line| {
            line.trim_start()
                .strip_prefix('[')
                .is_some_and(|line| line.contains(','))
        }) {
            parse_yrc(Some(raw), None, translated, romanization)
                .or_else(|| Some(parse_qrc(raw, translated, romanization, &[])))
        } else {
            parse_lrc(Some(raw), translated, romanization, &[])
        }
    });
    super::LyricsViewModel::from_resolved(
        ResolvedLyrics {
            lyrics,
            raw_lrc: payload.lyrics.clone(),
        },
        super::LyricsMode::Default,
        true,
        true,
    )
}

const DESKTOP_LYRICS_EVENT_LISTENER: &str = r#"
if (window.__sollinDesktopLyricsPayload) dioxus.send(window.__sollinDesktopLyricsPayload);
window.addEventListener('sollin-desktop-lyrics-state', event => dioxus.send(event.detail));
await new Promise(() => {});
"#;

/// Child-window view receiving payloads emitted by `NativeLyricsBackend`.
#[component]
pub fn DesktopLyricsWindow() -> Element {
    let payload = use_signal(DesktopLyricsPayload::default);
    use_effect(move || {
        let mut payload = payload;
        spawn(async move {
            let mut events = document::eval(DESKTOP_LYRICS_EVENT_LISTENER);
            loop {
                let Ok(next) = events.recv::<DesktopLyricsPayload>().await else {
                    return;
                };
                payload.set(next);
            }
        });
    });

    let payload = payload();
    let model = desktop_payload_view_model(&payload);
    let title = payload
        .song
        .as_ref()
        .map(|song| format!("{} — {}", song.name, song.artist))
        .unwrap_or_else(|| "暂无歌曲".to_owned());
    rsx! {
        style { {include_str!("styles.css")} }
        section { class: "desktop-lyrics-window", aria_label: "桌面歌词",
            header { class: "desktop-lyrics-window-header", "{title}" }
            LyricsPanel { model, current_time: payload.current_time }
        }
    }
}

/// Status/control surface for pages that expose the desktop lyrics toggle.
/// Actual commands are sent by the owner of [`DesktopLyricsAdapter`].
#[component]
pub fn DesktopLyricsStatus(controller: DesktopLyricsController) -> Element {
    let label = if controller.should_show_overlay() {
        "桌面歌词已显示"
    } else if controller.window.visible {
        "桌面歌词等待歌曲"
    } else {
        "桌面歌词已隐藏"
    };
    let lock_label = if controller.window.locked {
        "已锁定（鼠标穿透）"
    } else {
        "可交互"
    };
    rsx! {
        section { class: "desktop-lyrics-status", aria_label: "桌面歌词状态",
            strong { "{label}" }
            span { "{lock_label}" }
            if controller.window.always_on_top {
                span { "置顶" }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::lyrics::{LyricsBackendError, LyricsWindowCommand};
    use crate::lyrics::playback::DesktopLyricsWindowState;

    #[derive(Default)]
    struct RecordingBackend {
        commands: Vec<LyricsWindowCommand>,
        payloads: Vec<DesktopLyricsPayload>,
        state: DesktopLyricsState,
        fail: bool,
    }

    impl DesktopLyricsBackend for RecordingBackend {
        fn status(&self) -> LyricsBackendStatus {
            LyricsBackendStatus::Available
        }

        fn state(&self) -> &DesktopLyricsState {
            &self.state
        }

        fn apply(&mut self, command: LyricsWindowCommand) -> Result<(), LyricsBackendError> {
            if self.fail {
                return Err(LyricsBackendError::Native("backend unavailable".to_owned()));
            }
            self.commands.push(command);
            Ok(())
        }

        fn update(&mut self, payload: DesktopLyricsPayload) -> Result<(), LyricsBackendError> {
            if self.fail {
                return Err(LyricsBackendError::Native("backend unavailable".to_owned()));
            }
            self.payloads.push(payload);
            Ok(())
        }
    }

    #[test]
    fn toggle_maps_window_commands_and_syncs_payload() {
        let controller = DesktopLyricsController::default();
        let mut adapter = DesktopLyricsAdapter::new(controller, RecordingBackend::default());
        adapter.toggle().unwrap();
        assert!(
            adapter
                .backend()
                .commands
                .contains(&LyricsWindowCommand::SetVisible(true))
        );
        assert_eq!(adapter.backend().payloads.len(), 1);
        assert!(!adapter.backend().payloads[0].is_playing);
        assert!(adapter.controller.window.visible);
    }

    #[test]
    fn settings_map_lock_and_always_on_top_to_desktop_contract() {
        let window = DesktopLyricsWindowState {
            always_on_top: false,
            ..DesktopLyricsWindowState::default()
        };
        let controller = DesktopLyricsController {
            window,
            ..DesktopLyricsController::default()
        };
        let mut adapter = DesktopLyricsAdapter::new(controller, RecordingBackend::default());
        adapter
            .update_settings(DesktopLyricsSettings {
                lock: true,
                always_on_top: true,
                ..DesktopLyricsSettings::default()
            })
            .unwrap();
        assert!(adapter.backend().commands.is_empty());
        adapter.toggle().unwrap();
        assert!(
            adapter
                .backend()
                .commands
                .contains(&LyricsWindowCommand::SetIgnoreMouse(true))
        );
        assert!(
            adapter
                .backend()
                .commands
                .contains(&LyricsWindowCommand::SetAlwaysOnTop(true))
        );
    }

    #[test]
    fn lyric_payload_fields_reach_the_desktop_contract() {
        let song: crate::model::song::Song = serde_json::from_value(serde_json::json!({
            "id": "song-1", "name": "Song", "artist": "Artist", "album": "Album",
            "duration": 120.0, "platform": "qq"
        }))
        .unwrap();
        let data: crate::model::lyrics_comments::LyricData =
            serde_json::from_value(serde_json::json!({
                "lyric": "[00:01.00]hello", "tlyric": "[00:01.00]你好",
                "rlyric": "[00:01.00]ni hao"
            }))
            .unwrap();
        let mut adapter = DesktopLyricsAdapter::new(
            DesktopLyricsController::default(),
            RecordingBackend::default(),
        );
        adapter
            .set_song(Some(&song), Some(data), Some("[00:01.00]hello".to_owned()))
            .unwrap();
        adapter.sync_timing(1.25, true).unwrap();

        let payload = adapter.backend().payloads.last().unwrap();
        assert_eq!(payload.song.as_ref().unwrap().name, "Song");
        assert_eq!(
            payload.lyric_data.as_ref().unwrap().tlyric.as_deref(),
            Some("[00:01.00]你好")
        );
        assert_eq!(payload.current_time, 1.25);
        assert!(payload.is_playing);
    }

    #[test]
    fn position_and_size_controls_use_the_host_contract() {
        let mut adapter = DesktopLyricsAdapter::new(
            DesktopLyricsController::default(),
            RecordingBackend::default(),
        );
        adapter.set_position(40.0, 80.0).unwrap();
        adapter.set_size(760.0, 220.0).unwrap();
        assert_eq!(
            adapter.backend().commands,
            vec![
                LyricsWindowCommand::SetPosition(40.0, 80.0),
                LyricsWindowCommand::SetSize(760.0, 220.0),
            ]
        );
    }

    #[test]
    fn backend_failure_is_returned_without_claiming_success() {
        let backend = RecordingBackend {
            fail: true,
            ..RecordingBackend::default()
        };
        let mut adapter = DesktopLyricsAdapter::new(DesktopLyricsController::default(), backend);
        assert_eq!(
            adapter.sync_timing(1.0, true),
            Err(DesktopLyricsAdapterError::Backend(
                LyricsBackendError::Native("backend unavailable".to_owned())
            ))
        );
        assert!(adapter.controller.payload.is_playing);
        assert!(adapter.backend().payloads.is_empty());
    }

    #[test]
    fn child_view_model_consumes_desktop_payload_fixture() {
        let payload: DesktopLyricsPayload = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/lyrics_comments/desktop-payload.json"
        ))
        .unwrap();
        let model = desktop_payload_view_model(&payload);
        assert!(model.state.is_renderable());
        assert_eq!(
            model.active_line(payload.current_time).unwrap().text,
            "hello"
        );
        assert_eq!(
            model
                .active_line(payload.current_time)
                .unwrap()
                .translated
                .as_deref(),
            Some("你好")
        );
    }
}
