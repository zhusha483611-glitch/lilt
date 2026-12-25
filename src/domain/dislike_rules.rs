use std::collections::BTreeSet;

use crate::model::song::Song;

pub const DISLIKE_NAME_SPLIT: char = '@';
pub const DISLIKE_NAME_ALIAS: char = '#';

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DislikeRuleSet {
    pub names: BTreeSet<String>,
    pub music_names: BTreeSet<String>,
    pub singer_names: BTreeSet<String>,
    pub rules: String,
}

impl DislikeRuleSet {
    pub fn count(&self) -> usize {
        self.names.len() + self.music_names.len() + self.singer_names.len()
    }

    pub fn is_empty(&self) -> bool {
        self.count() == 0
    }

    pub fn excludes(&self, song: &Song) -> bool {
        is_disliked_song(&song.name, &song.artist, self)
    }
}

fn normalize_name(value: &str) -> String {
    value
        .replace(DISLIKE_NAME_SPLIT, &DISLIKE_NAME_ALIAS.to_string())
        .to_lowercase()
        .trim()
        .to_owned()
}

pub fn format_dislike_rule(name: Option<&str>, singer: Option<&str>) -> String {
    let name = name
        .unwrap_or_default()
        .replace(DISLIKE_NAME_SPLIT, &DISLIKE_NAME_ALIAS.to_string())
        .trim()
        .to_owned();
    let singer = singer
        .unwrap_or_default()
        .replace(DISLIKE_NAME_SPLIT, &DISLIKE_NAME_ALIAS.to_string())
        .trim()
        .to_owned();

    match (name.is_empty(), singer.is_empty()) {
        (false, false) => format!("{name}{DISLIKE_NAME_SPLIT}{singer}"),
        (false, true) => name,
        (true, false) => format!("{DISLIKE_NAME_SPLIT}{singer}"),
        (true, true) => String::new(),
    }
}

pub fn parse_dislike_rules(rules: &str) -> DislikeRuleSet {
    let mut parsed = DislikeRuleSet::default();
    let mut normalized_rules = Vec::new();

    for raw_item in rules.split('\n') {
        if raw_item.is_empty() {
            continue;
        }

        let mut parts = raw_item.split(DISLIKE_NAME_SPLIT);
        let raw_name = parts.next().unwrap_or_default();
        let raw_singer = parts.next().unwrap_or_default();
        let name = normalize_name(raw_name);
        let singer = normalize_name(raw_singer);

        if !name.is_empty() && !singer.is_empty() {
            let rule = format!("{name}{DISLIKE_NAME_SPLIT}{singer}");
            parsed.names.insert(rule.clone());
            normalized_rules.push(rule);
            continue;
        }

        if !name.is_empty() {
            parsed.music_names.insert(name.clone());
            normalized_rules.push(name);
            continue;
        }

        if !singer.is_empty() {
            parsed.singer_names.insert(singer.clone());
            normalized_rules.push(format!("{DISLIKE_NAME_SPLIT}{singer}"));
        }
    }

    let unique_rules: Vec<_> = normalized_rules
        .into_iter()
        .fold(Vec::new(), |mut unique, rule| {
            if !unique.contains(&rule) {
                unique.push(rule);
            }
            unique
        });
    parsed.rules = unique_rules.join("\n");
    parsed
}

pub fn is_disliked_song(name: &str, singer: &str, rules: &DislikeRuleSet) -> bool {
    if rules.is_empty() {
        return false;
    }

    let name = normalize_name(name);
    let singer = normalize_name(singer);

    rules.music_names.contains(&name)
        || rules.singer_names.contains(&singer)
        || rules
            .names
            .contains(&format!("{name}{DISLIKE_NAME_SPLIT}{singer}"))
}

pub fn filter_disliked_songs<'a>(songs: &'a [Song], rules: &DislikeRuleSet) -> Vec<&'a Song> {
    if rules.is_empty() {
        return songs.iter().collect();
    }

    songs.iter().filter(|song| !rules.excludes(song)).collect()
}
