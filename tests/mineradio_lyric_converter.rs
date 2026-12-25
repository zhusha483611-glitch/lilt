use lilt::lyrics::mineradio::{MineradioLyricLine, convert_lyrics_to_mineradio};
use lilt::lyrics::parse::{LyricsLine, LyricsResult, LyricsWord};

fn lyrics(lines: Vec<LyricsLine>) -> LyricsResult {
    LyricsResult {
        tags: Default::default(),
        original: lines,
        translated: None,
        romanization: None,
        is_word_by_word: false,
    }
}

fn line(start: u64, end: u64, words: &[(&str, u64, u64)]) -> LyricsLine {
    LyricsLine {
        start,
        end,
        words: words
            .iter()
            .map(|(text, start, end)| LyricsWord {
                start: *start,
                end: *end,
                text: (*text).to_owned(),
            })
            .collect(),
    }
}

#[test]
fn conversion_joins_word_text_and_keeps_word_timing_and_utf16_character_offsets() {
    let input = lyrics(vec![line(
        1000,
        2000,
        &[("A😀", 1000, 1400), (" song", 1400, 1900)],
    )]);

    let result = convert_lyrics_to_mineradio(&input);

    assert!(result.has_karaoke);
    assert_eq!(result.timing_source, "yrc-word");
    assert_eq!(
        result.lines,
        vec![MineradioLyricLine {
            t: 1.0,
            duration: 1.0,
            text: "A😀 song".to_owned(),
            words: Some(vec![
                lilt::lyrics::mineradio::MineradioLyricWord {
                    text: "A😀".to_owned(),
                    t: 1.0,
                    d: 0.4,
                    c0: 0,
                    c1: 3
                },
                lilt::lyrics::mineradio::MineradioLyricWord {
                    text: " song".to_owned(),
                    t: 1.4,
                    d: 0.5,
                    c0: 3,
                    c1: 8
                },
            ]),
            char_count: 8,
            source: "yrc-word".to_owned(),
        }]
    );
}

#[test]
fn single_word_lines_are_lrc_and_duration_is_capped_at_the_next_line() {
    let input = lyrics(vec![
        line(1000, 5000, &[("  First   line  ", 1000, 5000)]),
        line(2000, 1000, &[("Second", 2000, 1000)]),
    ]);

    let result = convert_lyrics_to_mineradio(&input);

    assert!(!result.has_karaoke);
    assert_eq!(result.timing_source, "lrc");
    assert_eq!(result.lines[0].text, "First line");
    assert_eq!(result.lines[0].duration, 1.0);
    assert_eq!(result.lines[0].words, None);
    assert_eq!(result.lines[1].duration, 0.06);
}

#[test]
fn compacted_text_keeps_whitespace_inside_each_word_offset_range() {
    let input = lyrics(vec![line(
        1000,
        1500,
        &[(" A  ", 1000, 1200), ("  😀 ", 1200, 1500)],
    )]);

    let result = convert_lyrics_to_mineradio(&input);
    let words = result.lines[0].words.as_ref().unwrap();

    assert_eq!(result.lines[0].text, "A 😀");
    assert_eq!((words[0].c0, words[0].c1), (0, 3));
    assert_eq!((words[1].c0, words[1].c1), (3, 7));
    assert_eq!(result.lines[0].char_count, 4);
}

#[test]
fn no_lines_use_none_timing_source_and_empty_text_is_dropped() {
    let result = convert_lyrics_to_mineradio(&lyrics(vec![line(0, 0, &[(" \t\n ", 0, 0)])]));

    assert!(result.lines.is_empty());
    assert!(!result.has_karaoke);
    assert_eq!(result.timing_source, "none");
}
