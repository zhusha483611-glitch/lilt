use quick_xml::Reader;
use quick_xml::events::Event;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TtmlAlignment {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TtmlWord {
    pub text: String,
    pub start_time: f64,
    pub end_time: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TtmlLine {
    pub id: String,
    pub key: String,
    pub agent: String,
    pub alignment: TtmlAlignment,
    pub start_time: f64,
    pub end_time: f64,
    pub text: String,
    pub words: Vec<TtmlWord>,
    pub background_text: String,
    pub background_words: Vec<TtmlWord>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TtmlDocument {
    pub lines: Vec<TtmlLine>,
    pub duration: Option<f64>,
}

#[derive(Clone, Debug, Default)]
struct Element {
    name: String,
    attributes: BTreeMap<String, String>,
    children: Vec<Node>,
}

#[derive(Clone, Debug)]
enum Node {
    Element(Element),
    Text(String),
}

impl Element {
    fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes.get(name).map(String::as_str)
    }

    fn descendants<'a>(&'a self, name: &'a str, output: &mut Vec<&'a Element>) {
        for child in &self.children {
            if let Node::Element(element) = child {
                if element.name == name {
                    output.push(element);
                }
                element.descendants(name, output);
            }
        }
    }
}

fn local_name(name: &[u8]) -> String {
    let name = String::from_utf8_lossy(name);
    name.rsplit(':').next().unwrap_or_default().to_owned()
}

fn parse_document(xml: &str) -> Option<Element> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut stack = Vec::<Element>::new();
    let mut root = None;

    loop {
        match reader.read_event().ok()? {
            Event::Start(start) => {
                let mut element = Element {
                    name: local_name(start.local_name().as_ref()),
                    ..Element::default()
                };
                for attribute in start.attributes() {
                    let attribute = attribute.ok()?;
                    element.attributes.insert(
                        local_name(attribute.key.local_name().as_ref()),
                        attribute
                            .decode_and_unescape_value(reader.decoder())
                            .ok()?
                            .into_owned(),
                    );
                }
                stack.push(element);
            }
            Event::Empty(start) => {
                let mut element = Element {
                    name: local_name(start.local_name().as_ref()),
                    ..Element::default()
                };
                for attribute in start.attributes() {
                    let attribute = attribute.ok()?;
                    element.attributes.insert(
                        local_name(attribute.key.local_name().as_ref()),
                        attribute
                            .decode_and_unescape_value(reader.decoder())
                            .ok()?
                            .into_owned(),
                    );
                }
                if let Some(parent) = stack.last_mut() {
                    parent.children.push(Node::Element(element));
                } else {
                    root = Some(element);
                }
            }
            Event::Text(text) => {
                if let Some(parent) = stack.last_mut() {
                    let decoded = text.xml_content().ok()?;
                    let unescaped = quick_xml::escape::unescape(&decoded).ok()?;
                    parent.children.push(Node::Text(unescaped.into_owned()));
                }
            }
            Event::CData(text) => {
                if let Some(parent) = stack.last_mut() {
                    parent
                        .children
                        .push(Node::Text(text.decode().ok()?.into_owned()));
                }
            }
            Event::GeneralRef(reference) => {
                if let Some(parent) = stack.last_mut() {
                    let value = match reference.resolve_char_ref().ok()? {
                        Some(character) => character.to_string(),
                        None => match reference.as_ref() {
                            b"amp" => "&".to_owned(),
                            b"lt" => "<".to_owned(),
                            b"gt" => ">".to_owned(),
                            b"apos" => "'".to_owned(),
                            b"quot" => "\"".to_owned(),
                            _ => return None,
                        },
                    };
                    parent.children.push(Node::Text(value));
                }
            }
            Event::End(_) => {
                let element = stack.pop()?;
                if let Some(parent) = stack.last_mut() {
                    parent.children.push(Node::Element(element));
                } else {
                    root = Some(element);
                }
            }
            Event::Eof => return root,
            _ => {}
        }
    }
}

