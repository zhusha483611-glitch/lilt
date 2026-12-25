use coverage_fixture_all_covered::{classify, ready};

#[test]
fn every_function_and_branch_is_exercised() {
    assert_eq!(classify(true), 1);
    assert_eq!(classify(false), 0);
    assert!(ready());
}
