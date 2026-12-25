//! Audio output device selection state machine.
//!
//! The WebView/browser owns `enumerateDevices` / `setSinkId`.  This module owns
//! the rules the old `playerStore` implemented around them: the previous device
//! must be kept when the switch fails, a failed switch must not pretend to
//! succeed, and a missing sink API must be reported explicitly.

use std::fmt::{Display, Formatter};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AudioOutputDevice {
    pub device_id: String,
    pub label: String,
    pub kind: String,
}

impl AudioOutputDevice {
    pub fn new(
        device_id: impl Into<String>,
        label: impl Into<String>,
        kind: impl Into<String>,
    ) -> Self {
        Self {
            device_id: device_id.into(),
            label: label.into(),
            kind: kind.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OutputDeviceErrorKind {
    Unavailable,
    Unsupported,
    DeviceNotFound,
    NotAllowed,
    Interrupted,
    PlaybackFailed,
    Unknown,
}

impl OutputDeviceErrorKind {
    pub fn from_error_name(name: &str) -> Self {
        match name {
            "NotFoundError" => Self::DeviceNotFound,
            "NotSupportedError" => Self::Unsupported,
            "SecurityError" | "NotAllowedError" => Self::NotAllowed,
            "AbortError" => Self::Interrupted,
            _ => Self::Unknown,
        }
    }

    pub fn message(self) -> &'static str {
        match self {
            Self::Unavailable => "播放器尚未初始化，暂时无法切换音频设备",
            Self::Unsupported => "当前音频链路不支持切换输出设备",
            Self::DeviceNotFound => "所选音频设备已不可用，请刷新列表后重试",
            Self::NotAllowed => "当前系统或浏览器未允许切换音频设备",
            Self::Interrupted => "设备切换被中断，请先关闭高级音效或暂停播放后重试",
            Self::PlaybackFailed => "切换音频设备失败，请稍后重试",
            Self::Unknown => "切换音频设备失败，请稍后重试",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OutputDeviceSwitchResult {
    pub success: bool,
    pub device_id: String,
    pub message: Option<String>,
}

impl OutputDeviceSwitchResult {
    fn success(device_id: impl Into<String>) -> Self {
        Self {
            success: true,
            device_id: device_id.into(),
            message: None,
        }
    }

    fn failure(device_id: impl Into<String>, kind: OutputDeviceErrorKind) -> Self {
        Self {
            success: false,
            device_id: device_id.into(),
            message: Some(kind.message().to_owned()),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TestToneResult {
    pub success: bool,
    pub reason: Option<OutputDeviceErrorKind>,
    pub message: Option<String>,
}

impl TestToneResult {
    pub fn success() -> Self {
        Self {
            success: true,
            reason: None,
            message: None,
        }
    }

    pub fn failure(kind: OutputDeviceErrorKind, message: impl Into<String>) -> Self {
        Self {
            success: false,
            reason: Some(kind),
            message: Some(message.into()),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OutputDeviceState {
    pub current_device_id: String,
    pub available_devices: Vec<AudioOutputDevice>,
    pub is_switching: bool,
    pub can_switch: bool,
    pub playing: bool,
}

impl Default for OutputDeviceState {
    fn default() -> Self {
        Self {
            current_device_id: "default".to_owned(),
            available_devices: Vec::new(),
            is_switching: false,
            can_switch: true,
            playing: false,
        }
    }
}

/// Host boundary for changing the sink / playing a test tone.
///
/// `set_sink_id` must return the DOMException-style name (`"NotFoundError"`,
/// `"NotSupportedError"`, `"AbortError"`, `"NotAllowedError"`) when the WebView
/// rejects the change.
pub trait AudioOutputHost {
    fn supports_sink_id(&self) -> bool;
    fn set_sink_id(&mut self, device_id: &str) -> Result<(), String>;
    fn play_test_tone(&mut self, device_id: &str) -> Result<(), String>;
}

#[derive(Clone, Debug, Default)]
pub struct OutputDeviceManager {
    state: OutputDeviceState,
}

impl OutputDeviceManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn state(&self) -> &OutputDeviceState {
        &self.state
    }

    pub fn set_can_switch(&mut self, can_switch: bool) {
        self.state.can_switch = can_switch;
    }

    pub fn set_playing(&mut self, playing: bool) {
        self.state.playing = playing;
    }

    pub fn set_devices(&mut self, devices: Vec<AudioOutputDevice>) {
        let mut normalized = Vec::new();
        if !devices.iter().any(|device| device.device_id == "default") {
            normalized.push(AudioOutputDevice::new(
                "default",
                "系统默认输出",
                "audiooutput",
            ));
        }
        normalized.extend(devices);
        self.state.available_devices = normalized;
    }

    pub fn devices(&self) -> &[AudioOutputDevice] {
        &self.state.available_devices
    }

    /// Apply a device switch.  A failed switch preserves the previous device
    /// id and reports the concrete DOM error name to the caller.
    pub fn switch_device(
        &mut self,
        host: &mut dyn AudioOutputHost,
        device_id: &str,
    ) -> OutputDeviceSwitchResult {
        let target = if device_id.trim().is_empty() {
            "default".to_owned()
        } else {
            device_id.trim().to_owned()
        };
        if !self.state.can_switch {
            return OutputDeviceSwitchResult::failure(target, OutputDeviceErrorKind::Unavailable);
        }
        if self.state.current_device_id == target {
            return OutputDeviceSwitchResult::success(target);
        }
        if self.state.is_switching {
            return OutputDeviceSwitchResult {
                success: false,
                device_id: self.state.current_device_id.clone(),
                message: Some("正在切换音频设备，请稍后再试".to_owned()),
            };
        }
        if !host.supports_sink_id() {
            return OutputDeviceSwitchResult::failure(target, OutputDeviceErrorKind::Unsupported);
        }

        self.state.is_switching = true;
        let outcome = host.set_sink_id(&target);
        self.state.is_switching = false;
        match outcome {
            Ok(()) => {
                self.state.current_device_id = target.clone();
                OutputDeviceSwitchResult::success(target)
            }
            Err(error_name) => {
                let kind = OutputDeviceErrorKind::from_error_name(&error_name);
                OutputDeviceSwitchResult::failure(self.state.current_device_id.clone(), kind)
            }
        }
    }

    /// Play a test tone on a device without changing the active device.
    pub fn test_tone(&mut self, host: &mut dyn AudioOutputHost, device_id: &str) -> TestToneResult {
        let target = if device_id.trim().is_empty() {
            "default".to_owned()
        } else {
            device_id.trim().to_owned()
        };
        if target != "default" && !host.supports_sink_id() {
            return TestToneResult::failure(
                OutputDeviceErrorKind::Unsupported,
                "当前环境不支持切换音频输出设备",
            );
        }
        if target != "default"
            && !self.state.available_devices.is_empty()
            && !self
                .state
                .available_devices
                .iter()
                .any(|device| device.device_id == target)
        {
            return TestToneResult::failure(
                OutputDeviceErrorKind::DeviceNotFound,
                "所选音频设备已不可用",
            );
        }
        match host.play_test_tone(&target) {
            Ok(()) => TestToneResult::success(),
            Err(error_name) => {
                let kind = OutputDeviceErrorKind::from_error_name(&error_name);
                let kind = if kind == OutputDeviceErrorKind::Unknown {
                    OutputDeviceErrorKind::PlaybackFailed
                } else {
                    kind
                };
                TestToneResult::failure(kind, kind.message())
            }
        }
    }

    /// Pause playback before a switch when a song is currently playing, so the
    /// sink change does not interrupt audio mid-stream.
    pub fn should_pause_before_switch(&self) -> bool {
        self.state.playing
    }
}

impl Display for OutputDeviceSwitchResult {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match &self.message {
            Some(message) => formatter.write_str(message),
            None => formatter.write_str("ok"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct FixtureHost {
        sink_supported: bool,
        next_error: Option<String>,
        calls: Vec<String>,
    }

    impl AudioOutputHost for FixtureHost {
        fn supports_sink_id(&self) -> bool {
            self.sink_supported
        }

        fn set_sink_id(&mut self, device_id: &str) -> Result<(), String> {
            self.calls.push(format!("set:{device_id}"));
            match self.next_error.take() {
                Some(error) => Err(error),
                None => Ok(()),
            }
        }

        fn play_test_tone(&mut self, device_id: &str) -> Result<(), String> {
            self.calls.push(format!("tone:{device_id}"));
            match self.next_error.take() {
                Some(error) => Err(error),
                None => Ok(()),
            }
        }
    }

    #[test]
    fn switching_to_the_same_device_is_a_noop_success() {
        let mut manager = OutputDeviceManager::new();
        let mut host = FixtureHost {
            sink_supported: true,
            ..FixtureHost::default()
        };
        let result = manager.switch_device(&mut host, "default");
        assert!(result.success);
        assert!(host.calls.is_empty());
    }

    #[test]
    fn successful_switch_updates_the_device_without_resuming_paused_playback() {
        let mut manager = OutputDeviceManager::new();
        let mut host = FixtureHost {
            sink_supported: true,
            ..FixtureHost::default()
        };
        let result = manager.switch_device(&mut host, "speaker-2");
        assert!(result.success);
        assert_eq!(manager.state().current_device_id, "speaker-2");
        assert!(!manager.state().playing);
        assert!(!manager.should_pause_before_switch());
    }

    #[test]
    fn successful_switch_preserves_playing_state() {
        let mut manager = OutputDeviceManager::new();
        manager.set_playing(true);
        let mut host = FixtureHost {
            sink_supported: true,
            ..FixtureHost::default()
        };

        let result = manager.switch_device(&mut host, "speaker-2");

        assert!(result.success);
        assert!(manager.state().playing);
        assert!(manager.should_pause_before_switch());
    }

    #[test]
    fn failed_switch_preserves_the_previous_device_and_maps_the_error() {
        let mut manager = OutputDeviceManager::new();
        let mut host = FixtureHost {
            sink_supported: true,
            next_error: Some("NotFoundError".to_owned()),
            ..FixtureHost::default()
        };
        let result = manager.switch_device(&mut host, "missing");
        assert!(!result.success);
        assert_eq!(manager.state().current_device_id, "default");
        assert_eq!(
            result.message.as_deref(),
            Some("所选音频设备已不可用，请刷新列表后重试")
        );
        assert!(!manager.state().is_switching);
    }

    #[test]
    fn unsupported_sink_api_is_reported_without_calling_the_host() {
        let mut manager = OutputDeviceManager::new();
        let mut host = FixtureHost::default();
        let result = manager.switch_device(&mut host, "speaker-2");
        assert!(!result.success);
        assert_eq!(
            result.message.as_deref(),
            Some("当前音频链路不支持切换输出设备")
        );
        assert!(host.calls.is_empty());
    }

    #[test]
    fn test_tone_reports_missing_device_and_unsupported_sink() {
        let mut manager = OutputDeviceManager::new();
        manager.set_devices(vec![AudioOutputDevice::new(
            "render",
            "Render",
            "audiooutput",
        )]);
        let mut host = FixtureHost {
            sink_supported: false,
            ..FixtureHost::default()
        };
        let result = manager.test_tone(&mut host, "render");
        assert!(!result.success);
        assert_eq!(result.reason, Some(OutputDeviceErrorKind::Unsupported));

        let mut host = FixtureHost {
            sink_supported: true,
            ..FixtureHost::default()
        };
        let result = manager.test_tone(&mut host, "gone");
        assert!(!result.success);
        assert_eq!(result.reason, Some(OutputDeviceErrorKind::DeviceNotFound));

        let result = manager.test_tone(&mut host, "render");
        assert!(result.success);
        assert_eq!(host.calls, ["tone:render"]);
    }
}
