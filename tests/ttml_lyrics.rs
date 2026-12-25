use lilt::lyrics::ttml::{TtmlAlignment, is_ttml_lyric, parse_ttml_lyrics};

#[test]
fn parses_timed_words_namespaced_attributes_and_document_duration() {
    let document = parse_ttml_lyrics(
        r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata"><body dur="180s"><div><p ttm:key="verse-1" begin="1.2s" end="3s"><span begin="1.2s" end="1.8s">Hello</span><span begin="1.8s" end="2.4s"> world</span></p></div></body></tt>"#,
        TtmlAlignment::Center,
    );

    assert_eq!(document.duration, Some(180.0));
    assert_eq!(document.lines.len(), 1);
    let line = &document.lines[0];
    assert_eq!(line.id, "verse-1-0");
    assert_eq!(line.key, "verse-1");
    assert_eq!(line.text, "Hello world");
    assert_eq!(line.start_time, 1.2);
    assert_eq!(line.end_time, 3.0);
    assert_eq!(line.words.len(), 2);
    assert_eq!(line.words[1].text, " world");
}

#[test]
fn routes_background_role_and_resolves_person_agents() {
    let document = parse_ttml_lyrics(
        r#"<tt xmlns:ttm="http://www.w3.org/ns/ttml#metadata"><head><metadata><ttm:agent xml:id="singer-a" type="person"/><ttm:agent xml:id="singer-b" type="person"/></metadata></head><body><div agent="singer-b"><p begin="2s"><span begin="2s" end="3s">lead</span><span ttm:role="x-bg" begin="1s" end="4s">echo</span></p></div></body></tt>"#,
        TtmlAlignment::Center,
    );

    assert_eq!(document.lines.len(), 1);
    let line = &document.lines[0];
    assert_eq!(line.agent, "singer-b");
    assert_eq!(line.alignment, TtmlAlignment::Right);
    assert_eq!(line.text, "lead");
    assert_eq!(line.background_text, "echo");
    assert_eq!(line.background_words[0].start_time, 1.0);
}

#[test]
fn supports_time_units_and_filters_invalid_or_empty_documents() {
    let document = parse_ttml_lyrics(
        r#"<tt><body dur="2m"><p begin="1.5"><span end="2.5">line</span></p><p><span>ignored</span></p></body></tt>"#,
        TtmlAlignment::Left,
    );

    assert_eq!(document.duration, Some(120.0));
    assert_eq!(document.lines.len(), 1);
    assert_eq!(document.lines[0].start_time, 1.5);
    assert_eq!(document.lines[0].end_time, 1.5);
    assert_eq!(document.lines[0].alignment, TtmlAlignment::Left);
    assert!(!is_ttml_lyric("[00:01]plain lyric"));
    assert!(
        parse_ttml_lyrics("<tt><body>", TtmlAlignment::Center)
            .lines
            .is_empty()
    );
}

#[test]
fn recognizes_ttml_case_insensitively() {
    assert!(is_ttml_lyric("<?xml version=\"1.0\"?><TT><body/></TT>"));
    assert!(is_ttml_lyric("<tt\nxmlns=\"urn:ttml\"><body/></tt>"));
    let document = parse_ttml_lyrics(
        "<tt><body dur=\"2000MS\"><p begin=\"500MS\" end=\"1.5S\">line</p></body></tt>",
        TtmlAlignment::Center,
    );
    assert_eq!(document.duration, Some(2.0));
}

#[test]
fn decodes_xml_text_entities_and_ignores_whitespace_before_first_word_time() {
    let document = parse_ttml_lyrics(
        "<tt><body><p begin=\"0s\" end=\"3s\"><span begin=\"0s\" end=\"0.5s\">   </span><span begin=\"1s\" end=\"2s\">A &amp; B &#x1F3B5;</span></p></body></tt>",
        TtmlAlignment::Center,
    );

    assert_eq!(document.lines.len(), 1);
    assert_eq!(document.lines[0].start_time, 1.0);
    assert_eq!(document.lines[0].text, "A & B 🎵");
}