pub fn is_ttml_lyric(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    lower.match_indices("<tt").any(|(index, _)| {
        lower[index + 3..].chars().next().is_some_and(|character| {
            character.is_whitespace() || character == '>' || character == '/'
        })
    })
}

fn parse_time(value: Option<&str>) -> Option<f64> {
    let value = value?.trim();
    if value.is_empty() {
        return None;
    }

    let normalized = value.to_ascii_lowercase();
    for (suffix, multiplier) in [("ms", 0.001), ("s", 1.0), ("m", 60.0), ("h", 3600.0)] {
        if let Some(number) = normalized.strip_suffix(suffix) {
            return number.parse::<f64>().ok().map(|number| number * multiplier);
        }
    }

    if !value.contains(':') {
        return value.parse::<f64>().ok();
    }

    value.split(':').try_fold(0.0, |total, part| {
        part.parse::<f64>().ok().map(|part| total * 60.0 + part)
    })
}

fn parse_agents(root: &Element) -> (BTreeMap<String, String>, Vec<String>) {
    let mut agents = Vec::new();
    root.descendants("agent", &mut agents);
    let mut types = BTreeMap::new();
    let mut people = Vec::new();
    for agent in agents {
        let Some(id) = agent.attribute("id") else {
            continue;
        };
        let kind = agent
            .attribute("type")
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if kind == "person" {
            people.push(id.to_owned());
        }
        types.insert(id.to_owned(), kind);
    }
    (types, people)
}

fn resolve_alignment(
    agent: &str,
    types: &BTreeMap<String, String>,
    people: &[String],
    fallback: TtmlAlignment,
) -> TtmlAlignment {
    if agent.is_empty() {
        return fallback;
    }
    if types.get(agent).is_some_and(|kind| kind == "group") {
        return TtmlAlignment::Center;
    }
    if let Some(index) = people.iter().position(|person| person == agent) {
        return match index % 2 {
            0 => TtmlAlignment::Left,
            _ => TtmlAlignment::Right,
        };
    }
    let agent = agent.to_ascii_lowercase();
    if ["group", "chorus", "all", "v1000"]
        .iter()
        .any(|part| agent.contains(part))
    {
        return TtmlAlignment::Center;
    }
    if ["v2", "right", "duet-b", "duetb"]
        .iter()
        .any(|part| agent.contains(part))
    {
        return TtmlAlignment::Right;
    }
    TtmlAlignment::Left
}

fn append_text(words: &mut [TtmlWord], text: &str) {
    if let Some(word) = words.last_mut() {
        word.text.push_str(text);
    }
}

fn collect_words(
    node: &Node,
    line_start: f64,
    line_end: f64,
    words: &mut Vec<TtmlWord>,
    background_words: &mut Vec<TtmlWord>,
    inherited_background: bool,
) {
    let Node::Element(element) = node else {
        if let Node::Text(text) = node
            && !text.is_empty()
            && !text.contains('\n')
        {
            let normalized = if text.trim().is_empty() { " " } else { text };
            let target = if inherited_background {
                background_words
            } else {
                words
            };
            if target.is_empty() {
                if !text.trim().is_empty() {
                    target.push(TtmlWord {
                        text: normalized.to_owned(),
                        start_time: line_start,
                        end_time: line_end,
                    });
                }
            } else {
                append_text(target, normalized);
            }
        }
        return;
    };

    let background = inherited_background
        || element
            .attribute("role")
            .is_some_and(|role| role.trim() == "x-bg");
    let start = parse_time(element.attribute("begin")).unwrap_or(line_start);
    let end = parse_time(element.attribute("end"))
        .unwrap_or(line_end)
        .max(start);
    let child_elements = element
        .children
        .iter()
        .any(|child| matches!(child, Node::Element(_)));
    let raw_text = element
        .children
        .iter()
        .filter_map(|child| match child {
            Node::Text(text) => Some(text.as_str()),
            Node::Element(_) => None,
        })
        .collect::<String>()
        .replace(['\r', '\n', '\t'], "");

    if element.name == "span" && !child_elements && !raw_text.is_empty() {
        (if background { background_words } else { words }).push(TtmlWord {
            text: raw_text,
            start_time: start,
            end_time: end,
        });
        return;
    }
    for child in &element.children {
        collect_words(child, start, end, words, background_words, background);
    }
}

