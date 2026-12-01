//! Backtracking matcher tests: ascii masks.

use super::*;

/// A ranges test's derived ASCII mask: the units its per-unit test admits.
#[test]
fn ranges_ascii_mask_matches_each_unit() {
    let cases: [&[(u32, u32)]; 5] = [
        &[],
        &[(0, 0)],
        &[(0x30, 0x39), (0x41, 0x5a), (0x61, 0x7a)],
        &[(0x7f, 0x7f), (0x80, 0x10ffff)],
        &[(0x20, 0x2000)],
    ];
    for ranges in cases {
        for negative in [false, true] {
            let beyond = Beyond::Ranges {
                ranges: ranges.into(),
                negative,
            };
            let each = (0..ASCII_UNITS)
                .filter(|value| beyond.matches(*value))
                .fold(0u128, |bits, value| bits | 1 << value);
            assert_eq!(beyond.ascii_mask(), each, "{ranges:?} negative={negative}");
        }
    }
}

/// A case-folded literal's derived ASCII mask: the units its per-unit test admits, for
/// literals that fold with ASCII letters (the Kelvin sign, long s) and others.
#[test]
fn literal_ascii_mask_matches_each_unit() {
    const LITERALS_CHECKED: u32 = 0x2200;
    for value in 0..LITERALS_CHECKED {
        for unicode in [false, true] {
            let beyond = Beyond::Literal { value, unicode };
            let each = (0..ASCII_UNITS)
                .filter(|unit| beyond.matches(*unit))
                .fold(0u128, |bits, unit| bits | 1 << unit);
            assert_eq!(beyond.ascii_mask(), each, "{value:#x} unicode={unicode}");
        }
    }
}

/// A class test's derived ASCII mask: the units its per-unit test admits, for each class
/// kind, negation and flag set, over characters (some folding with ASCII letters),
/// ranges, escapes and a nested class.
#[test]
fn class_ascii_mask_matches_each_unit() {
    use super::super::ClassKind;
    for kind in [
        ClassKind::Union,
        ClassKind::Intersection,
        ClassKind::Subtraction,
    ] {
        for take in 0..=mask_items().len() {
            for negative in [false, true] {
                for ignore_case in [false, true] {
                    for unicode in [false, true] {
                        let class = super::super::ClassExpr {
                            negative,
                            kind,
                            items: mask_items().into_iter().skip(take % 3).take(take).collect(),
                        };
                        let beyond = Beyond::Class {
                            class: Box::new(class),
                            ignore_case,
                            unicode,
                        };
                        let each = (0..ASCII_UNITS)
                            .filter(|unit| beyond.matches(*unit))
                            .fold(0u128, |bits, unit| bits | 1 << unit);
                        assert_eq!(
                            beyond.ascii_mask(),
                            each,
                            "take={take} negative={negative} i={ignore_case} u={unicode}"
                        );
                    }
                }
            }
        }
    }
}
