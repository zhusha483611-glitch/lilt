use lilt::lyrics::parse::{parse_krc, parse_lrc, parse_qrc, parse_yrc};

#[test]
fn multiple_timestamps_expand_and_sort_plain_lines() {
    let result = parse_lrc(
        Some("[00:03.2]later\n[ar:Artist]\n[00:01.25][00:02.500]first"),
        None,
        None,
        &[],
    )
    .unwrap();

    assert_eq!(result.tags, [("ar".to_owned(), "Artist".to_owned())].into());
    assert_eq!(result.original.len(), 3);
    assert_eq!(result.original[0].start, 1_250);
    assert_eq!(result.original[0].end, 2_500);
    assert_eq!(result.original[0].words[0].text, "first");
    assert_eq!(result.original[1].start, 2_500);
    assert_eq!(result.original[1].end, 3_200);
    assert_eq!(result.original[2].start, 3_200);
    assert_eq!(result.original[2].end, 6_200);
}

#[test]
fn empty_timed_lines_define_previous_end_but_are_not_emitted() {
    let result = parse_lrc(
        Some("[00:01]line\n[00:02]   \n[00:03]next"),
        None,
        None,
        &[],
    )
    .unwrap();

    assert_eq!(result.original.len(), 2);
    assert_eq!(result.original[0].start, 1_000);
    assert_eq!(result.original[0].end, 2_000);
    assert_eq!(result.original[1].start, 3_000);
    assert_eq!(result.original[1].end, 6_000);
}

#[test]
fn metadata_tags_from_lrc_override_supplied_tags() {
    let result = parse_lrc(
        Some(" [ar:New artist] \n[ti: Song ]\n[00:01]line"),
        None,
        None,
        &[("ar".to_owned(), "Old artist".to_owned())],
    )
    .unwrap();

    assert_eq!(result.tags["ar"], "New artist");
    assert_eq!(result.tags["ti"], " Song ");
}

#[test]
fn translations_align_by_original_start_window() {
    let result = parse_lrc(
        Some("[00:01]one\n[00:03]three"),
        Some("[00:00]early\n[00:01]uno\n[00:02]inside\n[00:03]tres\n[00:04]late"),
        Some("[00:01]yi\n[00:03]san"),
        &[],
    )
    .unwrap();

    let translated = result.translated.unwrap();
    assert_eq!(translated.len(), 2);
    assert_eq!(translated[0].words[0].text, "uno");
    assert_eq!(translated[1].words[0].text, "tres");
    assert_eq!(result.romanization.unwrap()[1].words[0].text, "san");
    assert!(!result.is_word_by_word);
}

#[test]
fn absent_or_unparseable_original_returns_none() {
    assert!(parse_lrc(None, None, None, &[]).is_none());
    assert!(parse_lrc(Some("[ar:artist]"), None, None, &[]).is_none());
}

#[test]
fn timestamp_can_follow_an_unrelated_bracketed_prefix() {
    let result = parse_lrc(Some("[note [00:02.1]text"), None, None, &[]).unwrap();

    assert_eq!(result.original[0].start, 2_100);
    assert_eq!(result.original[0].words[0].text, "text");
}

#[test]
fn krc_parses_relative_word_offsets_and_line_metadata() {
    let result = parse_krc("[ar:Artist]\n[100,500]<0,200,0>Hi<200,300,0>!");

    assert_eq!(result.tags["ar"], "Artist");
    assert_eq!(result.original[0].start, 100);
    assert_eq!(result.original[0].end, 600);
    assert_eq!(result.original[0].words[0].start, 100);
    assert_eq!(result.original[0].words[0].end, 300);
    assert_eq!(result.original[0].words[1].start, 300);
    assert_eq!(result.original[0].words[1].end, 600);
    assert!(result.is_word_by_word);
}

#[test]
fn krc_language_metadata_aligns_translation_and_skips_empty_romanization_lines() {
    let language = "eyJjb250ZW50IjpbeyJ0eXBlIjoxLCJseXJpY0NvbnRlbnQiOltbInRyYW5zbGF0ZWQiXV19LHsidHlwZSI6MCwibHlyaWNDb250ZW50IjpbWyJyb21hamkiLCJsaW5lIl1dfV19";
    let result = parse_krc(&format!(
        "[language:{language}]\n[100,500]first\n[600,500]\n[1200,500]third"
    ));

    assert_eq!(result.original.len(), 3);
    let translated = result.translated.unwrap();
    assert_eq!(translated[0].words[0].text, "translated");
    assert!(translated[1].words.is_empty());
    assert!(translated[2].words.is_empty());
    let romanization = result.romanization.unwrap();
    assert_eq!(romanization.len(), 2);
    assert_eq!(romanization[0].words[0].text, "romaji line");
    assert!(romanization[1].words.is_empty());
}

