use crate::model::lyrics_comments::LyricData;

const MAX_LRC_TIMESTAMP: f64 = 60_039_999.0;

#[derive(Clone, Debug, PartialEq)]
pub struct AmllLyricWord {
    pub word: String,
    pub start_time: f64,
    pub end_time: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AmllLyricLine {
    pub words: Vec<AmllLyricWord>,
    pub translated_lyric: String,
    pub roman_lyric: String,
    pub start_time: f64,
    pub end_time: f64,
    pub is_bg: bool,
    pub is_duet: bool,
}

impl AmllLyricLine {
    fn new(start_time: f64, end_time: f64, words: Vec<AmllLyricWord>, is_bg: bool) -> Self {
        Self {
            words,
            translated_lyric: String::new(),
            roman_lyric: String::new(),
            start_time,
            end_time,
            is_bg,
            is_duet: false,
        }
    }
}

pub fn convert_sollin_lyrics_to_amll(
    lyric_data: Option<&LyricData>,
    lyrics: Option<&str>,
) -> Vec<AmllLyricLine> {
    let mut result = lyric_data
        .and_then(|data| data.lxlyric.as_deref())
        .filter(|value| is_lx_format(value))
        .map(parse_lx_lyric)
        .unwrap_or_default();

    if result.is_empty() {
        result = lyric_data
            .map(|data| parse_standard_lyric(&data.lyric))
            .unwrap_or_default();
    }
    if result.is_empty() {
        result = lyrics.map(parse_standard_lyric).unwrap_or_default();
    }

    if !result.is_empty() {
        if let Some(translation) = lyric_data.and_then(|data| data.tlyric.as_deref()) {
            merge_secondary(&mut result, translation, true);
        }
        if let Some(romanization) = lyric_data.and_then(|data| data.rlyric.as_deref()) {
            merge_secondary(&mut result, romanization, false);
        }
    }

    result
}

fn parse_standard_lyric(lyric: &str) -> Vec<AmllLyricLine> {
    let lyric = lyric.trim();
    if lyric.is_empty() {
        return Vec::new();
    }
    if lyric.lines().any(|line| is_yrc_line(line.trim())) {
        return parse_yrc(lyric);
    }
    parse_lrc(lyric)
}

fn parse_time_to_ms(value: &str) -> Option<f64> {
    let mut result = 0.0;
    for component in value.split(':') {
        let number = component.parse::<f64>().ok()?;
        result = result * 60.0 + number;
    }
    Some((result * 1_000.0).round())
}

fn is_meta_tag(line: &str) -> bool {
    let Some(inner) = line
        .strip_prefix('[')
        .and_then(|line| line.strip_suffix(']'))
    else {
        return false;
    };
    let Some((key, _)) = inner.split_once(':') else {
        return false;
    };
    matches!(
        key.to_ascii_lowercase().as_str(),
        "ti" | "ar" | "al" | "by" | "offset"
    )
}

fn is_yrc_line(line: &str) -> bool {
    let Some(inner) = line.strip_prefix('[') else {
        return false;
    };
    let Some((start, duration)) = inner.split_once(',') else {
        return false;
    };
    start.bytes().all(|byte| byte.is_ascii_digit())
        && !duration.is_empty()
        && duration
            .bytes()
            .take_while(|byte| byte.is_ascii_digit())
            .count()
            == duration.split_once(']').map_or(0, |(value, _)| value.len())
}

fn is_lx_format(lyric: &str) -> bool {
    lyric
        .lines()
        .any(|line| parse_lx_line(line.trim()).is_some())
}

fn parse_lx_line(line: &str) -> Option<AmllLyricLine> {
    let line = line.trim();
    let (line_time, mut word_content) = split_bracketed_time(line)?;
    let start_time = parse_time_to_ms(line_time)?;
    let mut words = Vec::new();

    while let Some((offset, duration, rest)) = parse_lx_word(word_content) {
        let (word, remaining) = match rest.find('<') {
            Some(index) => rest.split_at(index),
            None => (rest, ""),
        };
        if !word.is_empty() {
            let offset = offset.parse::<f64>().ok()?.round();
            let duration = duration.parse::<f64>().ok()?.round();
            let word_start = start_time + offset;
            words.push(AmllLyricWord {
                word: word.to_owned(),
                start_time: word_start,
                end_time: word_start + duration,
            });
        }
        word_content = remaining;
    }
    if words.is_empty() || !word_content.is_empty() {
        return None;
    }

    let end_time = words.last()?.end_time;
    Some(AmllLyricLine::new(start_time, end_time, words, false))
}

fn split_bracketed_time(line: &str) -> Option<(&str, &str)> {
    let line = line.strip_prefix('[')?;
    let (time, content) = line.split_once(']')?;
    if !valid_lx_time(time) {
        return None;
    }
    Some((time, content.trim()))
}

fn valid_lx_time(value: &str) -> bool {
    let parts = value.split(':').collect::<Vec<_>>();
    let Some(first) = parts.first() else {
        return false;
    };
    if !valid_digits(first, 1, 3) {
        return false;
    }
    for (index, part) in parts.iter().enumerate().skip(1) {
        let part = *part;
        let (whole, fraction) = part
            .split_once('.')
            .map_or((part, None), |(whole, fraction)| (whole, Some(fraction)));
        if !valid_digits(whole, 1, 3) {
            return false;
        }
        if fraction
            .is_some_and(|fraction| index + 1 != parts.len() || !valid_digits(fraction, 1, 3))
        {
            return false;
        }
    }
    parts.len() <= 3
}

fn valid_digits(value: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_digit())
}

