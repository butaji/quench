#[test]
fn built_tables_are_the_inverse_of_canonical() {
    for unicode in [false, true] {
        assert_eq!(
            super::canonical_preimages(unicode),
            &*super::canonical::preimages(unicode)
        );
    }
}
