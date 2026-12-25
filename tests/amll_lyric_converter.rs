use lilt::lyrics::amll::{AmllLyricLine, convert_sollin_lyrics_to_amll};
use lilt::model::lyrics_comments::LyricData;

fn lyric_data(lyric: &str, lxlyric: Option<&str>, translated: Option<&str>) -> LyricData {
    LyricData {
        lyric: lyric.to_owned(),
        tlyric: translated.map(str::to_owned),
        rlyric: None,
        lxlyric: lxlyric.map(str::to_owned),
    }
}

#[test]
fn lx_words_have_absolute_times_and_overlapping_lines_are_clamped() {
    let data = lyric_data(
        "",
        Some("[00:01.000]<0,1700>first<1700,500>\n[00:02.000]<0,400>next"),
        None,
    );
    let lines = convert_sollin_lyrics_to_amll(Some(&data), None);

    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].start_time, 1_000.0);
    assert_eq!(lines[0].end_time, 2_000.0);
    assert_eq!(
        lines[0].words[0],
        lilt::lyrics::amll::AmllLyricWord {
            word: "first".to_owned(),
            start_time: 1_000.0,
            end_time: 2_000.0
        }
    );
    assert_eq!(lines[1].words[0].start_time, 2_000.0);
}

#[test]
fn lrc_is_fallback_and_closest_translation_uses_strict_500ms_window() {
    let data = lyric_data(
        "[00:01.00]hello\n[00:02.00]world",
        None,
        Some("[00:01.49]near\n[00:02.50]at-boundary"),
    );
    let lines = convert_sollin_lyrics_to_amll(Some(&data), None);

    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].words[0].word, "hello");
    assert_eq!(lines[0].translated_lyric, "near");
    assert_eq!(lines[1].translated_lyric, "");
}

#[test]
fn yrc_word_timing_takes_priority_over_raw_lyrics_fallback() {
    let data = lyric_data("", None, None);
    let yrc = "[1000,900](1000,400,0)hello (1400,500,0)world";
    let lines = convert_sollin_lyrics_to_amll(Some(&data), Some(yrc));

    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].start_time, 1_000.0);
    assert_eq!(lines[0].words.len(), 2);
    assert_eq!(lines[0].words[1].word, "world");
    assert_eq!(lines[0].end_time, 1_900.0);
}

#[test]
fn lrc_metadata_is_skipped_and_parenthesized_background_is_preserved() {
    let data = lyric_data("[ar:artist]\n[00:01.00](echo)", None, None);
    let lines = convert_sollin_lyrics_to_amll(Some(&data), None);

    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].words[0].word, "echo");
    assert!(lines[0].is_bg);
}

#[test]
fn no_supported_lyric_input_returns_no_lines() {
    let data = lyric_data("[ar:artist]", None, None);
    assert_eq!(
        convert_sollin_lyrics_to_amll(Some(&data), Some("not lyrics")),
        Vec::<AmllLyricLine>::new()
    );
}

#[test]
fn invalid_lx_fraction_or_word_tail_rejects_the_entire_line() {
    for invalid_lx in ["[1:02.5:03]<0,100>partial", "[00:01]<0,100>partial<bad>"] {
        let data = lyric_data("[00:02.00]fallback", Some(invalid_lx), None);
        let lines = convert_sollin_lyrics_to_amll(Some(&data), None);

        assert_eq!(lines.len(), 1, "{invalid_lx}");
        assert_eq!(lines[0].words[0].word, "fallback", "{invalid_lx}");
    }
}
