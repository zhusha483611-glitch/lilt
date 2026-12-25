use lilt::domain::search_history::SearchHistory;

#[test]
fn normalizes_whitespace_ignores_blank_queries_and_preserves_case() {
    let mut history = SearchHistory::default();
    history.add("  hello \t world\n".to_owned());
    history.add("   \u{feff}  ".to_owned());
    history.add("Hello world".to_owned());

    assert_eq!(history.queries(), ["Hello world", "hello world"]);
}

#[test]
fn preserves_non_javascript_whitespace_characters() {
    let mut history = SearchHistory::default();

    history.add("left\u{0085}right".to_owned());

    assert_eq!(history.queries(), ["left\u{0085}right"]);
}

#[test]
fn adding_an_existing_query_moves_it_to_the_front() {
    let mut history = SearchHistory::default();
    history.add("first".to_owned());
    history.add("second".to_owned());
    history.add(" first ".to_owned());

    assert_eq!(history.queries(), ["first", "second"]);
}

#[test]
fn history_keeps_twenty_most_recent_distinct_queries() {
    let mut history = SearchHistory::default();
    for index in 0..21 {
        history.add(format!("query {index}"));
    }

    assert_eq!(history.queries().len(), 20);
    assert_eq!(history.queries()[0], "query 20");
    assert_eq!(history.queries()[19], "query 1");
}

#[test]
fn removing_a_normalized_query_removes_all_exact_matches_and_clear_empties_history() {
    let mut history = SearchHistory::from_queries([
        "one".to_owned(),
        "two".to_owned(),
        "one".to_owned(),
        "One".to_owned(),
    ]);

    history.remove(" one \t".to_owned());
    assert_eq!(history.queries(), ["two", "One"]);

    history.clear();
    assert!(history.queries().is_empty());
}
