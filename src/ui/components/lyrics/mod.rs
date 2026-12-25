//! Lyrics presentation and decoder handoff for the Dioxus player.
//!
//! The playback service owns provider dispatch; this module renders its
//! normalized result and keeps lyric-only failures separate from playback.
//! Encrypted payloads use the shared S2-06 decoder contract when a provider
//! supplies an encoded payload; the normalized lyric service remains the
//! ordinary source of rendered results.

use dioxus::prelude::*;

use crate::lyrics::amll::{AmllLyricLine, AmllLyricWord};
use crate::lyrics::decoder::{DecodeError, Decoder, Format};
use crate::lyrics::mineradio::convert_lyrics_to_mineradio;
use crate::lyrics::parse::{LyricsLine, LyricsResult};
use crate::lyrics::playback::{WordSungState, active_lyric_line, line_text, word_chunks};
use crate::lyrics::service::ResolvedLyrics;
use crate::lyrics::ttml::{TtmlAlignment, TtmlLine, TtmlWord};

pub mod desktop_adapter;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LyricsMode {
    Default,
    Ttml,
    Amll,
    Mineradio,
}

impl LyricsMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "标准歌词",
            Self::Ttml => "TTML 歌词",
            Self::Amll => "AMLL 歌词",
            Self::Mineradio => "Mineradio 歌词",
        }
    }

    fn class_name(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Ttml => "ttml",
            Self::Amll => "amll",
            Self::Mineradio => "mineradio",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LyricsEmptyReason {
    NoLyrics,
    DecoderUnavailable,
    DecoderFailed,
}

impl LyricsEmptyReason {
    fn message(&self) -> &'static str {
        match self {
            Self::NoLyrics => "暂无歌词",
            Self::DecoderUnavailable => "当前歌词格式暂不可用",
            Self::DecoderFailed => "歌词暂时无法解析",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LyricsPanelState {
    Loading,
    Ready(LyricsResult),
    Empty { reason: LyricsEmptyReason },
    Error { message: String },
}

impl LyricsPanelState {
    pub fn is_renderable(&self) -> bool {
        matches!(self, Self::Ready(_))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LyricsViewModel {
    pub state: LyricsPanelState,
    pub mode: LyricsMode,
    pub show_translation: bool,
    pub show_romanization: bool,
    pub raw_lyrics: Option<String>,
}

impl Default for LyricsViewModel {
    fn default() -> Self {
        Self {
            state: LyricsPanelState::Empty {
                reason: LyricsEmptyReason::NoLyrics,
            },
            mode: LyricsMode::Default,
            show_translation: true,
            show_romanization: true,
            raw_lyrics: None,
        }
    }
}

impl LyricsViewModel {
    pub fn from_service_result(
        result: crate::error::AppResult<ResolvedLyrics>,
        mode: LyricsMode,
        show_translation: bool,
        show_romanization: bool,
    ) -> Self {
        let (state, raw_lyrics) = match result {
            Ok(resolved) => {
                let raw_lyrics = resolved.raw_lrc;
                let lyrics = resolved.lyrics.or_else(|| {
                    (mode == LyricsMode::Ttml)
                        .then(|| raw_lyrics.as_deref().and_then(parse_ttml_result))
                        .flatten()
                });
                (
                    lyrics.map_or(
                        LyricsPanelState::Empty {
                            reason: LyricsEmptyReason::NoLyrics,
                        },
                        LyricsPanelState::Ready,
                    ),
                    raw_lyrics,
                )
            }
            Err(error) => (
                LyricsPanelState::Error {
                    message: error.to_string(),
                },
                None,
            ),
        };
        Self {
            state,
            mode,
            show_translation,
            show_romanization,
            raw_lyrics,
        }
    }

    pub fn from_resolved(
        resolved: ResolvedLyrics,
        mode: LyricsMode,
        show_translation: bool,
        show_romanization: bool,
    ) -> Self {
        let lyrics = resolved.lyrics.or_else(|| {
            (mode == LyricsMode::Ttml)
                .then(|| resolved.raw_lrc.as_deref().and_then(parse_ttml_result))
                .flatten()
        });
        Self {
            state: lyrics
                .map(LyricsPanelState::Ready)
                .unwrap_or(LyricsPanelState::Empty {
                    reason: LyricsEmptyReason::NoLyrics,
                }),
            mode,
            show_translation,
            show_romanization,
            raw_lyrics: resolved.raw_lrc,
        }
    }

    /// Decode one explicitly supplied platform payload. Missing capabilities
    /// and bad payloads become lyric-only empty states, never playback errors.
    pub fn from_encoded(
        decoder: Option<&dyn Decoder>,
        format: Format,
        payload: &str,
        mode: LyricsMode,
        show_translation: bool,
        show_romanization: bool,
    ) -> Self {
        let state = match decoder {
            None => LyricsPanelState::Empty {
                reason: LyricsEmptyReason::DecoderUnavailable,
            },
            Some(decoder) => match decoder.decode(format, payload) {
                Ok(result) => LyricsPanelState::Ready(result),
                Err(DecodeError::EmptyPayload) => LyricsPanelState::Empty {
                    reason: LyricsEmptyReason::NoLyrics,
                },
                Err(DecodeError::Unavailable(_)) => LyricsPanelState::Empty {
                    reason: LyricsEmptyReason::DecoderUnavailable,
                },
                Err(
                    DecodeError::InvalidPayload(_)
                    | DecodeError::UnsupportedFormat(_)
                    | DecodeError::HostFailure(_),
                ) => LyricsPanelState::Empty {
                    reason: LyricsEmptyReason::DecoderFailed,
                },
            },
        };
        Self {
            state,
            mode,
            show_translation,
            show_romanization,
            raw_lyrics: Some(payload.to_owned()),
        }
    }

    pub fn active_line(
        &self,
        current_time_seconds: f64,
    ) -> Option<crate::lyrics::playback::ActiveLyricLine> {
        let LyricsPanelState::Ready(result) = &self.state else {
            return None;
        };
        active_lyric_line(result, current_time_seconds * 1_000.0)
    }

    pub fn has_translation(&self) -> bool {
        matches!(
            &self.state,
            LyricsPanelState::Ready(result)
                if self.show_translation
                    && result.translated.as_ref().is_some_and(|lines| {
                        lines.iter().any(|line| !line_text(line).is_empty())
                    })
        )
    }

    pub fn has_romanization(&self) -> bool {
        matches!(
            &self.state,
            LyricsPanelState::Ready(result)
                if self.show_romanization
                    && result.romanization.as_ref().is_some_and(|lines| {
                        lines.iter().any(|line| !line_text(line).is_empty())
                    })
        )
    }
}

fn parse_ttml_result(raw: &str) -> Option<LyricsResult> {
    let document = crate::lyrics::ttml::parse_ttml_lyrics(raw, TtmlAlignment::Center);
    if document.lines.is_empty() {
        return None;
    }
    Some(LyricsResult {
        tags: Default::default(),
        original: document
            .lines
            .into_iter()
            .map(|line| LyricsLine {
                start: (line.start_time * 1_000.0) as u64,
                end: (line.end_time * 1_000.0) as u64,
                words: line
                    .words
                    .into_iter()
                    .map(|word| crate::lyrics::parse::LyricsWord {
                        start: (word.start_time * 1_000.0) as u64,
                        end: (word.end_time * 1_000.0) as u64,
                        text: word.text,
                    })
                    .collect(),
            })
            .collect(),
        translated: None,
        romanization: None,
        is_word_by_word: true,
    })
}

/// Shared lyric list used by each player mode.  Mode-specific controls can
/// wrap this component without duplicating timing, translation, or karaoke
/// state calculations.
#[component]
fn LyricLines(
    result: LyricsResult,
    current_time: f64,
    show_translation: bool,
    show_romanization: bool,
) -> Element {
    let active_index =
        crate::lyrics::playback::find_current_lyric_index(&result.original, current_time * 1_000.0);
    rsx! {
        div { class: "lyrics-lines", role: "list", aria_label: "歌词",
            for (index, line) in result.original.iter().enumerate() {
                {
                    let text = line_text(line);
                    let translation = show_translation
                        .then(|| result.translated.as_ref().and_then(|lines| lines.get(index)).map(line_text))
                        .flatten();
                    let romanization = show_romanization
                        .then(|| result.romanization.as_ref().and_then(|lines| lines.get(index)).map(line_text))
                        .flatten();
                    let chunks = (active_index == Some(index)).then(|| word_chunks(line, current_time * 1_000.0)).flatten();
                    let class = if active_index == Some(index) {
                        "lyrics-line active"
                    } else if active_index.is_some_and(|current| index < current) {
                        "lyrics-line played"
                    } else {
                        "lyrics-line pending"
                    };
                    rsx! {
                        div { key: "line-{index}", class: "{class}", role: "listitem",
                            span { class: "lyrics-line-text",
                                if let Some(chunks) = chunks {
                                    for chunk in chunks {
                                        span {
                                            class: match chunk.state {
                                                WordSungState::Played => "lyrics-word played",
                                                WordSungState::Active => "lyrics-word active",
                                                WordSungState::Pending => "lyrics-word pending",
                                            },
                                            aria_label: if chunk.state == WordSungState::Active {
                                                format!("歌词进度 {:.0}%", chunk.progress * 100.0)
                                            } else {
                                                String::new()
                                            },
                                            "{chunk.text}"
                                        }
                                    }
                                } else {
                                    "{text}"
                                }
                            }
                            if let Some(translation) = translation {
                                if !translation.is_empty() {
                                    span { class: "lyrics-line-translation", "{translation}" }
                                }
                            }
                            if let Some(romanization) = romanization {
                                if !romanization.is_empty() {
                                    span { class: "lyrics-line-romanization", "{romanization}" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn amll_lines(result: &LyricsResult) -> Vec<AmllLyricLine> {
    result
        .original
        .iter()
        .enumerate()
        .map(|(index, line)| AmllLyricLine {
            words: line
                .words
                .iter()
                .map(|word| AmllLyricWord {
                    word: word.text.clone(),
                    start_time: word.start as f64,
                    end_time: word.end as f64,
                })
                .collect(),
            translated_lyric: result
                .translated
                .as_ref()
                .and_then(|lines| lines.get(index))
                .map(line_text)
                .unwrap_or_default(),
            roman_lyric: result
                .romanization
                .as_ref()
                .and_then(|lines| lines.get(index))
                .map(line_text)
                .unwrap_or_default(),
            start_time: line.start as f64,
            end_time: line.end as f64,
            is_bg: false,
            is_duet: false,
        })
        .collect()
}

fn lyric_line_class(index: usize, active_index: Option<usize>) -> &'static str {
    if active_index == Some(index) {
        return "lyrics-line active";
    }
    if active_index.is_some_and(|active| active > index) {
        return "lyrics-line played";
    }
    "lyrics-line pending"
}

fn lyric_word_class(current_time: f64, start_time: f64, end_time: f64) -> &'static str {
    if current_time >= end_time {
        return "lyrics-word played";
    }
    if current_time >= start_time {
        return "lyrics-word active";
    }
    "lyrics-word pending"
}

#[component]
fn AmllLines(
    result: LyricsResult,
    current_time: f64,
    show_translation: bool,
    show_romanization: bool,
) -> Element {
    let lines = amll_lines(&result);
    let current_time_ms = current_time * 1_000.0;
    let active_index = lines
        .iter()
        .rposition(|line| line.start_time <= current_time_ms);
    rsx! {
        div { class: "lyrics-lines amll-lines", role: "list", aria_label: "歌词",
            for (index, line) in lines.iter().enumerate() {
                {
                    let class = lyric_line_class(index, active_index);
                    rsx! {
                        div { key: "amll-{index}", class: "{class}", role: "listitem",
                            span { class: "lyrics-line-text",
                                for word in &line.words {
                                    span {
                                        class: lyric_word_class(
                                            current_time_ms,
                                            word.start_time,
                                            word.end_time,
                                        ),
                                        "{word.word}"
                                    }
                                }
                            }
                            if show_translation && !line.translated_lyric.is_empty() {
                                span { class: "lyrics-line-translation", "{line.translated_lyric}" }
                            }
                            if show_romanization && !line.roman_lyric.is_empty() {
                                span { class: "lyrics-line-romanization", "{line.roman_lyric}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn TtmlLines(
    result: LyricsResult,
    raw_lyrics: Option<String>,
    current_time: f64,
    show_translation: bool,
    show_romanization: bool,
) -> Element {
    let document = raw_lyrics
        .as_deref()
        .filter(|raw| crate::lyrics::ttml::is_ttml_lyric(raw))
        .map(|raw| crate::lyrics::ttml::parse_ttml_lyrics(raw, TtmlAlignment::Center))
        .unwrap_or_default();
    if document.lines.is_empty() {
        return rsx! {
            LyricLines {
                result,
                current_time,
                show_translation,
                show_romanization,
            }
        };
    }
    let active_index = document
        .lines
        .iter()
        .rposition(|line| line.start_time <= current_time);
    rsx! {
        div { class: "lyrics-lines ttml-lines", role: "list", aria_label: "TTML 歌词",
            for (index, line) in document.lines.iter().enumerate() {
                {
                    let class = lyric_line_class(index, active_index);
                    let align = match line.alignment {
                        TtmlAlignment::Left => "left",
                        TtmlAlignment::Center => "center",
                        TtmlAlignment::Right => "right",
                    };
                    rsx! {
                        div {
                            key: "ttml-{line.id}",
                            class: "{class}",
                            role: "listitem",
                            style: "text-align: {align}",
                            TtmlLineView {
                                line: line.clone(),
                                current_time,
                                show_translation,
                                show_romanization,
                                translated: result
                                    .translated
                                    .as_ref()
                                    .and_then(|lines| lines.get(index))
                                    .map(line_text)
                                    .unwrap_or_default(),
                                romanization: result
                                    .romanization
                                    .as_ref()
                                    .and_then(|lines| lines.get(index))
                                    .map(line_text)
                                    .unwrap_or_default(),
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn TtmlLineView(
    line: TtmlLine,
    current_time: f64,
    show_translation: bool,
    show_romanization: bool,
    translated: String,
    romanization: String,
) -> Element {
    rsx! {
        span { class: "lyrics-line-text",
            for word in &line.words {
                TtmlWordView { word: word.clone(), current_time }
            }
        }
        if !line.background_text.is_empty() {
            span { class: "lyrics-line-background",
                for word in &line.background_words {
                    TtmlWordView { word: word.clone(), current_time }
                }
            }
        }
        if show_translation && !translated.is_empty() {
            span { class: "lyrics-line-translation", "{translated}" }
        }
        if show_romanization && !romanization.is_empty() {
            span { class: "lyrics-line-romanization", "{romanization}" }
        }
    }
}

#[component]
fn TtmlWordView(word: TtmlWord, current_time: f64) -> Element {
    rsx! {
        span {
            class: lyric_word_class(current_time, word.start_time, word.end_time),
            "{word.text}"
        }
    }
}

#[component]
fn MineradioLines(result: LyricsResult, current_time: f64) -> Element {
    let lines = convert_lyrics_to_mineradio(&result).lines;
    let active_index = lines.iter().rposition(|line| line.t <= current_time);
    rsx! {
        div { class: "lyrics-lines mineradio-lines", role: "list", aria_label: "歌词",
            for (index, line) in lines.iter().enumerate() {
                {
                    let class = lyric_line_class(index, active_index);
                    rsx! {
                        div { key: "mineradio-{index}", class: "{class}", role: "listitem",
                            span { class: "lyrics-line-text",
                                if let Some(words) = line.words.as_ref() {
                                    for word in words {
                                        span {
                                            class: lyric_word_class(
                                                current_time,
                                                word.t,
                                                word.t + word.d,
                                            ),
                                            "{word.text}"
                                        }
                                    }
                                } else {
                                    "{line.text}"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn PlayerBody(
    model: LyricsViewModel,
    current_time: f64,
    mode: LyricsMode,
    on_retry: EventHandler<()>,
) -> Element {
    let result = match &model.state {
        LyricsPanelState::Ready(result) => result.clone(),
        _ => return rsx! { LyricsPanel { model, current_time, on_retry } },
    };
    rsx! {
        style { {include_str!("styles.css")} }
        section { class: "lyrics-player lyrics-player-{mode.class_name()}", aria_label: mode.label(),
            header { class: "lyrics-player-header",
                h2 { "{mode.label()}" }
                if model.has_translation() { span { class: "lyrics-feature", "翻译" } }
                if model.has_romanization() { span { class: "lyrics-feature", "罗马音" } }
            }
            match mode {
                LyricsMode::Amll => rsx! {
                    AmllLines {
                        result,
                        current_time,
                        show_translation: model.show_translation,
                        show_romanization: model.show_romanization,
                    }
                },
                LyricsMode::Mineradio => rsx! {
                    MineradioLines { result, current_time }
                },
                LyricsMode::Ttml => rsx! {
                    TtmlLines {
                        result,
                        raw_lyrics: model.raw_lyrics.clone(),
                        current_time,
                        show_translation: model.show_translation,
                        show_romanization: model.show_romanization,
                    }
                },
                LyricsMode::Default => rsx! {
                    LyricLines {
                        result,
                        current_time,
                        show_translation: model.show_translation,
                        show_romanization: model.show_romanization,
                    }
                },
            }
        }
    }
}

/// Main entry point for callers that select the configured lyric mode.
#[component]
pub fn LyricsPanel(
    model: LyricsViewModel,
    current_time: f64,
    #[props(default)] on_retry: EventHandler<()>,
) -> Element {
    match &model.state {
        LyricsPanelState::Loading => rsx! {
            style { {include_str!("styles.css")} }
            section { class: "lyrics-player lyrics-loading", role: "status", aria_live: "polite",
                p { "正在加载歌词" }
            }
        },
        LyricsPanelState::Empty { reason } => rsx! {
            style { {include_str!("styles.css")} }
            section { class: "lyrics-player lyrics-empty", role: "status",
                p { "{reason.message()}" }
            }
        },
        LyricsPanelState::Error { message } => rsx! {
            style { {include_str!("styles.css")} }
            section { class: "lyrics-player lyrics-error", role: "alert",
                p { "{message}" }
                button {
                    class: "button button-secondary",
                    onclick: move |_| on_retry.call(()),
                    "重试"
                }
            }
        },
        LyricsPanelState::Ready(_) => rsx! {
            PlayerBody {
                model: model.clone(),
                current_time,
                mode: model.mode,
                on_retry,
            }
        },
    }
}

#[component]
fn ModePlayer(
    model: LyricsViewModel,
    current_time: f64,
    mode: LyricsMode,
    on_retry: EventHandler<()>,
) -> Element {
    if !model.state.is_renderable() {
        return rsx! { LyricsPanel { model, current_time, on_retry } };
    }
    rsx! { PlayerBody { model, current_time, mode, on_retry } }
}

/// Explicit mode entry points retained for route/page consumers and visual
/// parity with the legacy player family.
#[component]
pub fn DefaultLyricsPlayer(
    model: LyricsViewModel,
    current_time: f64,
    #[props(default)] on_retry: EventHandler<()>,
) -> Element {
    rsx! { ModePlayer {
        model,
        current_time,
        mode: LyricsMode::Default,
        on_retry,
    } }
}

#[component]
pub fn TtmlLyricsPlayer(
    model: LyricsViewModel,
    current_time: f64,
    #[props(default)] on_retry: EventHandler<()>,
) -> Element {
    rsx! { ModePlayer {
        model,
        current_time,
        mode: LyricsMode::Ttml,
        on_retry,
    } }
}

#[component]
pub fn AmllLyricsPlayer(
    model: LyricsViewModel,
    current_time: f64,
    #[props(default)] on_retry: EventHandler<()>,
) -> Element {
    rsx! { ModePlayer {
        model,
        current_time,
        mode: LyricsMode::Amll,
        on_retry,
    } }
}

#[component]
pub fn MineradioLyricsPlayer(
    model: LyricsViewModel,
    current_time: f64,
    #[props(default)] on_retry: EventHandler<()>,
) -> Element {
    rsx! { ModePlayer {
        model,
        current_time,
        mode: LyricsMode::Mineradio,
        on_retry,
    } }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::parse::{LyricsLine, LyricsWord};

    fn result() -> LyricsResult {
        LyricsResult {
            tags: Default::default(),
            original: vec![LyricsLine {
                start: 0,
                end: 1_000,
                words: vec![LyricsWord {
                    start: 0,
                    end: 1_000,
                    text: "hello".to_owned(),
                }],
            }],
            translated: None,
            romanization: None,
            is_word_by_word: false,
        }
    }

    #[test]
    fn missing_lyrics_is_a_non_blocking_empty_state() {
        let view = LyricsViewModel::from_resolved(
            ResolvedLyrics::default(),
            LyricsMode::Default,
            true,
            true,
        );
        assert_eq!(
            view.state,
            LyricsPanelState::Empty {
                reason: LyricsEmptyReason::NoLyrics
            }
        );
        assert!(!view.state.is_renderable());
    }

    #[test]
    fn service_results_cover_loading_success_error_and_empty() {
        let loading = LyricsViewModel {
            state: LyricsPanelState::Loading,
            ..LyricsViewModel::default()
        };
        assert_eq!(loading.state, LyricsPanelState::Loading);

        let ready = LyricsViewModel::from_service_result(
            Ok(ResolvedLyrics {
                lyrics: Some(result()),
                raw_lrc: Some("[00:00.00]hello".to_owned()),
            }),
            LyricsMode::Default,
            true,
            true,
        );
        assert!(ready.state.is_renderable());

        let empty = LyricsViewModel::from_service_result(
            Ok(ResolvedLyrics::default()),
            LyricsMode::Default,
            true,
            true,
        );
        assert_eq!(
            empty.state,
            LyricsPanelState::Empty {
                reason: LyricsEmptyReason::NoLyrics
            }
        );

        let error = LyricsViewModel::from_service_result(
            Err(crate::error::AppError::Network("offline".to_owned())),
            LyricsMode::Default,
            true,
            true,
        );
        assert_eq!(
            error.state,
            LyricsPanelState::Error {
                message: "offline".to_owned()
            }
        );

        let ttml = LyricsViewModel::from_resolved(
            ResolvedLyrics {
                lyrics: None,
                raw_lrc: Some(
                    "<tt><body><p begin=\"1s\" end=\"2s\">hello</p></body></tt>".to_owned(),
                ),
            },
            LyricsMode::Ttml,
            true,
            true,
        );
        assert!(ttml.state.is_renderable());
        assert_eq!(ttml.active_line(1.5).unwrap().text, "hello");
    }

    #[test]
    fn decoder_unavailable_and_failure_are_distinct_empty_states() {
        let unavailable = LyricsViewModel::from_encoded(
            None,
            Format::Qrc,
            "payload",
            LyricsMode::Default,
            true,
            true,
        );
        assert_eq!(
            unavailable.state,
            LyricsPanelState::Empty {
                reason: LyricsEmptyReason::DecoderUnavailable
            }
        );
        let failed = LyricsViewModel::from_encoded(
            Some(&crate::lyrics::decoder_host::WebDecoder),
            Format::Qrc,
            "not encrypted QRC",
            LyricsMode::Default,
            true,
            true,
        );
        assert_eq!(
            failed.state,
            LyricsPanelState::Empty {
                reason: LyricsEmptyReason::DecoderFailed
            }
        );
        let no_lyrics = LyricsViewModel::from_encoded(
            Some(&crate::lyrics::decoder_host::WebDecoder),
            Format::Lrc,
            "",
            LyricsMode::Default,
            true,
            true,
        );
        assert_eq!(
            no_lyrics.state,
            LyricsPanelState::Empty {
                reason: LyricsEmptyReason::NoLyrics
            }
        );

        let unsupported = LyricsViewModel::from_encoded(
            Some(&crate::lyrics::decoder_host::WebDecoder),
            Format::KugouQrc,
            "opaque payload",
            LyricsMode::Default,
            true,
            true,
        );
        assert_eq!(
            unsupported.state,
            LyricsPanelState::Empty {
                reason: LyricsEmptyReason::DecoderUnavailable
            }
        );

        let missing_native = crate::lyrics::decoder_host::NativeDecoder::missing_resource(
            "resources/qrc_decode.node",
        );
        let unavailable = LyricsViewModel::from_encoded(
            Some(&missing_native),
            Format::KugouQrc,
            "opaque payload",
            LyricsMode::Default,
            true,
            true,
        );
        assert_eq!(
            unavailable.state,
            LyricsPanelState::Empty {
                reason: LyricsEmptyReason::DecoderUnavailable
            }
        );
    }

    #[test]
    fn decoded_lyrics_expose_active_line_without_blocking_playback() {
        let view = LyricsViewModel::from_encoded(
            Some(&crate::lyrics::decoder_host::WebDecoder),
            Format::Lrc,
            "[00:00.00]hello",
            LyricsMode::Amll,
            true,
            false,
        );
        assert!(view.state.is_renderable());
        assert_eq!(view.mode, LyricsMode::Amll);
        assert_eq!(view.active_line(0.25).unwrap().text, "hello");
        assert!(!view.has_romanization());

        let qrc = LyricsViewModel::from_encoded(
            Some(&crate::lyrics::decoder_host::WebDecoder),
            Format::Qrc,
            "[00:00.00]hello",
            LyricsMode::Default,
            true,
            true,
        );
        assert!(qrc.state.is_renderable());
    }

    #[test]
    fn shared_decoder_fixtures_feed_renderable_lyric_state() {
        let decoder = crate::lyrics::decoder_host::WebDecoder;
        for (format, payload) in [
            (
                Format::Qrc,
                include_str!("../../../../tests/fixtures/lyrics_decoder/qq-qrc-hex.txt"),
            ),
            (
                Format::KugouKrc { content_type: 0 },
                include_str!("../../../../tests/fixtures/lyrics_decoder/kugou-krc-base64.txt"),
            ),
            (
                Format::Kuwo { lyricx: false },
                include_str!("../../../../tests/fixtures/lyrics_decoder/kuwo-gb18030-base64.txt"),
            ),
            (
                Format::Kuwo { lyricx: true },
                include_str!("../../../../tests/fixtures/lyrics_decoder/kuwo-lyricx-base64.txt"),
            ),
        ] {
            let view = LyricsViewModel::from_encoded(
                Some(&decoder),
                format,
                payload.trim(),
                LyricsMode::Default,
                true,
                true,
            );
            assert!(view.state.is_renderable());
        }
    }

    #[test]
    fn mode_labels_cover_the_four_renderers() {
        assert_eq!(LyricsMode::Default.label(), "标准歌词");
        assert_eq!(LyricsMode::Ttml.label(), "TTML 歌词");
        assert_eq!(LyricsMode::Amll.label(), "AMLL 歌词");
        assert_eq!(LyricsMode::Mineradio.label(), "Mineradio 歌词");
    }

    #[test]
    fn amll_and_mineradio_keep_word_timing_from_normalized_lyrics() {
        let mut normalized = result();
        normalized.original[0].words = vec![
            crate::lyrics::parse::LyricsWord {
                start: 0,
                end: 400,
                text: "hel".to_owned(),
            },
            crate::lyrics::parse::LyricsWord {
                start: 400,
                end: 1_000,
                text: "lo".to_owned(),
            },
        ];
        let amll = amll_lines(&normalized);
        assert_eq!(amll[0].words[1].start_time, 400.0);
        assert_eq!(amll[0].words[1].end_time, 1_000.0);
        assert_eq!(
            lyric_word_class(
                600.0,
                amll[0].words[1].start_time,
                amll[0].words[1].end_time
            ),
            "lyrics-word active"
        );

        let mineradio = convert_lyrics_to_mineradio(&normalized);
        let words = mineradio.lines[0].words.as_ref().unwrap();
        assert_eq!(words[1].t, 0.4);
        assert_eq!(words[1].d, 0.6);
    }

    #[test]
    fn no_lyrics_and_decoder_failure_fixtures_keep_playback_independent() {
        let no_lyrics: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/lyrics_comments/lyrics-no-content.json"
        ))
        .unwrap();
        let decoder_failure: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/lyrics_comments/decoder-failure.json"
        ))
        .unwrap();
        assert_eq!(no_lyrics["state"], "empty");
        assert_eq!(no_lyrics["reason"], "noLyrics");
        assert_eq!(decoder_failure["reason"], "decoderFailed");
        assert!(no_lyrics["playbackContinues"].as_bool().unwrap());
        assert!(decoder_failure["playbackContinues"].as_bool().unwrap());
    }
}

/// Legacy component names retained as thin entry points for migrated pages.
#[component]
pub fn LxLyricPlayer(
    model: LyricsViewModel,
    current_time: f64,
    #[props(default)] on_retry: EventHandler<()>,
) -> Element {
    rsx! { DefaultLyricsPlayer {
        model,
        current_time,
        on_retry,
    } }
}

#[component]
pub fn TtmlLyricPlayer(
    model: LyricsViewModel,
    current_time: f64,
    #[props(default)] on_retry: EventHandler<()>,
) -> Element {
    rsx! { TtmlLyricsPlayer {
        model,
        current_time,
        on_retry,
    } }
}

#[component]
pub fn AmllFullPlayer(
    model: LyricsViewModel,
    current_time: f64,
    #[props(default)] on_retry: EventHandler<()>,
) -> Element {
    rsx! { AmllLyricsPlayer {
        model,
        current_time,
        on_retry,
    } }
}

#[component]
pub fn MineradioFullPlayer(
    model: LyricsViewModel,
    current_time: f64,
    #[props(default)] on_retry: EventHandler<()>,
) -> Element {
    rsx! { MineradioLyricsPlayer {
        model,
        current_time,
        on_retry,
    } }
}
