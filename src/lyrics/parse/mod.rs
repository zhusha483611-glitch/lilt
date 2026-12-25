use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LyricsWord {
    pub start: u64,
    pub end: u64,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LyricsLine {
    pub start: u64,
    pub end: u64,
    pub words: Vec<LyricsWord>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LyricsResult {
    pub tags: BTreeMap<String, String>,
    pub original: Vec<LyricsLine>,
    pub translated: Option<Vec<LyricsLine>>,
    pub romanization: Option<Vec<LyricsLine>>,
    pub is_word_by_word: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TimedLine {
    start: u64,
    text: String,
}

#[derive(Deserialize)]
struct KrcLanguageRoot {
    #[serde(default)]
    content: Vec<KrcLanguageItem>,
}

#[derive(Deserialize)]
struct KrcLanguageItem {
    #[serde(default, rename = "type")]
    item_type: u64,
    #[serde(default, rename = "lyricContent")]
    lyric_content: Vec<Vec<String>>,
}

fn parse_tag(line: &str) -> Option<(String, String)> {
    let inner = line.strip_prefix('[')?.strip_suffix(']')?;
    let (key, value) = inner.split_once(':')?;

    if key.is_empty()
        || !key
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_')
    {
        return None;
    }

    Some((key.to_owned(), value.to_owned()))
}

fn parse_timestamp(value: &str) -> Option<u64> {
    let (minutes, seconds) = value.split_once(':')?;
    if minutes.is_empty() || minutes.len() > 2 {
        return None;
    }

    let (seconds, fraction) = match seconds.split_once('.') {
        Some((seconds, fraction)) if !fraction.is_empty() && fraction.len() <= 3 => {
            (seconds, fraction)
        }
        Some(_) => return None,
        None => (seconds, "0"),
    };

    if seconds.len() != 2 {
        return None;
    }

    if !minutes.bytes().all(|byte| byte.is_ascii_digit())
        || !seconds.bytes().all(|byte| byte.is_ascii_digit())
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }

    let minute_count = minutes.parse::<u64>().ok()?;
    let second_count = seconds.parse::<u64>().ok()?;
    let fraction_text = if fraction == "0" {
        "000".to_owned()
    } else {
        format!("{fraction:0<3}")
    };
    let millisecond_count = fraction_text.parse::<u64>().ok()?;

    Some(minute_count * 60_000 + second_count * 1_000 + millisecond_count)
}

fn find_timestamps(line: &str) -> (Vec<u64>, usize) {
    let mut timestamps = Vec::new();
    let mut content_start = 0;
    let mut search_start = 0;

    while let Some(relative_start) = line[search_start..].find('[') {
        let bracket_start = search_start + relative_start;
        let Some(relative_end) = line[bracket_start..].find(']') else {
            search_start = bracket_start + 1;
            continue;
        };
        let bracket_end = bracket_start + relative_end;
        let timestamp = &line[bracket_start + 1..bracket_end];

        if let Some(start) = parse_timestamp(timestamp) {
            timestamps.push(start);
            content_start = bracket_end + 1;
            search_start = bracket_end + 1;
            continue;
        }

        search_start = bracket_start + 1;
    }

    (timestamps, content_start)
}

fn parse_plain_lrc(text: &str) -> Vec<LyricsLine> {
    let mut timed = Vec::new();

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }

        let (timestamps, content_start) = find_timestamps(line);
        if timestamps.is_empty() {
            continue;
        }

        let content = line[content_start..].trim().to_owned();
        timed.extend(timestamps.into_iter().map(|start| TimedLine {
            start,
            text: content.clone(),
        }));
    }

    timed.sort_by_key(|line| line.start);

    timed
        .iter()
        .enumerate()
        .filter_map(|(index, current)| {
            if current.text.is_empty() {
                return None;
            }

            let end = timed
                .get(index + 1)
                .map(|next| current.start.max(next.start))
                .unwrap_or(current.start + 3_000);

            Some(LyricsLine {
                start: current.start,
                end,
                words: vec![LyricsWord {
                    start: current.start,
                    end,
                    text: current.text.clone(),
                }],
            })
        })
        .collect()
}

