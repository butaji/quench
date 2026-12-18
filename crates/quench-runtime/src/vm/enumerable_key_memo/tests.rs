use super::*;

fn slots(indices: &[u32], len: usize) -> EnumerableSlots {
    let pairs = indices.iter().copied().enumerate()
        .map(|(key, index)| (Atom::from_raw(key as u32), SlotIndex::from_word(index)))
        .collect();
    EnumerableSlots::new(pairs, len)
}

#[test]
fn direct_copy_requires_the_entire_run_in_enumeration_order() {
    assert!(slots(&[], 0).contiguous());
    assert!(slots(&[0, 1], 2).contiguous());
    assert!(!slots(&[0, 1], 3).contiguous());
    assert!(!slots(&[1, 0], 2).contiguous());
    assert!(!slots(&[0, 2], 3).contiguous());
}

#[test]
fn collisions_and_shape_reuse_cannot_return_another_slot() {
    let memo = EnumerableKeyMemo::default();
    let shape = ShapeId::from_raw(0);
    let collision = ShapeId::from_raw(ENUMERABLE_KEY_MEMO_SETS as u32);
    let high = u32::from(u16::MAX) + 1;
    memo.record(shape, slots(&[high], high as usize + 1));
    memo.record(collision, slots(&[0], 1));
    assert_eq!(memo.get(shape).unwrap()[0].1.word(), high);
    assert!(memo.get(collision).unwrap().contiguous());
    memo.clear();
    assert!(memo.get(collision).is_none());
    assert!(memo.get(shape).is_none());
    memo.record(shape, slots(&[0], 1));
    assert!(memo.get(shape).unwrap().contiguous());
}
