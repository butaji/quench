//! Raw and boxed words: the encodings a block of a proven representation stores.
//!
//! A `Word` is the bit pattern of a value whose representation the block proves: an `i64`,
//! `f64` bits, a 0/1 bool, or a `u32` reference index. A `Boxed` is the word of a slot whose
//! representation is `Repr::Any`. A double keeps its bits (NaN canonicalized); every other value
//! lives in the negative quiet-NaN space, as a 3-bit tag and a 48-bit payload. The canonical NaN
//! is positive, so no tagged pattern is ever a double.

use crate::repr::lattice::Repr;

/// The raw word of a value whose representation is proven.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct Word(u64);

/// The word of a slot whose representation is `Repr::Any`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct Boxed(u64);

const FALSE_BITS: u64 = 0;
const TRUE_BITS: u64 = 1;

const SIGN_BIT: u64 = 1 << 63;
/// Exponent all ones with the quiet bit set: the NaN space.
const QUIET_NAN: u64 = 0x7FF8_0000_0000_0000;
/// The only NaN a box holds.
const NAN_CANON: u64 = QUIET_NAN;
/// A boxed word with this prefix is tagged; a double never has it once NaNs are canonical.
const TAG_PREFIX: u64 = SIGN_BIT | QUIET_NAN;

const PAYLOAD_BITS: u32 = 48;
const PAYLOAD_MASK: u64 = (1 << PAYLOAD_BITS) - 1;
const TAG_SHIFT: u32 = PAYLOAD_BITS;
const TAG_MASK: u64 = 0b111;
const SIGN_EXTEND_SHIFT: u32 = u64::BITS - PAYLOAD_BITS;
const SMALL_INT_MIN: i64 = -(1 << (PAYLOAD_BITS - 1));
const SMALL_INT_MAX: i64 = (1 << (PAYLOAD_BITS - 1)) - 1;

const TAG_INT: u64 = 0;
const TAG_I32: u64 = 1;
const TAG_BOOL: u64 = 2;
const TAG_NIL: u64 = 3;
const TAG_STR: u64 = 4;
const TAG_REF: u64 = 5;
const TAG_FUNC: u64 = 6;
/// Tag `0b111` is never produced.
const TAG_UNUSED: u64 = 7;

impl Word {
    /// The nil word.
    pub const NIL: Self = Self(0);

    #[must_use]
    pub const fn from_bits(bits: u64) -> Self {
        Self(bits)
    }

    #[must_use]
    pub const fn to_bits(self) -> u64 {
        self.0
    }

    #[must_use]
    pub const fn from_i64(value: i64) -> Self {
        Self(value as u64)
    }

    #[must_use]
    pub const fn as_i64(self) -> i64 {
        self.0 as i64
    }

    /// Stores the double's raw bits.
    #[must_use]
    pub const fn from_f64(value: f64) -> Self {
        Self(value.to_bits())
    }

    #[must_use]
    pub const fn as_f64(self) -> f64 {
        f64::from_bits(self.0)
    }

    #[must_use]
    pub const fn from_bool(value: bool) -> Self {
        Self(if value { TRUE_BITS } else { FALSE_BITS })
    }

    #[must_use]
    pub const fn as_bool(self) -> bool {
        self.0 != FALSE_BITS
    }

    /// A heap reference: an index into the block's table, not a pointer.
    #[must_use]
    pub const fn from_ref(index: u32) -> Self {
        Self(index as u64)
    }

    #[must_use]
    pub const fn as_ref(self) -> u32 {
        self.0 as u32
    }
}

impl Boxed {
    #[must_use]
    pub const fn from_bits(bits: u64) -> Self {
        Self(bits)
    }

    #[must_use]
    pub const fn to_bits(self) -> u64 {
        self.0
    }

    /// The representation of the boxed value: `I64` for a tagged integer, `I32` for an
    /// `i32`-tagged one, `F64` for a double.
    #[must_use]
    pub fn repr(self) -> Repr {
        unbox(self).0
    }
}