fn merge_lines(original: &[LyricsLine], secondary: &[LyricsLine]) -> Option<Vec<LyricsLine>> {
    if secondary.is_empty() {
        return None;
    }

    let mut sorted = secondary.to_vec();
    sorted.sort_by_key(|line| line.start);
    let mut index = 0;
    let mut aligned = Vec::with_capacity(original.len());

    for (line_index, line) in original.iter().enumerate() {
        let window_start = line.start;
        let window_end = original
            .get(line_index + 1)
            .map(|next| next.start)
            .unwrap_or(u64::MAX);
        let mut text = String::new();

        while index < sorted.len() {
            let translation = &sorted[index];
            if translation.start < window_start.saturating_sub(500) {
                index += 1;
                continue;
            }
            if translation.start >= window_end {
                break;
            }

            text = translation
                .words
                .iter()
                .map(|word| word.text.as_str())
                .collect();
            index += 1;
            break;
        }

        aligned.push(LyricsLine {
            start: line.start,
            end: line.end,
            words: vec![LyricsWord {
                start: line.start,
                end: line.end,
                text,
            }],
        });
    }

    Some(aligned)
}

fn decode_base64_utf8(text: &str) -> Option<String> {
    let mut bytes = Vec::new();
    let mut accumulator = 0_u32;
    let mut bit_count = 0_u8;

    for byte in text.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            b'\r' | b'\n' | b' ' | b'\t' => continue,
            _ => continue,
        };

        accumulator = (accumulator << 6) | u32::from(value);
        bit_count += 6;
        if bit_count >= 8 {
            bit_count -= 8;
            bytes.push((accumulator >> bit_count) as u8);
        }
    }

    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn parse_krc_line(line: &str) -> Option<(u64, u64, &str)> {
    let rest = line.strip_prefix('[')?;
    let close = rest.find(']')?;
    let (start, duration) = rest[..close].split_once(',')?;
    if start.is_empty()
        || duration.is_empty()
        || !start.bytes().all(|byte| byte.is_ascii_digit())
        || !duration.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }

    Some((
        start.parse().ok()?,
        duration.parse().ok()?,
        &rest[close + 1..],
    ))
}

fn parse_krc_words(content: &str) -> Vec<(u64, String)> {
    let mut words = Vec::new();
    let mut search_start = 0;

    while let Some(relative_start) = content[search_start..].find('<') {
        let marker_start = search_start + relative_start;
        let Some(relative_end) = content[marker_start..].find('>') else {
            break;
        };
        let marker_end = marker_start + relative_end;
        let Some((offset, _duration, _third)) =
            parse_three_numbers(&content[marker_start + 1..marker_end])
        else {
            search_start = marker_start + 1;
            continue;
        };
        let word_end = content[marker_end + 1..]
            .find('<')
            .map(|offset| marker_end + 1 + offset)
            .unwrap_or(content.len());

        words.push((offset, content[marker_end + 1..word_end].to_owned()));
        search_start = word_end;
    }

    words
}

fn parse_three_numbers(value: &str) -> Option<(u64, u64, u64)> {
    let mut numbers = value.split(',');
    let start = numbers.next()?;
    let duration = numbers.next()?;
    let third = numbers.next()?;
    if numbers.next().is_some()
        || [start, duration, third]
            .iter()
            .any(|number| number.is_empty() || !number.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return None;
    }

    Some((
        start.parse().ok()?,
        duration.parse().ok()?,
        third.parse().ok()?,
    ))
}

