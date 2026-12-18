use super::*;

/// A deterministic sequence of `(key, position)` pairs with repeated keys, so stability
/// shows: keys come from a linear congruential generator (Knuth's MMIX constants).
fn keyed(len: usize, distinct_keys: u64) -> Vec<(u64, usize)> {
    const MULTIPLIER: u64 = 6364136223846793005;
    const INCREMENT: u64 = 1442695040888963407;
    let mut state = 0_u64;
    (0..len)
        .map(|position| {
            state = state.wrapping_mul(MULTIPLIER).wrapping_add(INCREMENT);
            ((state >> 33) % distinct_keys, position)
        })
        .collect()
}

fn by_key(left: &(u64, usize), right: &(u64, usize)) -> Result<Ordering, ()> {
    Ok(left.0.cmp(&right.0))
}

#[test]
fn sorts_stably_like_the_standard_stable_sort() {
    for len in [
        0,
        1,
        2,
        3,
        MIN_RUN_LENGTH - 1,
        MIN_RUN_LENGTH,
        MIN_RUN_LENGTH + 1,
        1000,
        4099,
    ] {
        for distinct_keys in [1, 2, 7, 1 << 20] {
            let mut values = keyed(len, distinct_keys);
            let mut expected = values.clone();
            expected.sort_by_key(|&(key, _)| key);
            try_stable_sort_by(&mut values, by_key).unwrap();
            assert_eq!(values, expected, "len {len}, keys {distinct_keys}");
        }
    }
}

#[test]
fn ordered_and_reversed_input_take_one_comparison_per_value() {
    const LEN: usize = 50_000;
    for reversed in [false, true] {
        let mut values: Vec<usize> = (0..LEN).collect();
        if reversed {
            values.reverse();
        }
        let mut comparisons = 0;
        try_stable_sort_by(&mut values, |left, right| {
            comparisons += 1;
            Ok::<_, ()>(left.cmp(right))
        })
        .unwrap();
        assert!(values.iter().copied().eq(0..LEN));
        assert!(
            comparisons < LEN,
            "{comparisons} comparisons, reversed {reversed}"
        );
    }
}

#[test]
fn a_failing_or_inconsistent_comparator_leaves_a_permutation() {
    const LEN: usize = 777;
    for fail_after in [0, 1, 40, 500, 3000, 6000] {
        let mut values: Vec<usize> = keyed(LEN, 1 << 20)
            .into_iter()
            .map(|(key, _)| key as usize)
            .collect();
        let mut expected = values.clone();
        expected.sort();
        let mut calls = 0;
        let _ = try_stable_sort_by(&mut values, |left, right| {
            calls += 1;
            if calls > fail_after {
                Err(())
            } else {
                Ok(left.cmp(right))
            }
        });
        values.sort();
        assert_eq!(values, expected, "failing after {fail_after}");
    }
    let mut values: Vec<usize> = (0..LEN).collect();
    let mut flip = false;
    try_stable_sort_by(&mut values, |_, _| {
        flip = !flip;
        Ok::<_, ()>(if flip {
            Ordering::Less
        } else {
            Ordering::Greater
        })
    })
    .unwrap();
    values.sort();
    assert!(values.iter().copied().eq(0..LEN));
}