fn parse_lx_word(value: &str) -> Option<(&str, &str, &str)> {
    let value = value.strip_prefix('<')?;
    let (offset, value) = value.split_once(',')?;
    let (duration_and_more, rest) = value.split_once('>')?;
    let mut parameters = duration_and_more.split(',');
    let duration = parameters.next()?;
    let third = parameters.next();
    if parameters.next().is_some()
        || !valid_signed_number(offset)
        || !valid_signed_number(duration)
        || third.is_some_and(|value| !valid_signed_number(value))
    {
        return None;
    }
    Some((offset, duration, rest))
}

fn valid_signed_number(value: &str) -> bool {
    let value = value.strip_prefix('-').unwrap_or(value);
    let mut parts = value.split('.');
    let Some(whole) = parts.next() else {
        return false;
    };
    !whole.is_empty()
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && parts.next().is_none_or(|fraction| {
            !fraction.is_empty() && fraction.bytes().all(|byte| byte.is_ascii_digit())
        })
}

fn parse_lx_lyric(lyric: &str) -> Vec<AmllLyricLine> {
    let mut lines: Vec<_> = lyric
        .lines()
        .filter(|line| !line.trim().is_empty() && !is_meta_tag(line.trim()))
        .filter_map(parse_lx_line)
        .collect();
    lines.sort_by(|left, right| left.start_time.total_cmp(&right.start_time));

    for index in 0..lines.len().saturating_sub(1) {
        let next_start = lines[index + 1].start_time;
        if lines[index].end_time > next_start {
            lines[index].end_time = next_start;
            if let Some(last_word) = lines[index].words.last_mut()
                && last_word.end_time > next_start
            {
                last_word.end_time = next_start;
            }
        }
    }
    lines
}

fn parse_lrc(lyric: &str) -> Vec<AmllLyricLine> {
    let mut lines = Vec::new();
    for line in lyric.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if is_meta_tag(line) {
            continue;
        }
        let (timestamps, text) = lrc_timestamps_and_text(line);
        if timestamps.is_empty() {
            continue;
        }
        let text = text.trim();
        let is_bg = (text.starts_with('(') || text.starts_with('（'))
            && (text.ends_with(')') || text.ends_with('）'))
            && text.chars().count() >= 3;
        let text = if is_bg {
            text.chars()
                .skip(1)
                .take(text.chars().count().saturating_sub(2))
                .collect::<String>()
        } else {
            text.to_owned()
        };
        for start_time in timestamps {
            lines.push(AmllLyricLine::new(
                start_time,
                MAX_LRC_TIMESTAMP,
                vec![AmllLyricWord {
                    word: text.clone(),
                    start_time,
                    end_time: start_time,
                }],
                is_bg,
            ));
        }
    }
    lines.sort_by(|left, right| left.start_time.total_cmp(&right.start_time));
    for index in 0..lines.len().saturating_sub(1) {
        let next_start = lines[index + 1].start_time;
        lines[index].end_time = next_start;
        lines[index].words[0].end_time = next_start;
    }
    lines.retain(|line| !line.words[0].word.is_empty());
    lines
}

fn lrc_timestamps_and_text(line: &str) -> (Vec<f64>, &str) {
    let mut timestamps = Vec::new();
    let mut remaining = line;
    while let Some(inner) = remaining.strip_prefix('[') {
        let Some((time, text)) = inner.split_once(']') else {
            break;
        };
        if !valid_lrc_time(time) {
            break;
        }
        let Some(time) = parse_time_to_ms(time) else {
            break;
        };
        timestamps.push(time);
        remaining = text;
    }
    (timestamps, remaining)
}

fn valid_lrc_time(value: &str) -> bool {
    let parts: Vec<_> = value.split(':').collect();
    !parts.is_empty()
        && parts.iter().all(|part| {
            let whole = part.split_once('.').map_or(*part, |(whole, fraction)| {
                if fraction.is_empty() || !fraction.bytes().all(|byte| byte.is_ascii_digit()) {
                    ""
                } else {
                    whole
                }
            });
            !whole.is_empty() && whole.bytes().all(|byte| byte.is_ascii_digit())
        })
}

