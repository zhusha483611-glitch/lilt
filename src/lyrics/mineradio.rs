use super::parse::LyricsResult;

#[derive(Clone, Debug, PartialEq)]
pub struct MineradioLyricWord {
    pub text: String,
    pub t: f64,
    pub d: f64,
    pub c0: usize,
    pub c1: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MineradioLyricLine {
    pub t: f64,
    pub duration: f64,
    pub text: String,
    pub words: Option<Vec<MineradioLyricWord>>,
    pub char_count: usize,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MineradioLyricsResult {
    pub lines: Vec<MineradioLyricLine>,
    pub has_karaoke: bool,
    pub timing_source: String,
}

pub fn convert_lyrics_to_mineradio(lyrics: &LyricsResult) -> MineradioLyricsResult {
    let mut lines = Vec::new();
    let mut karaoke_lines = 0;

    for line in &lyrics.original {
        let mut text = String::new();
        let mut words = Vec::new();

        for word in &line.words {
            if word.text.is_empty() {
                continue;
            }

            let c0 = utf16_len(&text);
            text.push_str(&word.text);
            words.push(MineradioLyricWord {
                text: word.text.clone(),
                t: word.start as f64 / 1000.0,
                d: ((word.end as f64 - word.start as f64) / 1000.0).max(0.06),
                c0,
                c1: utf16_len(&text),
            });
        }

        let trimmed = collapse_and_trim_whitespace(&text);
        if trimmed.is_empty() {
            continue;
        }

        let is_word_timed = words.len() > 1;
        if is_word_timed {
            karaoke_lines += 1;
        }

        let start_seconds = line.start as f64 / 1000.0;
        let duration_seconds = ((line.end as f64 - line.start as f64) / 1000.0).max(0.06);

        if is_word_timed && utf16_len(&trimmed) != utf16_len(&text) {
            let mut cursor = 0;
            for word in &mut words {
                word.c0 = cursor;
                cursor += utf16_len(&collapse_whitespace(&word.text));
                word.c1 = cursor;
            }
        }

        lines.push(MineradioLyricLine {
            t: start_seconds,
            duration: duration_seconds,
            text: trimmed.clone(),
            words: is_word_timed.then_some(words),
            char_count: utf16_len(&trimmed).max(1),
            source: if is_word_timed { "yrc-word" } else { "lrc" }.to_owned(),
        });
    }

    lines.sort_by(|left, right| left.t.total_cmp(&right.t));

    for index in 0..lines.len().saturating_sub(1) {
        let gap = (lines[index + 1].t - lines[index].t).max(0.06);
        lines[index].duration = lines[index].duration.min(gap);
    }

    let has_karaoke = karaoke_lines > 0 && karaoke_lines * 10 >= lines.len() * 3;
    let timing_source = if has_karaoke {
        "yrc-word"
    } else if lines.is_empty() {
        "none"
    } else {
        "lrc"
    };

    MineradioLyricsResult {
        lines,
        has_karaoke,
        timing_source: timing_source.to_owned(),
    }
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

fn collapse_and_trim_whitespace(text: &str) -> String {
    collapse_whitespace(text).trim_matches(' ').to_owned()
}

fn collapse_whitespace(text: &str) -> String {
    let mut collapsed = String::new();
    let mut pending_space = false;

    for character in text.chars() {
        if is_javascript_whitespace(character) {
            pending_space = true;
            continue;
        }

        if pending_space {
            collapsed.push(' ');
            pending_space = false;
        }
        collapsed.push(character);
    }

    if pending_space {
        collapsed.push(' ');
    }
    collapsed
}

fn is_javascript_whitespace(character: char) -> bool {
    matches!(
        character,
        '\u{0009}'
            | '\u{000a}'
            | '\u{000b}'
            | '\u{000c}'
            | '\u{000d}'
            | '\u{0020}'
            | '\u{00a0}'
            | '\u{1680}'
            | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}
