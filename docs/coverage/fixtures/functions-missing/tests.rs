use coverage_fixture_functions_missing::used;

#[test]
fn leaves_the_public_function_uncovered() {
    assert_eq!(used(), 1);
}
