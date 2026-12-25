use coverage_fixture_branches_missing_arm::choose;

#[test]
fn leaves_the_false_edge_uncovered() {
    assert_eq!(choose(true), 1);
}