fn parse_yrc(lyric: &str) -> Vec<AmllLyricLine> {
    let mut lines = Vec::new();
    for line in lyric.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let Some(inner) = line.strip_prefix('[') else {
            continue;
        };
        let Some((line_start, rest)) = inner.split_once(',') else {
            continue;
        };
        let Some((duration, content)) = rest.split_once(']') else {
            continue;
        };
        if !line_start.bytes().all(|byte| byte.is_ascii_digit())
            || !duration.bytes().all(|byte| byte.is_ascii_digit())
        {
            continue;
        }
        let (Ok(start_time), Ok(duration)) = (line_start.parse::<f64>(), duration.parse::<f64>())
        else {
            continue;
        };
        let mut content = content.trim();
        if content.is_empty() {
            continue;
        }
        let mut words = Vec::new();
        let mut last_word: Option<AmllLyricWord> = None;
        while let Some((prefix, start, duration, rest)) = parse_yrc_word(content) {
            if !prefix.is_empty()
                && let Some(last_word) = last_word.take()
            {
                words.push(AmllLyricWord {
                    word: prefix.to_owned(),
                    start_time: last_word.start_time,
                    end_time: last_word.end_time,
                });
            }
            let (Ok(word_start), Ok(word_duration)) =
                (start.parse::<f64>(), duration.parse::<f64>())
            else {
                break;
            };
            last_word = Some(AmllLyricWord {
                word: String::new(),
                start_time: word_start,
                end_time: word_start + word_duration,
            });
            content = rest;
        }
        if !content.is_empty()
            && let Some(mut last_word) = last_word.take()
        {
            last_word.word = content.to_owned();
            words.push(last_word);
        }
        let is_bg = words.first().is_some_and(|word| {
            (word.word.starts_with('(') || word.word.starts_with('（'))
                && words
                    .last()
                    .is_some_and(|last| last.word.ends_with(')') || last.word.ends_with('）'))
        });
        if is_bg {
            if let Some(first) = words.first_mut() {
                first.word = first.word.chars().skip(1).collect();
            }
            if let Some(last) = words.last_mut() {
                last.word = last
                    .word
                    .chars()
                    .take(last.word.chars().count().saturating_sub(1))
                    .collect();
            }
        }
        lines.push(AmllLyricLine::new(
            start_time,
            start_time + duration,
            words,
            is_bg,
        ));
    }
    lines
}

fn parse_yrc_word(content: &str) -> Option<(&str, &str, &str, &str)> {
    let open = content.find('(')?;
    let prefix = &content[..open];
    let (inner, rest) = content[open + 1..].split_once(')')?;
    let mut numbers = inner.split(',');
    let start = numbers.next()?;
    let duration = numbers.next()?;
    if numbers.next()? != "0"
        || !start.bytes().all(|byte| byte.is_ascii_digit())
        || !duration.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    Some((prefix, start, duration, rest))
}

fn build_lrc_time_map(lyric: &str) -> Vec<(f64, String)> {
    let mut entries: Vec<(f64, String)> = Vec::new();
    for line in lyric.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if is_meta_tag(line) {
            continue;
        }
        let timestamps = find_time_tags(line);
        let text = remove_time_tags(line).trim().to_owned();
        if !text.is_empty() {
            for time in timestamps {
                if let Some(entry) = entries
                    .iter_mut()
                    .find(|(entry_time, _)| *entry_time == time)
                {
                    entry.1.clone_from(&text);
                } else {
                    entries.push((time, text.clone()));
                }
            }
        }
    }
    entries
}

fn find_time_tags(line: &str) -> Vec<f64> {
    let mut times = Vec::new();
    let mut remaining = line;
    while let Some(open) = remaining.find('[') {
        let after_open = &remaining[open + 1..];
        let Some(close) = after_open.find(']') else {
            break;
        };
        let tag = &after_open[..close];
        let valid_shape = {
            let parts: Vec<_> = tag.split(':').collect();
            !parts.is_empty()
                && parts.len() <= 3
                && parts.iter().all(|part| {
                    let (whole, fraction) = part
                        .split_once('.')
                        .map_or((*part, None), |(whole, fraction)| (whole, Some(fraction)));
                    valid_digits(whole, 1, 3)
                        && fraction.is_none_or(|value| valid_digits(value, 1, 3))
                })
        };
        if valid_shape && let Some(time) = parse_time_to_ms(tag) {
            times.push(time);
        }
        remaining = &after_open[close + 1..];
    }
    times
}

fn remove_time_tags(mut line: &str) -> String {
    let mut text = String::new();
    while let Some(open) = line.find('[') {
        text.push_str(&line[..open]);
        let after_open = &line[open + 1..];
        let Some(close) = after_open.find(']') else {
            text.push_str(&line[open..]);
            return text;
        };
        let tag = &after_open[..close];
        if find_time_tags(&format!("[{tag}]")).len() == 1 {
            line = &after_open[close + 1..];
            continue;
        }
        text.push('[');
        text.push_str(tag);
        text.push(']');
        line = &after_open[close + 1..];
    }
    text.push_str(line);
    text
}

fn merge_secondary(lines: &mut [AmllLyricLine], lyric: &str, translated: bool) {
    let map = build_lrc_time_map(lyric);
    for line in lines {
        let best = map
            .iter()
            .map(|(time, text)| ((*time - line.start_time).abs(), text))
            .filter(|(distance, _)| *distance < 500.0)
            .min_by(|left, right| left.0.total_cmp(&right.0));
        if let Some((_, text)) = best {
            if translated {
                line.translated_lyric.clone_from(text);
            } else {
                line.roman_lyric.clone_from(text);
            }
        }
    }
}
