use super::*;

#[test]
fn clearing_packed_ranges_preserves_both_neighbours() {
    let len = 3 * WORD_BITS + 1;
    let original = BitSet::from_fn(len, |i| i % 3 != 1);
    for start in 0..=len {
        for end in start..=len {
            let mut actual = original.clone();
            actual.clear_range(start..end);
            for i in 0..len {
                assert_eq!(actual.contains(i), original.contains(i) && !(start..end).contains(&i));
            }
        }
    }
}

#[test]
fn static_flags_cross_words_and_leave_padding_clear() {
    const LEN: usize = 2 * WORD_BITS + 1;
    const SET: ConstBitSet<{ words_for(LEN) }> = {
        let mut flags = [false; LEN];
        flags[WORD_BITS - 1] = true;
        flags[WORD_BITS] = true;
        flags[LEN - 1] = true;
        ConstBitSet::from_flags(&flags)
    };
    for index in 0..=LEN + WORD_BITS {
        assert_eq!(
            SET.contains(index),
            [WORD_BITS - 1, WORD_BITS, LEN - 1].contains(&index)
        );
    }
}

#[test]
fn small_sets_stay_inline_and_iterate_in_order() {
    let mut set = BitSet::new(128);
    assert!(!set.spilled());
    for index in [127, 0, 64, 63] {
        assert!(set.insert(index));
    }
    assert!(!set.insert(64));
    assert_eq!(set.iter().collect::<Vec<_>>(), [0, 63, 64, 127]);
    set.remove(63);
    assert!(!set.contains(63) && set.contains(127) && !set.contains(500));
    assert_eq!(set.checked_insert(128), None);
}

#[test]
fn growth_preserves_exact_bounds_across_words_and_spills() {
    let mut bits = BitSet::EMPTY;
    for index in 0..=WORD_BITS * (INLINE_WORDS + 1) {
        assert!(bits.insert_growing(index));
        assert_eq!(bits.len(), index + 1);
        assert_eq!(bits.checked_insert(index + 1), None);
        assert!(!bits.insert_growing(index / 2));
        assert_eq!(bits.len(), index + 1);
    }
    bits.reset(1);
    bits.grow(WORD_BITS);
    assert!(bits.is_empty());
    assert!(bits.insert_growing(WORD_BITS * 4));
    assert_eq!(bits.iter().collect::<Vec<_>>(), [WORD_BITS * 4]);
}

#[test]
fn growing_and_predicates_round_trip() {
    let mut set = BitSet::default();
    assert!(set.insert_growing(300));
    assert!(set.spilled() && set.len() == 301 && set.contains(300));
    assert!(
        words_contain(set.words(), 300)
            && !words_contain(set.words(), 301)
            && !words_contain(&[], 0)
    );
    assert_eq!(words_from_le_bytes(10, &[0xff, 0xff]), [0x3ff]);
    assert_eq!(
        words_from_le_bytes(72, &[1, 0, 0, 0, 0, 0, 0, 0x80, 2]),
        [0x8000_0000_0000_0001, 2]
    );
    let flags = [true, false, false, true];
    let set = BitSet::from_fn(4, |index| flags[index]);
    assert_eq!(
        (0..4).map(|index| set.contains(index)).collect::<Vec<_>>(),
        flags
    );
}

#[test]
fn joins_across_bounds_preserve_only_members() {
    let mut short = BitSet::from_fn(2, |i| i == 1);
    let long = BitSet::from_fn(193, |i| matches!(i, 0 | 64 | 192));
    assert!(short.union_with(&long));
    assert_eq!(short.iter().collect::<Vec<_>>(), [0, 1, 64, 192]);
    let prefix = BitSet::from_fn(1, |_| true);
    assert!(short.intersect_with(&prefix));
    assert!(!short.intersect_with(&prefix));
    assert_eq!(short.iter().collect::<Vec<_>>(), [0]);
}

#[test]
fn set_algebra_reports_growth() {
    let mut left = BitSet::from_fn(70, |index| index % 2 == 0);
    let right = BitSet::from_fn(70, |index| index % 3 == 0);
    assert!(left.union_with(&right));
    assert!(!left.union_with(&right));
    left.subtract(&right);
    assert!(left.contains(2) && !left.contains(3) && !left.contains(6));
    let mut rows = BitRows::new(2, 70);
    assert!(rows.join(1, right.words()));
    assert!(!rows.join(1, right.words()));
    assert_eq!(rows.row(1), right.words());
    assert!(rows.row(0).iter().all(|&word| word == 0));
}
