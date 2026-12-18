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
/// The bits above this (magnitude) are NaN: the exponent is all ones and the mantissa is not zero.
const QUIET_NAN_BOUNDARY: u64 = 0x7FF0_0000_0000_0000;
/// The only NaN a box holds.
const NAN_CANON: u64 = QUIET_NAN;
/// A boxed word with this prefix is tagged; a double never has it once NaNs are canonical.
pub(crate) const TAG_PREFIX: u64 = SIGN_BIT | QUIET_NAN;

pub(crate) const PAYLOAD_BITS: u32 = 48;
pub(crate) const PAYLOAD_MASK: u64 = (1 << PAYLOAD_BITS) - 1;
pub(crate) const TAG_SHIFT: u32 = PAYLOAD_BITS;
pub(crate) const TAG_MASK: u64 = 0b111;
const SIGN_EXTEND_SHIFT: u32 = u64::BITS - PAYLOAD_BITS;
const SMALL_INT_MIN: i64 = -(1 << (PAYLOAD_BITS - 1));
/// The largest integer a `TAG_INT` word holds.
pub const SMALL_INT_MAX: i64 = (1 << (PAYLOAD_BITS - 1)) - 1;

const TAG_INT: u64 = 0;
/// The prefix and tag bits of an integer word: all of a `TAG_INT` word's bits above its payload.
const TAG_FIELD_MASK: u64 = TAG_PREFIX | (TAG_MASK << TAG_SHIFT);
const INT_TAG_FIELD: u64 = TAG_PREFIX | (TAG_INT << TAG_SHIFT);
pub(crate) const TAG_I32: u64 = 1;
const TAG_BOOL: u64 = 2;
pub(crate) const TAG_NIL: u64 = 3;
const TAG_STR: u64 = 4;
pub(crate) const TAG_REF: u64 = 5;
const TAG_FUNC: u64 = 6;
/// A heap object: the kind in the payload's high bits, the index below (see `OBJECT_KIND_SHIFT`).
pub(crate) const TAG_OBJECT: u64 = 7;