pub fn parse_krc(krc_text: &str) -> LyricsResult {
    let mut tags = BTreeMap::new();
    let mut original = Vec::new();

    for raw_line in krc_text.lines() {
        let line = raw_line.trim();
        if !line.starts_with('[') {
            continue;
        }

        if let Some((key, value)) = parse_tag(line) {
            tags.insert(key, value);
            continue;
        }

        let Some((line_start, duration, content)) = parse_krc_line(line) else {
            continue;
        };
        let line_end = line_start + duration;
        let offsets = parse_krc_words(content);
        let words = offsets
            .iter()
            .enumerate()
            .map(|(index, (offset, text))| LyricsWord {
                start: line_start + offset,
                end: offsets
                    .get(index + 1)
                    .map(|(next_offset, _)| line_start + next_offset)
                    .unwrap_or(line_end),
                text: text.clone(),
            })
            .collect::<Vec<_>>();
        let words = if words.is_empty() && !content.is_empty() {
            vec![LyricsWord {
                start: line_start,
                end: line_end,
                text: content.to_owned(),
            }]
        } else {
            words
        };

        original.push(LyricsLine {
            start: line_start,
            end: line_end,
            words,
        });
    }

    let mut translated = None;
    let mut romanization = None;
    if let Some(language) = tags
        .get("language")
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        && let Some(json) = decode_base64_utf8(language)
            .and_then(|json| serde_json::from_str::<KrcLanguageRoot>(&json).ok())
    {
        for item in json.content {
            match item.item_type {
                0 => {
                    let mut lines = Vec::new();
                    let mut skipped_original = 0;
                    for (index, original_line) in original.iter().enumerate() {
                        if !original_line
                            .words
                            .iter()
                            .any(|word| !word.text.trim().is_empty())
                        {
                            skipped_original += 1;
                            continue;
                        }

                        let syllables = item.lyric_content.get(index - skipped_original);
                        let text = syllables
                            .into_iter()
                            .flatten()
                            .map(|syllable| syllable.trim())
                            .filter(|syllable| !syllable.is_empty())
                            .collect::<Vec<_>>()
                            .join(" ");
                        let words = if text.is_empty() {
                            Vec::new()
                        } else {
                            vec![LyricsWord {
                                start: original_line.start,
                                end: original_line.end,
                                text,
                            }]
                        };
                        lines.push(LyricsLine {
                            start: original_line.start,
                            end: original_line.end,
                            words,
                        });
                    }
                    romanization = Some(lines);
                }
                1 => {
                    translated = Some(
                        original
                            .iter()
                            .enumerate()
                            .map(|(index, original_line)| {
                                let text = item
                                    .lyric_content
                                    .get(index)
                                    .and_then(|cells| cells.first())
                                    .cloned()
                                    .unwrap_or_default();
                                LyricsLine {
                                    start: original_line.start,
                                    end: original_line.end,
                                    words: if text.is_empty() {
                                        Vec::new()
                                    } else {
                                        vec![LyricsWord {
                                            start: original_line.start,
                                            end: original_line.end,
                                            text,
                                        }]
                                    },
                                }
                            })
                            .collect(),
                    );
                }
                _ => {}
            }
        }
    }

    let is_word_by_word = original.iter().any(|line| line.words.len() > 1);
    LyricsResult {
        tags,
        original,
        translated,
        romanization,
        is_word_by_word,
    }
}

fn parse_yrc_words(content: &str) -> Vec<LyricsWord> {
    let mut words = Vec::new();
    let mut search_start = 0;

    while let Some(relative_start) = content[search_start..].find('(') {
        let marker_start = search_start + relative_start;
        let Some(relative_end) = content[marker_start..].find(')') else {
            break;
        };
        let marker_end = marker_start + relative_end;
        let Some((start, duration, _third)) =
            parse_three_numbers(&content[marker_start + 1..marker_end])
        else {
            search_start = marker_start + 1;
            continue;
        };
        let text_end = content[marker_end + 1..]
            .char_indices()
            .find(|(_, character)| *character == '(' || *character == ')')
            .map(|(offset, _)| marker_end + 1 + offset)
            .unwrap_or(content.len());

        words.push(LyricsWord {
            start,
            end: start + duration,
            text: content[marker_end + 1..text_end].to_owned(),
        });
        search_start = text_end;
    }

    words.sort_by_key(|word| word.start);
    words
}

fn parse_yrc_lines(yrc: &str) -> Vec<LyricsLine> {
    yrc.lines()
        .filter_map(|raw_line| {
            let line = raw_line.trim();
            if line.is_empty() {
                return None;
            }

            let (start, duration, content) = parse_krc_line(line)?;
            let end = start + duration;
            let words = parse_yrc_words(content);
            let words = if words.is_empty() && !content.is_empty() {
                vec![LyricsWord {
                    start,
                    end,
                    text: content.to_owned(),
                }]
            } else {
                words
            };

            if words.is_empty() {
                return None;
            }

            Some(LyricsLine { start, end, words })
        })
        .collect()
}