/// A word with no box: a 48-bit payload cannot hold it (an `I64` beyond 48 bits, a bool word
/// other than 0/1, a reference index above `u32`, or `Never`). It is refused rather than stored
/// inexactly. The new core does not yet allocate big integers as heap cells, so such values
/// cannot live in an `Any` slot until that exists; the caller receives the repr and bits to act on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unboxable {
    pub repr: Repr,
    pub bits: u64,
}

/// Boxes a word of a proven representation. `None` when the word does not fit the box: an
/// integer outside 48 bits, a bool word other than 0/1, a reference index above `u32`. `Never`
/// and `Any` have no box: `Any` words are already boxed.
#[must_use]
pub fn try_box(repr: Repr, w: Word) -> Option<Boxed> {
    if repr == Repr::F64 {
        return Some(Boxed(canonical_f64(w.as_f64())));
    }
    let (tag, fits) = tag_and_fit(repr, w)?;
    fits.then(|| Boxed(tagged(tag, w.to_bits())))
}

/// Unboxes to the representation and raw word. Exact inverse of `try_box`, except that a
/// non-canonical NaN comes back as the canonical one.
#[must_use]
pub fn unbox(b: Boxed) -> (Repr, Word) {
    let bits = b.0;
    if bits & TAG_PREFIX != TAG_PREFIX {
        return (Repr::F64, Word(bits));
    }
    let payload = bits & PAYLOAD_MASK;
    match (bits >> TAG_SHIFT) & TAG_MASK {
        TAG_INT => (Repr::I64, Word::from_i64(sign_extend(payload))),
        TAG_I32 => (Repr::I32, Word::from_i64(sign_extend(payload))),
        TAG_BOOL => (Repr::Bool, Word(payload)),
        TAG_NIL => (Repr::Nil, Word::NIL),
        TAG_STR => (Repr::Str, Word(payload)),
        TAG_REF => (Repr::Ref, Word(payload)),
        TAG_FUNC => (Repr::Func, Word(payload)),
        _ => unreachable!("tag {TAG_UNUSED} is never boxed"),
    }
}

/// Whether a boxed value satisfies a proven representation: the edge where untyped values
/// enter typed code. The value's narrowest representation must be below `repr` in the lattice.
#[must_use]
pub fn fits(repr: Repr, b: Boxed) -> bool {
    narrowest(b).le(repr)
}

/// The least representation a boxed value satisfies: an integer within `i32` range is `I32`.
fn narrowest(b: Boxed) -> Repr {
    match unbox(b) {
        (Repr::I64, w) if i32::try_from(w.as_i64()).is_ok() => Repr::I32,
        (repr, _) => repr,
    }
}

/// The tag of a tagged representation, and whether the raw word fits its payload.
fn tag_and_fit(repr: Repr, w: Word) -> Option<(u64, bool)> {
    let int = w.as_i64();
    let bits = w.to_bits();
    match repr {
        Repr::I64 => Some((TAG_INT, (SMALL_INT_MIN..=SMALL_INT_MAX).contains(&int))),
        Repr::I32 => Some((TAG_I32, i32::try_from(int).is_ok())),
        Repr::Bool => Some((TAG_BOOL, bits <= TRUE_BITS)),
        Repr::Nil => Some((TAG_NIL, w == Word::NIL)),
        Repr::Str => Some((TAG_STR, u32::try_from(bits).is_ok())),
        Repr::Ref => Some((TAG_REF, u32::try_from(bits).is_ok())),
        Repr::Func => Some((TAG_FUNC, u32::try_from(bits).is_ok())),
        Repr::F64 | Repr::Never | Repr::Any => None,
    }
}

fn canonical_f64(value: f64) -> u64 {
    if value.is_nan() {
        NAN_CANON
    } else {
        value.to_bits()
    }
}

const fn tagged(tag: u64, payload: u64) -> u64 {
    TAG_PREFIX | (tag << TAG_SHIFT) | (payload & PAYLOAD_MASK)
}

fn sign_extend(payload: u64) -> i64 {
    ((payload << SIGN_EXTEND_SHIFT) as i64) >> SIGN_EXTEND_SHIFT
}

#[cfg(test)]
mod tests {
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
}
