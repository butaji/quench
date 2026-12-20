//! A value is one 64-bit word (NaN boxing). A float is its own bits (NaNs canonicalized to the
//! positive quiet NaN); every other value is a negative quiet NaN whose top 16 bits are its tag and
//! whose low 48 bits are its payload: a 48-bit signed integer, a constant, or a heap address (user
//! space addresses fit in 48 bits). Integers that do not fit in 48 bits live on the heap (`BIGINT`),
//! so Lua's 64-bit integer semantics stay exact while the common case stays unboxed.
//!
//! Every fact about the layout is named here once; nothing else shifts or masks a value.

/// The first index of a list (an array table or a Block): lists are 1-based.
pub const FIRST: i64 = 1;
/// The canonical float NaN: positive, so it never collides with a tag. Floats made from outside
/// (`Value::float`) are canonical; arithmetic stores its result as the hardware made it, so a NaN
/// word is this one with either sign (the x86 default NaN is the negative one): the top 16 bits
/// 0x7FF8 or 0xFFF8, both below `TAG_MIN`, and Lua prints `-nan` for `0/0` as lua5.4 does.
pub const CANON_NAN: u64 = 0x7FF8_0000_0000_0000;
/// The sign bit of a word: set on a NaN word, it is `NAN_WORD`.
pub const SIGN_BIT: u64 = 1 << 63;
/// A NaN word with its sign bit set: `w | SIGN_BIT == NAN_WORD` exactly when w is a NaN word.
pub const NAN_WORD: u64 = CANON_NAN | SIGN_BIT;
/// Bits of the payload.
pub const PAYLOAD_BITS: u32 = 48;
pub const PAYLOAD_MASK: u64 = (1 << PAYLOAD_BITS) - 1;

/// Tags: the top 16 bits of a boxed value. Every tag is above `TAG_MIN`; a float never is.
pub const TAG_MIN: u64 = 0xFFF9;
/// A Block: the payload is a node index of the VM's Block store (`block`), not an address.
pub const TAG_BLOCK: u64 = 0xFFF9;
pub const TAG_CONST: u64 = 0xFFFA;
pub const TAG_STR: u64 = 0xFFFB;
pub const TAG_TABLE: u64 = 0xFFFC;
pub const TAG_FUNC: u64 = 0xFFFD;
pub const TAG_BIGINT: u64 = 0xFFFE;
/// The integer tag is all ones, so two words AND to it exactly when both are integers.
pub const TAG_INT: u64 = 0xFFFF;

#[inline(always)]
const fn boxed(tag: u64, payload: u64) -> u64 {
    (tag << PAYLOAD_BITS) | (payload & PAYLOAD_MASK)
}

/// The smallest and largest integer held unboxed.
pub const INT_MIN: i64 = -(1 << (PAYLOAD_BITS - 1));
pub const INT_MAX: i64 = (1 << (PAYLOAD_BITS - 1)) - 1;

/// The words of the three constants (`Value::NIL`, `FALSE`, `TRUE`).
pub const NIL_BITS: u64 = boxed(TAG_CONST, 0);
pub const FALSE_BITS: u64 = boxed(TAG_CONST, 1);
pub const TRUE_BITS: u64 = boxed(TAG_CONST, 2);

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct Value(pub u64);

impl Value {
    pub const NIL: Value = Value(NIL_BITS);
    pub const FALSE: Value = Value(FALSE_BITS);
    pub const TRUE: Value = Value(TRUE_BITS);

    #[inline(always)]
    pub const fn tag(self) -> u64 {
        self.0 >> PAYLOAD_BITS
    }
    #[inline(always)]
    pub const fn payload(self) -> u64 {
        self.0 & PAYLOAD_MASK
    }

    #[inline(always)]
    pub const fn bool(b: bool) -> Value {
        if b { Self::TRUE } else { Self::FALSE }
    }
    #[inline(always)]
    pub const fn is_nil(self) -> bool {
        self.0 == Self::NIL.0
    }

    #[inline(always)]
    pub const fn is_float(self) -> bool {
        self.tag() < TAG_MIN
    }
    /// An arithmetic result over float words: its own bits. Every float word is canonical or a
    /// NaN word, so a NaN the hardware makes from them is a NaN word too (`CANON_NAN`).
    #[inline(always)]
    pub const fn computed(f: f64) -> Value {
        Value(f.to_bits())
    }
    #[inline(always)]
    pub fn float(f: f64) -> Value {
        Value(if f.is_nan() { CANON_NAN } else { f.to_bits() })
    }
    #[inline(always)]
    pub const fn as_float(self) -> f64 {
        f64::from_bits(self.0)
    }

