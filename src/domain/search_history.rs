const SEARCH_HISTORY_LIMIT: usize = 20;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SearchHistory {
    queries: Vec<String>,
}

impl SearchHistory {
    pub fn from_queries(queries: impl IntoIterator<Item = String>) -> Self {
        Self {
            queries: queries.into_iter().collect(),
        }
    }

    pub fn queries(&self) -> &[String] {
        &self.queries
    }

    pub fn add(&mut self, query: String) {
        let query = normalize_query(&query);
        if query.is_empty() {
            return;
        }

        self.queries.retain(|existing| existing != &query);
        self.queries.insert(0, query);
        self.queries.truncate(SEARCH_HISTORY_LIMIT);
    }

    pub fn remove(&mut self, query: String) {
        let query = normalize_query(&query);
        self.queries.retain(|existing| existing != &query);
    }

    pub fn clear(&mut self) {
        self.queries.clear();
    }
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

fn normalize_query(query: &str) -> String {
    let mut normalized = String::new();
    let mut pending_space = false;

    for character in query.chars() {
        if is_javascript_whitespace(character) {
            pending_space = !normalized.is_empty();
            continue;
        }
        if pending_space {
            normalized.push(' ');
            pending_space = false;
        }
        normalized.push(character);
    }
    normalized
}
