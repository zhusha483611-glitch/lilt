//! Playback-facing lyric helpers: current-line lookup, word progress and the
//! desktop-lyrics overlay model (settings, payload and visibility/lock state).

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::lyrics::parse::{LyricsLine, LyricsResult};

/// Index of the line active at `current_time_ms` (milliseconds), or `None`
/// before the first line.  Mirrors `findCurrentLyricIndex` in `utils/format`.
pub fn find_current_lyric_index(lines: &[LyricsLine], current_time_ms: f64) -> Option<usize> {
    if lines.is_empty() || !current_time_ms.is_finite() {
        return None;
    }
    lines
        .iter()
        .rposition(|line| current_time_ms >= line.start as f64)
}

pub fn line_text(line: &LyricsLine) -> String {
    line.words
        .iter()
        .map(|word| word.text.as_str())
        .collect::<Vec<_>>()
        .join("")
}

/// Active line plus its text at the given playback time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveLyricLine {
    pub index: usize,
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
    pub translated: Option<String>,
    pub romanization: Option<String>,
}

/// Resolve the active line (with optional aligned translation/romanization)
/// for a parsed result.
pub fn active_lyric_line(result: &LyricsResult, current_time_ms: f64) -> Option<ActiveLyricLine> {
    let index = find_current_lyric_index(&result.original, current_time_ms)?;
    let line = result.original.get(index)?;
    let aligned = |secondary: &Option<Vec<LyricsLine>>| -> Option<String> {
        secondary
            .as_ref()
            .and_then(|lines| lines.get(index))
            .map(line_text)
            .filter(|text| !text.is_empty())
    };
    Some(ActiveLyricLine {
        index,
        start_ms: line.start,
        end_ms: line.end,
        text: line_text(line),
        translated: aligned(&result.translated),
        romanization: aligned(&result.romanization),
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WordSungState {
    Played,
    Active,
    Pending,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WordChunk {
    pub text: String,
    pub state: WordSungState,
    /// Progress within the active word (`0.0..=1.0`), meaningful only for
    /// `Active`.
    pub progress: f64,
}

/// Split the active line's words into played/active/pending chunks based on
/// the current time in milliseconds, matching `computeWordChunks` in
/// `src/desktopLyrics.tsx`.
pub fn word_chunks(line: &LyricsLine, current_time_ms: f64) -> Option<Vec<WordChunk>> {
    if line.words.len() <= 1 {
        return None;
    }
    let mut chunks = Vec::with_capacity(line.words.len());
    for word in &line.words {
        let start = word.start as f64;
        let end = word.end as f64;
        if current_time_ms >= end {
            chunks.push(WordChunk {
                text: word.text.clone(),
                state: WordSungState::Played,
                progress: 1.0,
            });
        } else if current_time_ms >= start {
            let span = (end - start).max(1.0);
            chunks.push(WordChunk {
                text: word.text.clone(),
                state: WordSungState::Active,
                progress: ((current_time_ms - start) / span).clamp(0.0, 1.0),
            });
        } else {
            chunks.push(WordChunk {
                text: word.text.clone(),
                state: WordSungState::Pending,
                progress: 0.0,
            });
        }
    }
    Some(chunks)
}

pub const DESKTOP_LYRICS_STORAGE_KEY: &str = "desktop-lyrics-v3-settings";

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DesktopLyricsAlign {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopLyricsSettings {
    #[serde(default = "default_font_size")]
    pub font_size: f64,
    #[serde(default = "default_opacity")]
    pub opacity: f64,
    #[serde(default = "default_background_opacity")]
    pub background_opacity: f64,
    #[serde(default = "default_unplayed_color")]
    pub unplay_color: String,
    #[serde(default = "default_played_color")]
    pub played_color: String,
    #[serde(default = "default_current_line_color")]
    pub current_line_color: String,
    #[serde(default)]
    pub lock: bool,
    #[serde(default = "default_always_on_top")]
    pub always_on_top: bool,
    #[serde(default = "default_show_translation")]
    pub show_translation: bool,
    #[serde(default = "default_align")]
    pub align: DesktopLyricsAlign,
    #[serde(default)]
    pub transparent_background: bool,
}

fn default_font_size() -> f64 {
    30.0
}
fn default_opacity() -> f64 {
    95.0
}
fn default_background_opacity() -> f64 {
    38.0
}
fn default_unplayed_color() -> String {
    "#ffffff".to_owned()
}
fn default_played_color() -> String {
    "#22c55e".to_owned()
}
fn default_current_line_color() -> String {
    "#ffffff".to_owned()
}
fn default_always_on_top() -> bool {
    true
}
fn default_show_translation() -> bool {
    true
}
fn default_align() -> DesktopLyricsAlign {
    DesktopLyricsAlign::Center
}

impl Default for DesktopLyricsSettings {
    fn default() -> Self {
        Self {
            font_size: default_font_size(),
            opacity: default_opacity(),
            background_opacity: default_background_opacity(),
            unplay_color: default_unplayed_color(),
            played_color: default_played_color(),
            current_line_color: default_current_line_color(),
            lock: false,
            always_on_top: true,
            show_translation: true,
            align: default_align(),
            transparent_background: false,
        }
    }
}

impl DesktopLyricsSettings {
    pub fn from_value(value: Option<&Value>) -> Self {
        let Some(raw) = value else {
            return Self::default();
        };
        let raw = raw.get("state").unwrap_or(raw);
        let defaults = Self::default();
        let text = |key: &str, fallback: &str| {
            raw.get(key)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .unwrap_or_else(|| fallback.to_owned())
        };
        let color = |key: &str, fallback: &str| {
            let value = text(key, fallback);
            normalize_hex_color(&value, fallback)
        };
        let align = match raw.get("align").and_then(Value::as_str) {
            Some("left") => DesktopLyricsAlign::Left,
            Some("right") => DesktopLyricsAlign::Right,
            Some("center") => DesktopLyricsAlign::Center,
            _ => defaults.align,
        };
        Self {
            font_size: raw
                .get("fontSize")
                .and_then(Value::as_f64)
                .filter(|value| value.is_finite())
                .map(|value| value.clamp(12.0, 120.0))
                .unwrap_or(defaults.font_size),
            opacity: raw
                .get("opacity")
                .and_then(Value::as_f64)
                .filter(|value| value.is_finite())
                .map(|value| value.clamp(0.0, 100.0))
                .unwrap_or(defaults.opacity),
            background_opacity: raw
                .get("backgroundOpacity")
                .and_then(Value::as_f64)
                .filter(|value| value.is_finite())
                .map(|value| value.clamp(0.0, 100.0))
                .unwrap_or(defaults.background_opacity),
            unplay_color: color("unplayColor", &defaults.unplay_color),
            played_color: color("playedColor", &defaults.played_color),
            current_line_color: color("currentLineColor", &defaults.current_line_color),
            lock: raw
                .get("lock")
                .and_then(Value::as_bool)
                .unwrap_or(defaults.lock),
            always_on_top: raw
                .get("alwaysOnTop")
                .and_then(Value::as_bool)
                .unwrap_or(defaults.always_on_top),
            show_translation: raw
                .get("showTranslation")
                .and_then(Value::as_bool)
                .unwrap_or(defaults.show_translation),
            align,
            transparent_background: raw
                .get("transparentBackground")
                .and_then(Value::as_bool)
                .unwrap_or(defaults.transparent_background),
        }
    }

    pub fn to_value(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }
}

pub fn normalize_hex_color(value: &str, fallback: &str) -> String {
    let trimmed = value.trim();
    let valid = trimmed.len() == 7
        && trimmed.starts_with('#')
        && trimmed[1..].chars().all(|ch| ch.is_ascii_hexdigit());
    if valid {
        trimmed.to_ascii_lowercase()
    } else {
        fallback.to_owned()
    }
}

/// Payload sent to the desktop lyrics window, mirroring `DesktopLyricsPayload`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopLyricsPayload {
    pub song: Option<DesktopLyricsSong>,
    pub lyric_data: Option<crate::model::lyrics_comments::LyricData>,
    pub lyrics: Option<String>,
    pub current_time: f64,
    pub is_playing: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopLyricsSong {
    pub id: String,
    pub name: String,
    pub artist: String,
    pub album: Option<String>,
    pub platform: String,
}

fn song_platform_name(platform: &crate::model::song::SongPlatform) -> &'static str {
    use crate::model::song::SongPlatform;
    match platform {
        SongPlatform::Netease => "netease",
        SongPlatform::Kuwo => "kuwo",
        SongPlatform::Qq => "qq",
        SongPlatform::Kugou => "kugou",
        SongPlatform::Migu => "migu",
        SongPlatform::Local => "local",
    }
}

impl From<&crate::model::song::Song> for DesktopLyricsSong {
    fn from(song: &crate::model::song::Song) -> Self {
        Self {
            id: song.id.clone(),
            name: song.name.clone(),
            artist: song.artist.clone(),
            album: (!song.album.is_empty()).then(|| song.album.clone()),
            platform: song_platform_name(&song.platform).to_owned(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DesktopLyricsWindowEvent {
    Toggle,
    Lock,
    Unlock,
    Show,
    Hide,
    Timing { current_time: f64, is_playing: bool },
}

/// State machine of the desktop lyrics window (transparency, lock/click-through,
/// always-on-top and visibility).  The native window adapter consumes the
/// commands produced here.
#[derive(Clone, Debug, PartialEq)]
pub struct DesktopLyricsWindowState {
    pub settings: DesktopLyricsSettings,
    pub visible: bool,
    pub locked: bool,
    pub always_on_top: bool,
    pub ignore_mouse: bool,
    pub interactive: bool,
}

impl Default for DesktopLyricsWindowState {
    fn default() -> Self {
        Self {
            settings: DesktopLyricsSettings::default(),
            visible: false,
            locked: false,
            always_on_top: true,
            ignore_mouse: false,
            interactive: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum DesktopLyricsWindowCommand {
    Show,
    Hide,
    SetAlwaysOnTop(bool),
    SetIgnoreMouse(bool),
    SetInteractive(bool),
    SetLocked(bool),
}

impl DesktopLyricsWindowState {
    pub fn new(settings: DesktopLyricsSettings) -> Self {
        Self {
            always_on_top: settings.always_on_top,
            locked: settings.lock,
            ignore_mouse: settings.lock,
            interactive: !settings.lock,
            settings,
            visible: false,
        }
    }

    pub fn apply_event(
        &self,
        event: DesktopLyricsWindowEvent,
    ) -> (Self, Vec<DesktopLyricsWindowCommand>) {
        let mut next = self.clone();
        let mut commands = Vec::new();
        match event {
            DesktopLyricsWindowEvent::Toggle => {
                if next.visible {
                    next.visible = false;
                    commands.push(DesktopLyricsWindowCommand::Hide);
                } else {
                    next.visible = true;
                    commands.push(DesktopLyricsWindowCommand::Show);
                    commands.push(DesktopLyricsWindowCommand::SetAlwaysOnTop(
                        next.always_on_top,
                    ));
                    commands.push(DesktopLyricsWindowCommand::SetIgnoreMouse(
                        next.ignore_mouse,
                    ));
                }
            }
            DesktopLyricsWindowEvent::Show => {
                next.visible = true;
                commands.push(DesktopLyricsWindowCommand::Show);
                commands.push(DesktopLyricsWindowCommand::SetAlwaysOnTop(
                    next.always_on_top,
                ));
            }
            DesktopLyricsWindowEvent::Hide => {
                next.visible = false;
                commands.push(DesktopLyricsWindowCommand::Hide);
            }
            DesktopLyricsWindowEvent::Lock => {
                if !next.locked {
                    next.locked = true;
                    next.ignore_mouse = true;
                    next.interactive = false;
                    commands.push(DesktopLyricsWindowCommand::SetLocked(true));
                    commands.push(DesktopLyricsWindowCommand::SetIgnoreMouse(true));
                    commands.push(DesktopLyricsWindowCommand::SetInteractive(false));
                }
            }
            DesktopLyricsWindowEvent::Unlock => {
                if next.locked {
                    next.locked = false;
                    next.ignore_mouse = false;
                    next.interactive = true;
                    commands.push(DesktopLyricsWindowCommand::SetLocked(false));
                    commands.push(DesktopLyricsWindowCommand::SetIgnoreMouse(false));
                    commands.push(DesktopLyricsWindowCommand::SetInteractive(true));
                }
            }
            DesktopLyricsWindowEvent::Timing { .. } => {}
        }
        (next, commands)
    }

    pub fn set_always_on_top(&mut self, enabled: bool) -> DesktopLyricsWindowCommand {
        self.always_on_top = enabled;
        self.settings.always_on_top = enabled;
        DesktopLyricsWindowCommand::SetAlwaysOnTop(enabled)
    }

    pub fn set_ignore_mouse(&mut self, ignore: bool) -> DesktopLyricsWindowCommand {
        self.ignore_mouse = ignore;
        self.interactive = !ignore;
        DesktopLyricsWindowCommand::SetIgnoreMouse(ignore)
    }

    pub fn set_settings(&mut self, settings: DesktopLyricsSettings) {
        self.always_on_top = settings.always_on_top;
        self.locked = settings.lock;
        self.ignore_mouse = settings.lock;
        self.interactive = !settings.lock;
        self.settings = settings;
    }
}

/// Combined desktop lyrics controller: settings + window state + the latest
/// payload and parsed lyrics for the active song.  The shell forwards timing
/// updates here and applies the returned commands to the native overlay.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DesktopLyricsController {
    pub window: DesktopLyricsWindowState,
    pub payload: DesktopLyricsPayload,
    pub lyrics: Option<LyricsResult>,
    pub dismissed_storage_key: String,
}

impl DesktopLyricsController {
    pub fn new(settings: DesktopLyricsSettings) -> Self {
        Self {
            window: DesktopLyricsWindowState::new(settings),
            payload: DesktopLyricsPayload::default(),
            lyrics: None,
            dismissed_storage_key: DESKTOP_LYRICS_STORAGE_KEY.to_owned(),
        }
    }

    pub fn update_settings(
        &mut self,
        settings: DesktopLyricsSettings,
    ) -> Vec<DesktopLyricsWindowCommand> {
        self.window.set_settings(settings);
        if self.window.visible {
            vec![
                DesktopLyricsWindowCommand::SetAlwaysOnTop(self.window.always_on_top),
                DesktopLyricsWindowCommand::SetIgnoreMouse(self.window.ignore_mouse),
                DesktopLyricsWindowCommand::SetInteractive(self.window.interactive),
            ]
        } else {
            Vec::new()
        }
    }

    pub fn toggle(&mut self) -> Vec<DesktopLyricsWindowCommand> {
        let (next, commands) = self.window.apply_event(DesktopLyricsWindowEvent::Toggle);
        self.window = next;
        commands
    }

    pub fn sync_timing(&mut self, current_time: f64, is_playing: bool) {
        self.payload.current_time = if current_time.is_finite() {
            current_time.max(0.0)
        } else {
            0.0
        };
        self.payload.is_playing = is_playing;
    }

    /// Replace the active song + lyric data.  Parses the lyric text once and
    /// updates the payload used by the overlay window.
    pub fn set_song(
        &mut self,
        song: Option<&crate::model::song::Song>,
        lyric_data: Option<crate::model::lyrics_comments::LyricData>,
        lyrics: Option<String>,
    ) {
        self.payload.song = song.map(DesktopLyricsSong::from);
        self.payload.lyrics = lyrics.clone();
        self.lyrics = lyric_data
            .as_ref()
            .and_then(|data| {
                let text = if !data.lyric.is_empty() {
                    data.lyric.as_str()
                } else {
                    lyrics.as_deref().unwrap_or("")
                };
                crate::lyrics::parse::parse_lrc(
                    Some(text),
                    data.tlyric.as_deref(),
                    data.rlyric.as_deref(),
                    &[],
                )
            })
            .or_else(|| {
                lyrics
                    .as_deref()
                    .and_then(|text| crate::lyrics::parse::parse_lrc(Some(text), None, None, &[]))
            });
        self.payload.lyric_data = lyric_data;
    }

    pub fn clear_song(&mut self) {
        self.payload = DesktopLyricsPayload {
            current_time: self.payload.current_time,
            is_playing: false,
            ..DesktopLyricsPayload::default()
        };
        self.lyrics = None;
    }

    /// Active line for the current payload timing.
    pub fn active_line(&self) -> Option<ActiveLyricLine> {
        let result = self.lyrics.as_ref()?;
        active_lyric_line(result, self.payload.current_time * 1000.0)
    }

    /// Current line text, translation and karaoke chunks for rendering.
    pub fn current_line(&self) -> Option<(ActiveLyricLine, Option<Vec<WordChunk>>)> {
        let result = self.lyrics.as_ref()?;
        let current_time_ms = self.payload.current_time * 1000.0;
        let index = find_current_lyric_index(&result.original, current_time_ms)?;
        let line = result.original.get(index)?;
        let active = active_lyric_line(result, current_time_ms)?;
        Some((active, word_chunks(line, current_time_ms)))
    }

    /// Whether the overlay should be visible: enabled and has a current song.
    pub fn should_show_overlay(&self) -> bool {
        self.window.visible && self.payload.song.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::parse::parse_lrc;

    #[test]
    fn current_line_lookup_finds_last_started_line() {
        let result = parse_lrc(
            Some("[00:01.00]One\n[00:05.00]Two\n[00:09.00]Three"),
            None,
            None,
            &[],
        )
        .unwrap();
        assert_eq!(find_current_lyric_index(&result.original, 500.0), None);
        assert_eq!(find_current_lyric_index(&result.original, 1_000.0), Some(0));
        assert_eq!(find_current_lyric_index(&result.original, 6_500.0), Some(1));
        assert_eq!(
            find_current_lyric_index(&result.original, 100_000.0),
            Some(2)
        );
        assert_eq!(find_current_lyric_index(&result.original, f64::NAN), None);
    }

    #[test]
    fn active_line_includes_translation_and_romanization() {
        let result = parse_lrc(Some("[00:01.00]Hello\n[00:05.00]World"), None, None, &[]).unwrap();
        let translated =
            parse_lrc(Some("[00:01.00]你好\n[00:05.00]世界"), None, None, &[]).unwrap();
        let romanization =
            parse_lrc(Some("[00:01.00]he lo\n[00:05.00]wo rld"), None, None, &[]).unwrap();
        let mut result = result;
        result.translated = Some(translated.original);
        result.romanization = Some(romanization.original);
        let active = active_lyric_line(&result, 2_000.0).unwrap();
        assert_eq!(active.index, 0);
        assert_eq!(active.text, "Hello");
        assert_eq!(active.translated.as_deref(), Some("你好"));
        assert_eq!(active.romanization.as_deref(), Some("he lo"));
        assert!(active_lyric_line(&result, 0.0).is_none());
    }

    #[test]
    fn word_chunks_track_played_active_pending() {
        let line = crate::lyrics::parse::LyricsLine {
            start: 0,
            end: 1_000,
            words: vec![
                crate::lyrics::parse::LyricsWord {
                    start: 0,
                    end: 400,
                    text: "a".to_owned(),
                },
                crate::lyrics::parse::LyricsWord {
                    start: 400,
                    end: 800,
                    text: "b".to_owned(),
                },
                crate::lyrics::parse::LyricsWord {
                    start: 800,
                    end: 1_000,
                    text: "c".to_owned(),
                },
            ],
        };
        let chunks = word_chunks(&line, 600.0).unwrap();
        assert_eq!(chunks[0].state, WordSungState::Played);
        assert_eq!(chunks[1].state, WordSungState::Active);
        assert!((chunks[1].progress - 0.5).abs() < 1e-9);
        assert_eq!(chunks[2].state, WordSungState::Pending);
        assert!(word_chunks(&line, 1_500.0).is_some());
        let single = crate::lyrics::parse::LyricsLine {
            start: 0,
            end: 1_000,
            words: vec![crate::lyrics::parse::LyricsWord {
                start: 0,
                end: 1_000,
                text: "line".to_owned(),
            }],
        };
        assert!(word_chunks(&single, 100.0).is_none());
    }

    #[test]
    fn desktop_lyrics_settings_sanitize_colors_and_ranges() {
        let defaults = DesktopLyricsSettings::default();
        assert_eq!(defaults.font_size, 30.0);
        assert_eq!(defaults.opacity, 95.0);
        assert_eq!(defaults.align, DesktopLyricsAlign::Center);
        assert!(defaults.always_on_top);
        let restored = DesktopLyricsSettings::from_value(Some(&serde_json::json!({
            "fontSize": 999,
            "opacity": -5,
            "backgroundOpacity": 500,
            "unplayColor": "red",
            "playedColor": "#ABCDEF",
            "currentLineColor": "#12345",
            "alwaysOnTop": false,
            "showTranslation": false,
            "align": "right",
            "lock": true
        })));
        assert_eq!(restored.font_size, 120.0);
        assert_eq!(restored.opacity, 0.0);
        assert_eq!(restored.background_opacity, 100.0);
        assert_eq!(restored.unplay_color, "#ffffff");
        assert_eq!(restored.played_color, "#abcdef");
        assert_eq!(restored.current_line_color, "#ffffff");
        assert!(!restored.always_on_top);
        assert!(!restored.show_translation);
        assert_eq!(restored.align, DesktopLyricsAlign::Right);
        assert!(restored.lock);
        let round_trip = DesktopLyricsSettings::from_value(Some(&restored.to_value()));
        assert_eq!(round_trip, restored);
    }

    #[test]
    fn desktop_lyrics_window_toggles_and_lock_state() {
        let mut state = DesktopLyricsWindowState::default();
        let (next, commands) = state.apply_event(DesktopLyricsWindowEvent::Toggle);
        assert!(next.visible);
        assert_eq!(commands[0], DesktopLyricsWindowCommand::Show);
        state = next;

        let (next, commands) = state.apply_event(DesktopLyricsWindowEvent::Lock);
        assert!(next.locked && next.ignore_mouse && !next.interactive);
        assert!(commands.contains(&DesktopLyricsWindowCommand::SetIgnoreMouse(true)));
        state = next;
        let (next, commands) = state.apply_event(DesktopLyricsWindowEvent::Lock);
        assert!(commands.is_empty());
        assert!(next.locked);

        let (next, commands) = state.apply_event(DesktopLyricsWindowEvent::Unlock);
        assert!(!next.locked && !next.ignore_mouse && next.interactive);
        assert!(commands.contains(&DesktopLyricsWindowCommand::SetInteractive(true)));
        let (next, commands) = state.apply_event(DesktopLyricsWindowEvent::Hide);
        assert!(!next.visible);
        assert_eq!(commands, vec![DesktopLyricsWindowCommand::Hide]);
        let (_, commands) = state.apply_event(DesktopLyricsWindowEvent::Timing {
            current_time: 1.0,
            is_playing: true,
        });
        assert!(commands.is_empty());
    }

    #[test]
    fn desktop_lyrics_payload_maps_song_metadata() {
        let song: crate::model::song::Song = serde_json::from_value(serde_json::json!({
            "id": "1", "name": "Song", "artist": "Artist", "album": "Album",
            "duration": 1.0, "platform": "qq"
        }))
        .unwrap();
        let payload = DesktopLyricsPayload {
            song: Some(DesktopLyricsSong::from(&song)),
            ..DesktopLyricsPayload::default()
        };
        let value = serde_json::to_value(&payload).unwrap();
        assert_eq!(value["song"]["platform"], "qq");
        assert_eq!(value["song"]["name"], "Song");
        let decoded: DesktopLyricsPayload = serde_json::from_value(value).unwrap();
        assert_eq!(decoded, payload);
    }
}

#[cfg(test)]
mod controller_tests {
    use super::*;
    use crate::model::lyrics_comments::LyricData;
    use crate::model::song::Song;

    fn song() -> Song {
        serde_json::from_value(serde_json::json!({
            "id": "1", "name": "Song", "artist": "Artist", "album": "Album",
            "duration": 100.0, "platform": "netease"
        }))
        .unwrap()
    }

    #[test]
    fn controller_sets_song_parses_lyrics_and_resolves_active_line() {
        let mut controller = DesktopLyricsController::new(DesktopLyricsSettings::default());
        controller.set_song(
            Some(&song()),
            Some(LyricData {
                lyric: "[00:01.00]Hello\n[00:05.00]World".to_owned(),
                tlyric: Some("[00:01.00]你好\n[00:05.00]世界".to_owned()),
                rlyric: None,
                lxlyric: None,
            }),
            None,
        );
        assert!(controller.lyrics.is_some());
        assert!(controller.active_line().is_none());
        controller.sync_timing(2.0, true);
        let active = controller.active_line().unwrap();
        assert_eq!(active.text, "Hello");
        assert_eq!(active.translated.as_deref(), Some("你好"));
        controller.sync_timing(6.0, true);
        assert_eq!(controller.active_line().unwrap().text, "World");
        assert_eq!(
            controller.payload.lyric_data.as_ref().unwrap().lyric,
            "[00:01.00]Hello\n[00:05.00]World"
        );
        controller.sync_timing(f64::NAN, false);
        assert_eq!(controller.payload.current_time, 0.0);
    }

    #[test]
    fn controller_falls_back_to_plain_lyrics_and_clears() {
        let mut controller = DesktopLyricsController::new(DesktopLyricsSettings::default());
        controller.set_song(Some(&song()), None, Some("[00:01.00]Only".to_owned()));
        controller.sync_timing(1.5, true);
        assert_eq!(controller.active_line().unwrap().text, "Only");
        controller.clear_song();
        assert!(controller.payload.song.is_none());
        assert!(controller.lyrics.is_none());
        assert!(!controller.should_show_overlay());
    }

    #[test]
    fn controller_visibility_and_settings_updates_emit_window_commands() {
        let mut controller = DesktopLyricsController::new(DesktopLyricsSettings::default());
        controller.set_song(Some(&song()), None, Some("[00:01.00]A".to_owned()));
        assert!(!controller.should_show_overlay());
        let commands = controller.toggle();
        assert!(commands.contains(&DesktopLyricsWindowCommand::Show));
        assert!(controller.should_show_overlay());
        let settings = DesktopLyricsSettings {
            always_on_top: false,
            lock: true,
            ..DesktopLyricsSettings::default()
        };
        let commands = controller.update_settings(settings);
        assert!(commands.contains(&DesktopLyricsWindowCommand::SetAlwaysOnTop(false)));
        assert!(commands.contains(&DesktopLyricsWindowCommand::SetIgnoreMouse(true)));
        assert!(controller.window.locked);
    }

    #[test]
    fn controller_current_line_returns_word_chunks_for_word_timed_lyrics() {
        let mut controller = DesktopLyricsController::new(DesktopLyricsSettings::default());
        let word_timed = crate::lyrics::parse::parse_yrc(
            Some("[0,1000](0,400,1)a(400,400,2)b(800,200,3)c"),
            None,
            None,
            None,
        );
        controller.lyrics = word_timed;
        controller.sync_timing(0.6, true);
        let (active, chunks) = controller.current_line().unwrap();
        assert_eq!(active.text, "abc");
        let chunks = chunks.unwrap();
        assert_eq!(chunks[1].state, WordSungState::Active);
    }
}
