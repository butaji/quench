//! Tests of the word encodings.

use super::*;

const ALL: [Repr; 10] = [
    Repr::Never,
    Repr::I32,
    Repr::I64,
    Repr::F64,
    Repr::Bool,
    Repr::Nil,
    Repr::Str,
    Repr::Ref,
    Repr::Func,
    Repr::Any,
];

/// Boxes, round trips through the stored bits, and checks the exact word comes back.
fn assert_round_trip(repr: Repr, w: Word) {
    let b = try_box(repr, w).unwrap_or_else(|| panic!("{repr:?} {w:?} must box"));
    let stored = Boxed::from_bits(b.to_bits());
    assert_eq!(unbox(stored), (repr, w), "{repr:?} {w:?}");
}

fn word_samples() -> Vec<(Repr, Word)> {
    let mut out = Vec::new();
    for i in [0, 1, -1, 42, -42, SMALL_INT_MIN, SMALL_INT_MAX] {
        out.push((Repr::I64, Word::from_i64(i)));
    }
    for i in [i32::MIN, i32::MAX, 0, -1] {
        out.push((Repr::I32, Word::from_i64(i64::from(i))));
    }
    for x in [
        0.0,
        -0.0,
        1.5,
        -1.5,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::MAX,
        f64::MIN,
        f64::MIN_POSITIVE,
        f64::from_bits(1),
        -f64::from_bits(1),
    ] {
        out.push((Repr::F64, Word::from_f64(x)));
    }
    for b in [false, true] {
        out.push((Repr::Bool, Word::from_bool(b)));
    }
    out.push((Repr::Nil, Word::NIL));
    for index in [0, 1, 12345, u32::MAX] {
        out.push((Repr::Str, Word::from_ref(index)));
        out.push((Repr::Ref, Word::from_ref(index)));
        out.push((Repr::Func, Word::from_ref(index)));
    }
    out
}

fn boxed_samples() -> Vec<Boxed> {
    word_samples()
        .into_iter()
        .filter_map(|(repr, w)| try_box(repr, w))
        .collect()
}

#[test]
fn raw_words_read_back() {
    for i in [i64::MIN, -1, 0, i64::MAX] {
        assert_eq!(Word::from_i64(i).as_i64(), i);
    }
    let nan = f64::from_bits(0xFFF8_0000_0000_0001);
    assert_eq!(Word::from_f64(nan).to_bits(), nan.to_bits());
    assert!(Word::from_f64(nan).as_f64().is_nan());
    assert!(Word::from_bool(true).as_bool());
    assert!(!Word::from_bool(false).as_bool());
    assert_eq!(Word::from_bool(true).to_bits(), 1);
    assert_eq!(Word::from_ref(7).as_ref(), 7);
    assert_eq!(Word::NIL, Word::from_bits(0));
    assert_eq!(Word::from_bits(9).to_bits(), 9);
}

#[test]
fn every_repr_round_trips() {
    for (repr, w) in word_samples() {
        if repr == Repr::F64 && w.as_f64().is_nan() {
            continue;
        }
        assert_round_trip(repr, w);
    }
}

#[test]
fn small_int_bounds_are_48_bits() {
    assert_round_trip(Repr::I64, Word::from_i64(SMALL_INT_MIN));
    assert_round_trip(Repr::I64, Word::from_i64(SMALL_INT_MAX));
    assert!(try_box(Repr::I64, Word::from_i64(SMALL_INT_MAX + 1)).is_none());
    assert!(try_box(Repr::I64, Word::from_i64(SMALL_INT_MIN - 1)).is_none());
    assert!(try_box(Repr::I64, Word::from_i64(i64::MAX)).is_none());
    assert!(try_box(Repr::I64, Word::from_i64(i64::MIN)).is_none());
}

#[test]
fn i32_always_boxes_in_range() {
    for i in [i32::MIN, i32::MAX] {
        assert_round_trip(Repr::I32, Word::from_i64(i64::from(i)));
    }
    assert!(try_box(Repr::I32, Word::from_i64(i64::from(i32::MAX) + 1)).is_none());
}

#[test]
fn doubles_keep_their_bits() {
    for x in [
        0.0,
        -0.0,
        1.5,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::from_bits(1),
    ] {
        let (repr, w) = unbox(try_box(Repr::F64, Word::from_f64(x)).expect("double boxes"));
        assert_eq!((repr, w.to_bits()), (Repr::F64, x.to_bits()));
    }
}

