use coverage_fixture_lines_missing::choose;

#[test]
fn leaves_the_false_arm_uncovered() {
    assert_eq!(choose(true), 1);
}