/// Object kinds, in bits `OBJECT_KIND_SHIFT..PAYLOAD_BITS` of a `TAG_OBJECT` payload.
const OBJECT_KIND_SHIFT: u32 = 32;
const KIND_SYM: u64 = 0;
const KIND_BIG: u64 = 1;
/// A cell's address: a reference, so a collection can follow it (an integer is not one).
const KIND_CELL: u64 = 2;
const INDEX_MASK: u64 = u32::MAX as u64;
/// The tag bits of a `TAG_REF` word, and of a cell word (tag, then the kind in the payload's high bits).
const REF_TAG_FIELD: u64 = TAG_PREFIX | (TAG_REF << TAG_SHIFT);
const CELL_FIELD: u64 = TAG_PREFIX | (TAG_OBJECT << TAG_SHIFT) | (KIND_CELL << OBJECT_KIND_SHIFT);
const CELL_FIELD_MASK: u64 = TAG_FIELD_MASK | (PAYLOAD_MASK & !INDEX_MASK);
const SYM_FIELD: u64 = TAG_PREFIX | (TAG_OBJECT << TAG_SHIFT) | (KIND_SYM << OBJECT_KIND_SHIFT);
const SYM_FIELD_MASK: u64 = CELL_FIELD_MASK;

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
    /// `i32`-tagged one, `F64` for a double, `Any` for a heap object.
    #[must_use]
    pub fn repr(self) -> Repr {
        unbox(self).0
    }

    /// The nil word: the empty list.
    pub const NIL: Self = Self(tagged(TAG_NIL, 0));

    /// A double's bits, with a NaN canonicalized.
    #[must_use]
    pub fn double(value: f64) -> Self {
        Self(canonical_f64(value))
    }

    /// The word of an integer that fits the 48-bit payload; `None` for a wider one.
    #[must_use]
    pub fn small_int(value: i64) -> Option<Self> {
        Self::int_word(value)
    }

    /// `small_int` made directly: the tag field and the payload, with no generic boxing.
    #[inline(always)]
    #[must_use]
    pub fn int_word(value: i64) -> Option<Self> {
        (SMALL_INT_MIN..=SMALL_INT_MAX).contains(&value).then_some(Self(INT_TAG_FIELD | (value as u64 & PAYLOAD_MASK)))
    }

    /// A byte string, by its index in the heap's string table.
    #[must_use]
    pub const fn string(index: u32) -> Self {
        Self(tagged(TAG_STR, index as u64))
    }

    /// A tuple (immutable list), by its index in the heap's tuple table.
    #[must_use]
    pub const fn tuple(index: u32) -> Self {
        Self(tagged(TAG_REF, index as u64))
    }

    /// A symbol, by its index in the heap's string table (a symbol is its name).
    #[must_use]
    pub const fn sym(index: u32) -> Self {
        Self(object(KIND_SYM, index))
    }

    /// A cell's address, by its index in the heap's cell table.
    #[must_use]
    pub const fn cell(index: u32) -> Self {
        Self(object(KIND_CELL, index))
    }

    /// A closure, by its index in the residual run's closure table.
    #[must_use]
    pub const fn func(index: u32) -> Self {
        Self(tagged(TAG_FUNC, index as u64))
    }

    /// An integer outside the 48-bit payload, by its index in the heap's big-integer table.
    #[must_use]
    pub const fn big(index: u32) -> Self {
        Self(object(KIND_BIG, index))
    }

    /// The integer a `TAG_INT` word holds, read from its tag bits; `None` for any other word.
    #[inline]
    #[must_use]
    pub fn int_value(self) -> Option<i64> {
        let is_int = self.0 & TAG_FIELD_MASK == INT_TAG_FIELD;
        is_int.then(|| sign_extend(self.0 & PAYLOAD_MASK))
    }

    /// The tuple index of a `TAG_REF` word: one compare of its tag bits, no full decode.
    #[inline(always)]
    #[must_use]
    pub fn tuple_index(self) -> Option<u32> {
        (self.0 & TAG_FIELD_MASK == REF_TAG_FIELD).then_some((self.0 & INDEX_MASK) as u32)
    }

    /// The index of a symbol word (`KIND_SYM` object): one compare of its tag and kind bits.
    #[inline(always)]
    #[must_use]
    pub fn sym_index(self) -> Option<u32> {
        (self.0 & SYM_FIELD_MASK == SYM_FIELD).then_some((self.0 & INDEX_MASK) as u32)
    }

    /// The address of a cell word (`KIND_CELL` object): one compare of its tag and kind bits.
    #[inline(always)]
    #[must_use]
    pub fn cell_index(self) -> Option<u32> {
        (self.0 & CELL_FIELD_MASK == CELL_FIELD).then_some((self.0 & INDEX_MASK) as u32)
    }

    /// The integers of two words when both are `TAG_INT` words: one test on the two tag fields
    /// together, which the inline paths of the binary operations take first.
    #[inline(always)]
    #[must_use]
    pub fn int_pair(x: Boxed, y: Boxed) -> Option<(i64, i64)> {
        let miss = ((x.0 & TAG_FIELD_MASK) ^ INT_TAG_FIELD) | ((y.0 & TAG_FIELD_MASK) ^ INT_TAG_FIELD);
        (miss == 0).then(|| (sign_extend(x.0 & PAYLOAD_MASK), sign_extend(y.0 & PAYLOAD_MASK)))
    }

    /// The double a word holds, read from its prefix bits; `None` for a tagged word.
    #[inline]
    #[must_use]
    pub fn double_value(self) -> Option<f64> {
        (self.0 & TAG_PREFIX != TAG_PREFIX).then(|| f64::from_bits(self.0))
    }

    /// The decoded kind of this word.
    #[must_use]
    pub fn shape(self) -> Shape {
        let bits = self.0;
        if bits & TAG_PREFIX != TAG_PREFIX {
            return Shape::Double(f64::from_bits(bits));
        }
        let payload = bits & PAYLOAD_MASK;
        let index = (payload & INDEX_MASK) as u32;
        match (bits >> TAG_SHIFT) & TAG_MASK {
            TAG_INT | TAG_I32 => Shape::Int(sign_extend(payload)),
            TAG_BOOL => Shape::Bool(payload != FALSE_BITS),
            TAG_NIL => Shape::Nil,
            TAG_STR => Shape::Str(index),
            TAG_REF => Shape::Tuple(index),
            TAG_FUNC => Shape::Func(index),
            _ => match payload >> OBJECT_KIND_SHIFT {
                KIND_SYM => Shape::Sym(index),
                KIND_BIG => Shape::Big(index),
                KIND_CELL => Shape::Cell(index),
                _ => Shape::Other,
            },
        }
    }
}

/// What a boxed word holds, decoded. Indexed kinds carry their index in their table.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// An integer in the 48-bit payload (`TAG_INT`; an `i32` tag decodes here too).
    Int(i64),
    Double(f64),
    Bool(bool),
    Nil,
    /// A byte string.
    Str(u32),
    /// A tuple, an immutable list.
    Tuple(u32),
    /// A closure (`TAG_FUNC`), by its index in the residual run's closure table.
    Func(u32),
    /// A symbol, named by the string at the same index.
    Sym(u32),
    /// An integer outside the 48-bit payload.
    Big(u32),
    /// A cell's address, by its index in the heap's cell table.
    Cell(u32),
    /// A heap object of a kind this encoding does not name.
    Other,
}

/// The payload of a heap object word: its kind over its index.
const fn object(kind: u64, index: u32) -> u64 {
    tagged(TAG_OBJECT, (kind << OBJECT_KIND_SHIFT) | index as u64)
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
        TAG_OBJECT => (Repr::Any, Word(payload)),
        _ => unreachable!("a tag is three bits"),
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

/// A NaN is any pattern with an all-ones exponent and a non-zero mantissa, whatever its sign.
fn canonical_f64(value: f64) -> u64 {
    let bits = value.to_bits();
    if bits & !SIGN_BIT > QUIET_NAN_BOUNDARY {
        NAN_CANON
    } else {
        bits
    }
}

const fn tagged(tag: u64, payload: u64) -> u64 {
    TAG_PREFIX | (tag << TAG_SHIFT) | (payload & PAYLOAD_MASK)
}

fn sign_extend(payload: u64) -> i64 {
    ((payload << SIGN_EXTEND_SHIFT) as i64) >> SIGN_EXTEND_SHIFT
}

#[cfg(test)]
mod tests;