    /// Whether `i` is held unboxed.
    #[inline(always)]
    pub const fn int_fits(i: i64) -> bool {
        i >= INT_MIN && i <= INT_MAX
    }
    /// An unboxed integer; the caller has checked `int_fits`.
    #[inline(always)]
    pub const fn int(i: i64) -> Value {
        Value(boxed(TAG_INT, i as u64))
    }
    /// The unboxed integer's value: the payload sign-extended from 48 bits.
    #[inline(always)]
    pub const fn as_int(self) -> i64 {
        ((self.0 << (64 - PAYLOAD_BITS)) as i64) >> (64 - PAYLOAD_BITS)
    }
    /// `a + b` (`sub`: `a - b`) of two unboxed integers, when the result is unboxed too. The
    /// payloads are added in the top 48 bits of the word, where the machine's signed overflow is
    /// exactly the 48-bit overflow: a shift each, an add, a branch, a shift back and the tag.
    #[inline(always)]
    pub const fn add_ints(a: Value, b: Value, sub: bool) -> Option<Value> {
        let (x, y) = ((a.0 << (64 - PAYLOAD_BITS)) as i64, (b.0 << (64 - PAYLOAD_BITS)) as i64);
        let (s, o) = if sub { x.overflowing_sub(y) } else { x.overflowing_add(y) };
        if o { None } else { Some(Value(((s >> (64 - PAYLOAD_BITS)) as u64) | (TAG_INT << PAYLOAD_BITS))) }
    }
    /// Both operands unboxed integers: TAG_INT is all ones, so the AND of two tags is TAG_INT
    /// exactly when both are.
    #[inline(always)]
    pub const fn both_int(a: Value, b: Value) -> bool {
        (a.0 & b.0) >> PAYLOAD_BITS == TAG_INT
    }

    /// Node `n` of the VM's Block store.
    #[inline(always)]
    pub const fn block(n: u32) -> Value {
        Value(boxed(TAG_BLOCK, n as u64))
    }

    // Block node indices occupy only the low 32 bits. Higher payloads name
    // transient compiler records, never nodes in the source or residual store.
    const RECORD: u64 = 1 << u32::BITS;

    pub(crate) fn record(id: usize) -> Value {
        Value(boxed(TAG_BLOCK, Self::RECORD + id as u64))
    }

    pub(crate) fn record_id(self) -> Option<usize> {
        (self.is(TAG_BLOCK) && self.payload() >= Self::RECORD).then(|| (self.payload() - Self::RECORD) as usize)
    }

    /// A heap reference: `tag` with the object's address.
    #[inline(always)]
    pub fn ptr<T>(tag: u64, p: *const T) -> Value {
        debug_assert!((p as u64) <= PAYLOAD_MASK);
        Value(boxed(tag, p as u64))
    }
    #[inline(always)]
    pub const fn as_ptr<T>(self) -> *mut T {
        self.payload() as *mut T
    }
    #[inline(always)]
    pub const fn is(self, tag: u64) -> bool {
        self.tag() == tag
    }
}

impl std::fmt::Debug for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.tag() {
            t if t < TAG_MIN => write!(f, "{}", self.as_float()),
            TAG_INT => write!(f, "{}", self.as_int()),
            TAG_CONST => write!(f, "{}", ["nil", "false", "true"].get(self.payload() as usize).unwrap_or(&"?")),
            t => write!(f, "<{t:x}:{:x}>", self.payload()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ints_round_trip_at_the_edges() {
        for i in [0, 1, -1, INT_MIN, INT_MAX, 12345, -98765] {
            assert_eq!(Value::int(i).as_int(), i);
            assert!(Value::int(i).is_int());
        }
        assert!(!Value::int_fits(INT_MAX + 1));
    }

    #[test]
    fn truthiness_and_floats() {
        assert!(!Value::NIL.truthy() && !Value::FALSE.truthy());
        assert!(Value::TRUE.truthy() && Value::int(0).truthy() && Value::float(0.0).truthy());
        assert!(Value::float(f64::NAN).is_float() && Value::float(-1.5).is_float());
        assert!(!Value::int(3).is_float() && !Value::NIL.is_float());
        assert!(Value::both_int(Value::int(1), Value::int(-2)));
        assert!(!Value::both_int(Value::int(1), Value::float(2.0)));
        assert!(!Value::both_int(Value::int(1), Value::NIL));
    }
}
