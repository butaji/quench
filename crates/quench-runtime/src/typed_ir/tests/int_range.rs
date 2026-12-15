use crate::dataflow::WIDENING_ROUNDS;
use crate::typed_ir::IntRange;

#[test]
fn signed_width_encloses_bitwise_results_across_zero_and_word_boundaries() {
    assert_small_ranges_enclose_bitwise_results();
    assert_signed_width_ranges_enclose_bitwise_results();
}

fn assert_small_ranges_enclose_bitwise_results() {
    for a in -4..=4 {
        for b in a..=4 {
            for c in -4..=4 {
                for d in c..=4 {
                    let bound =
                        IntRange { min: a, max: b }.bitwise_hull(IntRange { min: c, max: d });
                    for x in a..=b {
                        for y in c..=d {
                            for result in [x & y, x | y, x ^ y] {
                                assert!(bound.contains(IntRange::singleton(result)));
                            }
                        }
                    }
                }
            }
        }
    }
}

fn assert_signed_width_ranges_enclose_bitwise_results() {
    for width in 1..=i32::BITS {
        let half = 1_i64 << (width - 1);
        let range = IntRange::bounds(-half, half - 1).unwrap();
        assert_eq!(range.bitwise_hull(range), range);
        for x in [range.min, -1, 0, range.max] {
            for y in [range.min, -1, 0, range.max] {
                for result in [x & y, x | y, x ^ y] {
                    assert!(range.contains(IntRange::singleton(result)));
                }
            }
        }
    }
}

#[test]
fn arithmetic_shift_uses_word32_counts_and_closes_packed_bitwise_updates() {
    for range in [
        IntRange::FULL,
        IntRange::packed(),
        IntRange { min: -1, max: 1 },
    ] {
        for count in [-33, -32, -1, 0, 1, 31, 32, 33, 64] {
            let bound = range.shift_right(IntRange::singleton(count)).unwrap();
            for value in [range.min, range.max, -1, 0, 1] {
                if range.contains(IntRange::singleton(value)) {
                    assert!(bound.contains(IntRange::singleton(
                        (value as i32).wrapping_shr(count as u32)
                    )));
                }
            }
        }
    }
    assert_eq!(
        IntRange::FULL.shift_right(IntRange { min: 0, max: 1 }),
        None
    );
    let packed = IntRange::packed();
    let shifted = packed.shift_right(IntRange::singleton(1)).unwrap();
    for mask in [shifted.min, -1, 0, 1, shifted.max] {
        assert!(packed.contains(shifted.bitwise_hull(IntRange::singleton(mask))));
    }
}

#[test]
fn mathematical_bounds_reject_overflow_and_close_positive_packed_decrement() {
    let packed = IntRange::packed();
    let positive = packed
        .intersect(IntRange {
            min: 1,
            max: IntRange::FULL.max,
        })
        .unwrap();
    assert!(packed.contains(positive.subtract(IntRange::singleton(1)).unwrap()));
    assert!(!packed.contains(packed.subtract(IntRange::singleton(1)).unwrap()));
    let beyond = |range: Option<IntRange>| !range.unwrap().fits_int32();
    assert!(beyond(IntRange::FULL.checked_add(IntRange::singleton(1))));
    assert!(beyond(IntRange::FULL.subtract(IntRange::singleton(1))));
    assert_eq!(
        IntRange::singleton(i32::MIN).subtract(IntRange::singleton(i32::MIN)),
        Some(IntRange::singleton(0))
    );
    assert!(beyond(IntRange::FULL.multiply(IntRange::singleton(2))));
    assert!(beyond(
        IntRange::singleton(i32::MIN).multiply(IntRange::singleton(-1))
    ));
    assert_eq!(
        IntRange::singleton(i64::MAX).checked_add(IntRange::singleton(1)),
        None
    );
    assert_eq!(
        IntRange::singleton(i64::MAX).multiply(IntRange::singleton(2)),
        None
    );
    assert_eq!(
        IntRange { min: -3, max: 2 }.multiply(IntRange { min: -4, max: 5 }),
        Some(IntRange { min: -15, max: 12 })
    );
}