fn parse_qrc_word_timestamps(content: &str) -> Vec<(u64, String)> {
    let mut words = Vec::new();
    let mut cursor = 0;
    let mut search_start = 0;

    while let Some(relative_start) = content[search_start..].find('(') {
        let marker_start = search_start + relative_start;
        let Some(relative_end) = content[marker_start..].find(')') else {
            break;
        };
        let marker_end = marker_start + relative_end;
        let marker = &content[marker_start + 1..marker_end];
        let Some((start, _duration)) = parse_two_numbers(marker) else {
            search_start = marker_start + 1;
            continue;
        };

        words.push((start, content[cursor..marker_start].to_owned()));
        cursor = marker_end + 1;
        search_start = cursor;
    }

    words
}

fn parse_two_numbers(value: &str) -> Option<(u64, u64)> {
    let mut numbers = value.split(',');
    let start = numbers.next()?;
    let duration = numbers.next()?;
    if numbers.next().is_some()
        || [start, duration]
            .iter()
            .any(|number| number.is_empty() || !number.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return None;
    }

    Some((start.parse().ok()?, duration.parse().ok()?))
}

fn extract_qrc_xml_content(text: &str) -> Option<&str> {
    let mut search_start = 0;

    while let Some(relative_start) = text[search_start..].find("<Lyric_1") {
        let start = search_start + relative_start;
        let mut rest = &text[start + "<Lyric_1".len()..];
        if !rest.starts_with(char::is_whitespace) {
            search_start = start + 1;
            continue;
        }
        rest = rest.trim_start();
        let Some(after_type) = rest.strip_prefix("LyricType=\"1\"") else {
            search_start = start + 1;
            continue;
        };
        if !after_type.starts_with(char::is_whitespace) {
            search_start = start + 1;
            continue;
        }
        let Some(after_content_name) = after_type.trim_start().strip_prefix("LyricContent=\"")
        else {
            search_start = start + 1;
            continue;
        };
        let quote = after_content_name.find('\"')?;
        let content = &after_content_name[..quote];
        if after_content_name[quote + 1..]
            .trim_start()
            .starts_with("/>")
        {
            return Some(content);
        }
        search_start = start + 1;
    }

    None
}

fn parse_qrc_lines(text: &str) -> Vec<LyricsLine> {
    if text.trim().is_empty() {
        return Vec::new();
    }

    let content = extract_qrc_xml_content(text).unwrap_or(text);
    content
        .lines()
        .filter_map(|raw_line| {
            let line = raw_line.trim();
            if line.is_empty() || parse_tag(line).is_some() {
                return None;
            }

            let (start, duration, line_content) = parse_krc_line(line)?;
            let end = start + duration;
            let offsets = parse_qrc_word_timestamps(line_content);
            let words = offsets
                .iter()
                .enumerate()
                .map(|(index, (word_start, word_text))| LyricsWord {
                    start: *word_start,
                    end: offsets
                        .get(index + 1)
                        .map(|(next_start, _)| *next_start)
                        .unwrap_or(end),
                    text: word_text.clone(),
                })
                .collect::<Vec<_>>();
            let words = if words.is_empty() && !line_content.is_empty() {
                vec![LyricsWord {
                    start,
                    end,
                    text: line_content.to_owned(),
                }]
            } else {
                words
            };

            Some(LyricsLine { start, end, words })
        })
        .collect()
}