#[test]
fn invalid_krc_language_metadata_does_not_drop_original_lines() {
    let result = parse_krc("[language:not-base64-json]\n[10,20]line");

    assert_eq!(result.original[0].words[0].text, "line");
    assert!(result.translated.is_none());
    assert!(result.romanization.is_none());
}

#[test]
fn qrc_parses_timed_words_and_xml_wrapped_lyrics() {
    let result = parse_qrc(
        "<Lyric_1 LyricType=\"1\" LyricContent=\"[100,500]Hello(100,200)world(300,300)\" />",
        None,
        None,
        &[],
    );

    assert_eq!(result.original.len(), 1);
    assert_eq!(result.original[0].start, 100);
    assert_eq!(result.original[0].end, 600);
    assert_eq!(result.original[0].words.len(), 2);
    assert_eq!(result.original[0].words[0].text, "Hello");
    assert_eq!(result.original[0].words[0].start, 100);
    assert_eq!(result.original[0].words[0].end, 300);
    assert_eq!(result.original[0].words[1].text, "world");
    assert_eq!(result.original[0].words[1].end, 600);
    assert!(result.is_word_by_word);
}

#[test]
fn qrc_translation_and_romanization_align_with_original_lines() {
    let result = parse_qrc(
        "[100,1000]first(100,500)\n[1200,800]second(1200,400)",
        Some("[00:01.1]uno\n[00:02.2]dos"),
        Some("[1000,1000]ichi(1000,500)\n[2200,800]ni(2200,400)"),
        &[("ar".to_owned(), "Artist".to_owned())],
    );

    assert_eq!(result.tags["ar"], "Artist");
    assert_eq!(result.translated.unwrap()[1].words[0].text, "dos");
    assert_eq!(result.romanization.unwrap()[0].words[0].text, "ichi");
}

#[test]
fn qrc_plain_line_fallback_keeps_metadata_and_timed_line() {
    let result = parse_qrc("[ar:Artist]\n[100,500]plain line", None, None, &[]);

    assert_eq!(result.tags["ar"], "Artist");
    assert_eq!(result.original[0].words[0].text, "plain line");
    assert!(!result.is_word_by_word);
}

#[test]
fn yrc_uses_absolute_word_times_and_falls_back_to_plain_lrc() {
    let timed = parse_yrc(
        Some("[100,500](100,200,1)word(300,300,2) by word"),
        None,
        None,
        None,
    )
    .unwrap();

    assert_eq!(timed.original[0].start, 100);
    assert_eq!(timed.original[0].end, 600);
    assert_eq!(timed.original[0].words[0].start, 100);
    assert_eq!(timed.original[0].words[0].end, 300);
    assert_eq!(timed.original[0].words[1].text, " by word");
    assert!(timed.is_word_by_word);

    let fallback = parse_yrc(None, Some("[00:01]plain"), None, None).unwrap();
    assert_eq!(fallback.original[0].words[0].text, "plain");
    assert!(!fallback.is_word_by_word);
}

#[test]
fn yrc_translation_and_romanization_use_plain_lrc_alignment() {
    let result = parse_yrc(
        Some("[1000,1000](1000,400,0)one\n[2200,1000](2200,400,0)two"),
        None,
        Some("[00:01]uno\n[00:02]dos"),
        Some("[00:01]ichi\n[00:02]ni"),
    )
    .unwrap();

    assert_eq!(result.translated.unwrap()[1].words[0].text, "dos");
    assert_eq!(result.romanization.unwrap()[0].words[0].text, "ichi");
}

#[test]
fn krc_parses_relative_word_timestamps_to_absolute_time() {
    let result = parse_krc("[ar:Artist]\n[1000,1000]<0,500,0>Hel<500,500,0>lo");
    assert_eq!(result.tags.get("ar"), Some(&"Artist".to_owned()));
    let words = &result.original[0].words;
    println!("words: {:?}", words);
    assert_eq!(words.len(), 2);
}