#[test]
fn small_interval_operations_contain_every_pointwise_result() {
    for a in -8..=8 {
        for b in a..=8 {
            for c in -8..=8 {
                for d in c..=8 {
                    let left = IntRange { min: a, max: b };
                    let right = IntRange { min: c, max: d };
                    for x in a..=b {
                        for y in c..=d {
                            assert!(
                                left.multiply(right)
                                    .unwrap()
                                    .contains(IntRange::singleton(x * y))
                            );
                            assert!(
                                left.checked_add(right)
                                    .unwrap()
                                    .contains(IntRange::singleton(x + y))
                            );
                            assert!(
                                left.subtract(right)
                                    .unwrap()
                                    .contains(IntRange::singleton(x - y))
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn widening_contains_the_join_and_settles_at_int32_in_finitely_many_steps() {
    let start = IntRange::singleton(0);
    let mut range = start;
    for step in 1..=i64::from(WIDENING_ROUNDS) * 2 {
        let next = range.widen(IntRange { min: 0, max: step });
        assert!(next.contains(range.join(IntRange { min: 0, max: step })));
        range = next;
    }
    assert_eq!(range, IntRange::NON_NEGATIVE);
    assert_eq!(range.widen(IntRange { min: -1, max: 0 }), IntRange::FULL);
    assert_eq!(IntRange::FULL.widen(start), IntRange::FULL);
}

#[test]
fn an_integer_word_and_its_number_agree_within_the_exact_span_and_rounding_is_monotone() {
    assert_eq!(IntRange::EXACT.rounded(), IntRange::EXACT);
    assert!(IntRange::EXACT.contains(IntRange::singleton(
        crate::bytecode::MAX_ARRAY_LENGTH as i64
    )));
    assert!(IntRange::WORD.contains(IntRange::WORD.rounded()));
    let beyond = IntRange {
        min: -(1 << 60) - 1,
        max: (1 << 60) + 1,
    };
    assert!(
        beyond
            .rounded()
            .contains(IntRange::singleton((1_i64 << 59) + 3))
    );
    for value in [
        beyond.min,
        -(1 << 57) - 5,
        1 << 53 | 1,
        (1 << 55) + 3,
        beyond.max,
    ] {
        let number = value as f64 as i64;
        assert!(
            IntRange {
                min: value.min(number),
                max: value.max(number)
            }
            .rounded()
            .contains(IntRange::singleton(number))
        );
    }
    let odd = IntRange::singleton((1_i64 << 53) + 1);
    assert_eq!(
        odd.rounded(),
        IntRange::singleton(1_i64 << 53),
        "ties round to even"
    );
}

#[test]
fn a_range_that_leaves_int32_widens_to_the_word_span_and_no_further() {
    let past = IntRange {
        min: 0,
        max: i64::from(i32::MAX) + 1,
    };
    assert_eq!(
        IntRange::FULL.widen(past),
        IntRange {
            min: IntRange::FULL.min,
            max: IntRange::WORD.max
        }
    );
    let beyond = IntRange {
        min: IntRange::FULL.min - 1,
        max: 0,
    };
    assert_eq!(
        IntRange::FULL.widen(beyond),
        IntRange {
            min: IntRange::WORD.min,
            max: IntRange::FULL.max
        }
    );
    let word = IntRange {
        min: IntRange::WORD.min,
        max: IntRange::WORD.max,
    };
    assert_eq!(word.widen(IntRange::singleton(0)), word);
}

#[test]
fn zero_fill_shift_by_a_known_count_encloses_every_uint32_outcome() {
    let ranges = [
        IntRange { min: -3, max: 2 },
        IntRange { min: 0, max: 9 },
        IntRange { min: -40, max: -1 },
    ];
    for left in ranges {
        for shift in 1..32_i64 {
            let range = left
                .shift_right_unsigned(IntRange::singleton(shift))
                .expect("nonzero shift");
            assert!(range.fits_int32());
            for x in left.min.max(i32::MIN.into())..=left.max.min(i32::MAX.into()) {
                let result = (x as i32 as u32 >> shift) as i64;
                assert!(
                    range.contains(IntRange::singleton(result)),
                    "{x} >>> {shift}"
                );
            }
        }
    }
    assert!(
        IntRange::FULL
            .shift_right_unsigned(IntRange::singleton(0))
            .is_none()
    );
    assert!(
        IntRange::FULL
            .shift_right_unsigned(IntRange { min: 1, max: 2 })
            .is_none()
    );
}