fn parse_lrc_line_list(text: &str) -> Vec<LyricsLine> {
    let mut timed = Vec::new();
    for raw_line in text.lines() {
        let line = raw_line.trim();
        let Some(rest) = line.strip_prefix('[') else {
            continue;
        };
        let Some(close) = rest.find(']') else {
            continue;
        };
        let Some((minutes, seconds)) = rest[..close].split_once(':') else {
            continue;
        };
        if minutes.is_empty()
            || seconds.is_empty()
            || !minutes.bytes().all(|byte| byte.is_ascii_digit())
            || !seconds
                .bytes()
                .all(|byte| byte.is_ascii_digit() || byte == b'.')
        {
            continue;
        }

        let Some(minutes) = minutes.parse::<f64>().ok() else {
            continue;
        };
        let Some(seconds) = seconds.parse::<f64>().ok() else {
            continue;
        };
        let start = (minutes * 60_000.0 + seconds * 1_000.0).round() as u64;
        timed.push((start, rest[close + 1..].to_owned()));
    }
    timed.sort_by_key(|(start, _)| *start);

    timed
        .iter()
        .enumerate()
        .map(|(index, (start, content))| {
            let end = timed
                .get(index + 1)
                .map(|(next, _)| (*start).max(next.saturating_sub(10)))
                .unwrap_or(*start + 2_000);
            LyricsLine {
                start: *start,
                end,
                words: vec![LyricsWord {
                    start: *start,
                    end,
                    text: content.clone(),
                }],
            }
        })
        .collect()
}

pub fn parse_qrc(
    qrc: &str,
    translated: Option<&str>,
    romanization: Option<&str>,
    tags: &[(String, String)],
) -> LyricsResult {
    let mut inferred_tags = tags.iter().cloned().collect::<BTreeMap<_, _>>();
    for raw_line in qrc.lines() {
        if let Some((key, value)) = parse_tag(raw_line.trim()) {
            inferred_tags.insert(key, value);
        }
    }

    let original = parse_qrc_lines(qrc);
    let translated = translated
        .filter(|text| !text.is_empty())
        .map(parse_lrc_line_list)
        .and_then(|lines| merge_lines(&original, &lines));
    let romanization = romanization
        .filter(|text| !text.is_empty())
        .map(parse_qrc_lines)
        .and_then(|lines| merge_lines(&original, &lines));

    LyricsResult {
        is_word_by_word: original.iter().any(|line| line.words.len() > 1),
        tags: inferred_tags,
        original,
        translated,
        romanization,
    }
}

pub fn parse_yrc(
    yrc: Option<&str>,
    lrc: Option<&str>,
    translated: Option<&str>,
    romanization: Option<&str>,
) -> Option<LyricsResult> {
    if yrc.filter(|text| !text.is_empty()).is_none()
        && lrc.filter(|text| !text.is_empty()).is_none()
    {
        return None;
    }

    let has_yrc = yrc.is_some_and(|text| !text.is_empty());
    let mut original = if has_yrc {
        parse_yrc_lines(yrc.unwrap())
    } else {
        parse_plain_lrc(lrc.unwrap())
    };
    original.sort_by_key(|line| line.start);
    if original.is_empty() {
        return None;
    }

    let translated = translated
        .filter(|text| !text.is_empty())
        .map(parse_plain_lrc)
        .and_then(|lines| merge_lines(&original, &lines));
    let romanization = romanization
        .filter(|text| !text.is_empty())
        .map(parse_plain_lrc)
        .and_then(|lines| merge_lines(&original, &lines));

    Some(LyricsResult {
        tags: BTreeMap::new(),
        original,
        translated,
        romanization,
        is_word_by_word: has_yrc,
    })
}

pub fn parse_lrc(
    lrc: Option<&str>,
    translated: Option<&str>,
    romanization: Option<&str>,
    tags: &[(String, String)],
) -> Option<LyricsResult> {
    let lrc = lrc.filter(|text| !text.is_empty())?;
    let mut inferred_tags = tags.iter().cloned().collect::<BTreeMap<_, _>>();

    for raw_line in lrc.lines() {
        if let Some((key, value)) = parse_tag(raw_line.trim()) {
            inferred_tags.insert(key, value);
        }
    }

    let original = parse_plain_lrc(lrc);
    if original.is_empty() {
        return None;
    }

    let translated = translated
        .filter(|text| !text.is_empty())
        .map(parse_plain_lrc)
        .and_then(|lines| merge_lines(&original, &lines));
    let romanization = romanization
        .filter(|text| !text.is_empty())
        .map(parse_plain_lrc)
        .and_then(|lines| merge_lines(&original, &lines));

    Some(LyricsResult {
        tags: inferred_tags,
        original,
        translated,
        romanization,
        is_word_by_word: false,
    })
}
