use coverage_fixture_statements_missing::visited;

#[test]
fn leaves_the_same_line_statements_uncovered() {
    assert_eq!(visited(), 3);
}
