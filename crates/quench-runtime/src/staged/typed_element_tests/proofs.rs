//! Staged typed element tests: proofs.

use super::*;

#[test]
fn the_frameless_arms_are_the_proof_and_the_row() {
    let mut heap = Heap::new();
    let array = typed_array(&mut heap, Kind::Int16, pattern(Kind::Int16));
    let entries = heap.typed_view_directory();
    assert!(
        concrete_typed_view(entries, array.0).is_none(),
        "an unpublished view"
    );
    let view = (0..TRIES)
        .find_map(|_| {
            publish(&mut heap, array, true);
            concrete_typed_view(entries, array.0)
        })
        .expect("a published view");
    let bytes = pattern(Kind::Int16);
    assert_eq!(
        concrete_typed_read(view, 1),
        Some(read(Kind::Int16, &bytes[2..]).to_bits())
    );
    assert_eq!(concrete_typed_read(view, 3), None, "past the elements");
}