fn normalize_words(words: Vec<TtmlWord>) -> Vec<TtmlWord> {
    words
        .into_iter()
        .filter_map(|mut word| {
            let mut normalized = String::new();
            let mut previous_was_whitespace = false;
            for character in word.text.chars() {
                if character.is_whitespace() {
                    if !previous_was_whitespace {
                        normalized.push(' ');
                    }
                    previous_was_whitespace = true;
                    continue;
                }
                normalized.push(character);
                previous_was_whitespace = false;
            }
            word.text = normalized;
            word.end_time = word.end_time.max(word.start_time);
            (!word.text.is_empty()).then_some(word)
        })
        .collect()
}

pub fn parse_ttml_lyrics(xml: &str, fallback_alignment: TtmlAlignment) -> TtmlDocument {
    if !is_ttml_lyric(xml) {
        return TtmlDocument::default();
    }
    let Some(root) = parse_document(xml) else {
        return TtmlDocument::default();
    };
    let mut bodies = Vec::new();
    root.descendants("body", &mut bodies);
    let duration = bodies
        .first()
        .and_then(|body| parse_time(body.attribute("dur")));
    let (agent_types, person_agents) = parse_agents(&root);
    let mut paragraphs = Vec::new();
    root.descendants("p", &mut paragraphs);
    let mut lines = Vec::new();

    for (index, paragraph) in paragraphs.iter().enumerate() {
        let start = parse_time(paragraph.attribute("begin"));
        let Some(line_start) = start else {
            continue;
        };
        let line_end = parse_time(paragraph.attribute("end")).unwrap_or(line_start);
        let parent_agent = bodies
            .iter()
            .find_map(|body| find_parent_agent(body, paragraph));
        let agent = paragraph
            .attribute("agent")
            .or(parent_agent.as_deref())
            .unwrap_or_default()
            .to_owned();
        let mut words = Vec::new();
        let mut background_words = Vec::new();
        for child in &paragraph.children {
            collect_words(
                child,
                line_start,
                line_end,
                &mut words,
                &mut background_words,
                false,
            );
        }
        let words = normalize_words(words);
        let background_words = normalize_words(background_words);
        let text = words
            .iter()
            .map(|word| word.text.as_str())
            .collect::<String>()
            .trim()
            .to_owned();
        let background_text = background_words
            .iter()
            .map(|word| word.text.as_str())
            .collect::<String>()
            .trim()
            .to_owned();
        if text.is_empty() && background_text.is_empty() {
            continue;
        }
        let first_time = words
            .iter()
            .find(|word| !word.text.trim().is_empty())
            .or_else(|| {
                background_words
                    .iter()
                    .find(|word| !word.text.trim().is_empty())
            })
            .map(|word| word.start_time)
            .unwrap_or(line_start);
        let final_time = line_end.max(first_time);
        let key = paragraph.attribute("key").unwrap_or_default().to_owned();
        let id = format!("{}-{index}", if key.is_empty() { "ttml" } else { &key });
        lines.push(TtmlLine {
            id,
            key,
            alignment: resolve_alignment(&agent, &agent_types, &person_agents, fallback_alignment),
            agent,
            start_time: first_time,
            end_time: final_time,
            text,
            words,
            background_text,
            background_words,
        });
    }
    lines.sort_by(|left, right| {
        left.start_time
            .total_cmp(&right.start_time)
            .then_with(|| left.end_time.total_cmp(&right.end_time))
    });
    TtmlDocument { lines, duration }
}

fn find_parent_agent(element: &Element, target: &Element) -> Option<String> {
    for child in &element.children {
        let Node::Element(child_element) = child else {
            continue;
        };
        if std::ptr::eq(child_element, target) {
            return element.attribute("agent").map(str::to_owned);
        }
        if let Some(agent) = find_parent_agent(child_element, target) {
            return Some(agent);
        }
    }
    None
}
