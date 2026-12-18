use super::AppendVec;

/// Appending within the reserved capacity leaves the buffer, and so the slices into it, in place.
#[test]
fn append_keeps_earlier_slices_valid() {
    let table = AppendVec::with_headroom(vec![1u32, 2, 3], 4);
    let before = table.as_ptr();
    let held: &[u32] = &table;
    table.append([4, 5].into_iter());
    assert_eq!(table.as_ptr(), before);
    assert_eq!(held, [1, 2, 3]);
    assert_eq!(&*table, [1, 2, 3, 4, 5]);
    *table.entry_mut(0) = 9;
    assert_eq!(table[0], 9);
}

/// A clone holds exactly the original's entries, not its headroom.
#[test]
fn clone_drops_headroom() {
    let table = AppendVec::with_headroom(vec![1u8], 2);
    let copy = table.clone();
    assert_eq!(copy.capacity(), 1);
    assert_eq!(&*copy, [1]);
}

/// `spare` is what a caller checks before appending, so production never reaches the panic.
#[test]
fn spare_counts_remaining_room() {
    let table = AppendVec::with_headroom(vec![1u8], 3);
    assert!(table.spare() >= 3);
    table.append([2, 3, 4].into_iter());
    assert!(table.spare() < 3);
}

#[test]
#[should_panic(expected = "reserved capacity")]
fn append_past_capacity_panics() {
    AppendVec::with_headroom(vec![1u8], 0).append([2].into_iter());
}
