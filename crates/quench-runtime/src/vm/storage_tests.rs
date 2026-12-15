//! Storage layout and allocation contracts independent of program execution.
use super::*;

#[test]
fn zeroed_byte_vec_is_zero_filled_and_exactly_sized() {
    for length in [0, 1, 4097, 5 << 20] {
        let bytes = array_buffer::zeroed_byte_vec(length).unwrap();
        assert_eq!((bytes.len(), bytes.capacity()), (length, length));
        assert!(bytes.iter().all(|byte| *byte == 0));
    }
    assert!(array_buffer::zeroed_byte_vec(usize::MAX).is_none());
}

#[test]
fn dense_write_gap_allows_a_wide_gap_only_within_the_hole_budget() {
    let budget = crate::heap::dense_write_gap_limit(0);
    assert_eq!(budget, 1024);
    assert_eq!(crate::heap::dense_write_gap_limit(1 << 16), budget);
    assert!(crate::heap::dense_write_gap_limit(1 << 20) < budget);
}

#[test]
fn packed_scope_names_iterate_as_given() {
    use crate::compile::first_call::nested::ScopeNames;
    let names: ScopeNames = [
        ("a", 0, 1),
        ("", 1, 2),
        ("é\u{1F600}", 0, 3),
        ("longer", 2, 4),
    ]
    .into_iter()
    .collect();
    assert_eq!(names.len(), 4);
    assert_eq!(
        names.iter().collect::<Vec<_>>(),
        [
            ("a", 0, 1),
            ("", 1, 2),
            ("é\u{1F600}", 0, 3),
            ("longer", 2, 4)
        ]
    );
    assert_eq!(ScopeNames::from_iter([]).iter().count(), 0);
}