#[test]
fn every_nan_canonicalizes() {
    let nans = [
        f64::NAN,
        -f64::NAN,
        f64::from_bits(0xFFF8_0000_0000_0000),
        f64::from_bits(0xFFF0_0000_0000_0001),
        f64::from_bits(0x7FF0_0000_0000_0001),
    ];
    for nan in nans {
        let b = try_box(Repr::F64, Word::from_f64(nan)).expect("NaN boxes");
        assert_eq!(unbox(b), (Repr::F64, Word::from_bits(NAN_CANON)));
    }
}

#[test]
fn no_double_collides_with_a_tag() {
    for tag in [
        TAG_INT, TAG_I32, TAG_BOOL, TAG_NIL, TAG_STR, TAG_REF, TAG_FUNC,
    ] {
        for payload in [0, 1, PAYLOAD_MASK] {
            let bits = tagged(tag, payload);
            assert!(
                f64::from_bits(bits).is_nan(),
                "tagged {bits:#x} must be a NaN"
            );
            assert_ne!(Boxed::from_bits(bits).repr(), Repr::F64, "tag {tag}");
        }
    }
    for nan in [
        f64::from_bits(TAG_PREFIX),
        f64::from_bits(TAG_PREFIX | PAYLOAD_MASK),
    ] {
        let b = try_box(Repr::F64, Word::from_f64(nan)).expect("NaN boxes");
        assert_eq!(unbox(b), (Repr::F64, Word::from_bits(NAN_CANON)));
    }
}

#[test]
fn tagged_reprs_round_trip_and_reject_wide_words() {
    assert_round_trip(Repr::Bool, Word::from_bool(true));
    assert_round_trip(Repr::Nil, Word::NIL);
    assert!(try_box(Repr::Bool, Word::from_bits(2)).is_none());
    assert!(try_box(Repr::Nil, Word::from_bits(1)).is_none());
    for repr in [Repr::Str, Repr::Ref, Repr::Func] {
        assert!(try_box(repr, Word::from_bits(u64::from(u32::MAX) + 1)).is_none());
    }
}

#[test]
fn never_and_any_have_no_box() {
    assert!(try_box(Repr::Never, Word::NIL).is_none());
    assert!(try_box(Repr::Any, Word::NIL).is_none());
}

#[test]
fn boxed_repr_names_the_tag() {
    assert_eq!(
        try_box(Repr::I64, Word::from_i64(5)).map(Boxed::repr),
        Some(Repr::I64)
    );
    assert_eq!(
        try_box(Repr::I32, Word::from_i64(5)).map(Boxed::repr),
        Some(Repr::I32)
    );
    assert_eq!(
        try_box(Repr::F64, Word::from_f64(1.0)).map(Boxed::repr),
        Some(Repr::F64)
    );
    assert_eq!(
        try_box(Repr::Func, Word::from_ref(0)).map(Boxed::repr),
        Some(Repr::Func)
    );
}

#[test]
fn fits_follows_the_lattice() {
    let int = try_box(Repr::I64, Word::from_i64(5)).expect("small int");
    let wide = try_box(Repr::I64, Word::from_i64(1 << 40)).expect("48-bit int");
    let double = try_box(Repr::F64, Word::from_f64(1.5)).expect("double");
    assert!(fits(Repr::I32, int));
    assert!(fits(Repr::I64, int));
    assert!(!fits(Repr::F64, int));
    assert!(!fits(Repr::I32, wide));
    assert!(fits(Repr::I64, wide));
    assert!(fits(Repr::F64, double));
    assert!(!fits(Repr::I64, double));
}

#[test]
fn fits_is_monotone_and_bounded_by_any_and_never() {
    for b in boxed_samples() {
        for r1 in ALL {
            assert!(fits(Repr::Any, b));
            assert!(!fits(Repr::Never, b));
            for r2 in ALL {
                if r1.le(r2) && fits(r1, b) {
                    assert!(fits(r2, b), "{r1:?} ⊑ {r2:?} with {b:?}");
                }
            }
        }
    }
}

#[test]
fn i32_fit_is_the_i32_range() {
    let max = try_box(Repr::I64, Word::from_i64(i64::from(i32::MAX))).expect("box");
    let past = try_box(Repr::I64, Word::from_i64(i64::from(i32::MAX) + 1)).expect("box");
    assert!(fits(Repr::I32, max));
    assert!(!fits(Repr::I32, past));
}
