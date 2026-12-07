use std::fmt;

// The encoding core (tags, handle bits, narrow layout) is one file shared with the stencils.
pub use crate::staged::value_encoding::*;

mod distinct_heap;
#[path = "value/heap_handles.rs"]
mod heap_handles;
#[path = "value/numbers.rs"]
mod numbers;
pub(crate) use distinct_heap::DistinctHeapPair;
mod number_conversion;
pub use crate::vm::operations::WORD32_SHIFT_MASK;
// Widened as its source is: under the feature only.
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
pub(crate) use number_conversion::EXACT_I64_TRUNCATION_LIMIT;
use number_conversion::truncate_to_i32;
pub(crate) use number_conversion::{exact_int32, exact_uint32};
pub use number_conversion::{number_to_i32, number_to_u32, number_to_uint8_clamp};

/// The table `NARROW_UPPER_WORDS` sits in at a fixed address, which compiled code indexes by code.
static NARROW_UPPER_WORD_TABLE: [u64; NARROW_LOOKUP_CODES] = NARROW_UPPER_WORDS;

/// The narrow-value facts compiled code decodes an inline property slot with (`NarrowLayout`'s
/// constants live in `staged::value_encoding`): the runtime's own table reads.
impl NarrowLayout {
    /// Only codes selected by the decoder belong in a native image.
    pub(crate) fn decode_words() -> &'static [u64] {
        &NARROW_UPPER_WORD_TABLE[..=Self::CODE_MASK as usize]
    }

    /// The address of the upper words by code, which lives as long as the process.
    #[inline(always)]
    pub fn upper_words() -> *const u64 {
        NARROW_UPPER_WORD_TABLE.as_ptr()
    }
}

impl Value {
    #[quench_macros::test_visible]
    /// This value as a narrow value, when it has one.
    #[inline(always)]
    pub(crate) fn to_narrow(self) -> Option<u32> {
        let upper = self.0 & !LOWER_WORD;
        let lower = self.0 as u32;
        if upper == TAG_INT {
            return Self::narrow_integer(lower as i32);
        }
        if self.0 == TAG_NULL {
            return Some(NULL_NARROW);
        }
        // The code of the value's tag plus its family bits; only an upper word the code names
        // exactly is narrow, which also rejects numbers and family bits on a constant.
        let tag = (self.0 >> TAG_SHIFT).wrapping_sub(FIRST_TAG >> TAG_SHIFT) as usize;
        let base = *NARROW_TAG_CODES.get(tag)?;
        let code = base + ((self.0 & HEAP_FAMILY_BITS) >> HEAP_FAMILY_SHIFT) as usize;
        (NARROW_UPPER_WORDS[code] == upper && lower >> NARROW_INDEX_BITS == 0)
            .then_some(lower << NARROW_INDEX_SHIFT | (code as u32) << NARROW_CODE_SHIFT)
    }

    /// The narrow form of the integer `integer`, when it has one (`to_narrow`).
    #[inline(always)]
    pub(crate) fn narrow_integer(integer: i32) -> Option<u32> {
        let limit = 1i32 << (NARROW_INTEGER_BITS - 1);
        (-limit..limit)
            .contains(&integer)
            .then_some(((integer as u32) << NARROW_CODE_SHIFT) | NARROW_INTEGER_FLAG)
    }

    /// `to_narrow`, testing a direct object handle first: a new object's values
    /// (`Object::pack_inline`) are mostly references, where field stores, which test an
    /// integer first, keep `to_narrow`.
    #[inline(always)]
    pub(crate) fn to_narrow_reference(self) -> Option<u32> {
        if self.0 & !LOWER_WORD != DIRECT_OBJECT_UPPER {
            // `null`, a list's end, the other common value of a new object's field, takes
            // `to_narrow`'s first test past the integer's.
            return self.to_narrow();
        }
        let lower = self.0 as u32;
        (lower >> NARROW_INDEX_BITS == 0)
            .then_some(lower << NARROW_INDEX_SHIFT | DIRECT_OBJECT_NARROW_CODE << NARROW_CODE_SHIFT)
    }

    /// Whether `narrow` packs a heap reference (`is_heap`), read from its code alone: heap
    /// families take the codes below `NARROW_HEAP_FAMILIES`, constants the codes above.
    #[inline(always)]
    pub(crate) fn narrow_is_heap(narrow: u32) -> bool {
        narrow & NARROW_INTEGER_FLAG == 0
            && (narrow >> NARROW_CODE_SHIFT) & ((1 << NARROW_CODE_BITS) - 1)
                < NARROW_HEAP_FAMILIES as u32
    }

    #[quench_macros::test_visible]
    /// The value `narrow` packs (`to_narrow`).
    #[inline(always)]
    pub(crate) fn from_narrow(narrow: u32) -> Self {
        if narrow & NARROW_INTEGER_FLAG != 0 {
            return Self::integer((narrow as i32) >> NARROW_CODE_SHIFT);
        }
        let code = (narrow >> NARROW_CODE_SHIFT) as usize & ((1 << NARROW_CODE_BITS) - 1);
        Self(NARROW_UPPER_WORDS[code] | u64::from(narrow >> NARROW_INDEX_SHIFT))
    }
}

#[quench_macros::test_visible]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HeapReference {
    LegacySlot(u32),
    ObjectRecord(u32),
    ArrayRecord(u32),
    FunctionRecord(u32),
    PromiseRecord(u32),
    AwaitRecord(u32),
    /// A Wasm vector's bytes (`Heap::alloc_v128`).
    V128Record(u32),
    /// An environment (`Heap::alloc_environment`).
    EnvironmentRecord(u32),
    IteratorRecord(u32),
    StringRecord(u32),
    /// A Symbol's data (`Heap::alloc_symbol`).
    SymbolRecord(u32),
    /// A Map or a Set (`Heap::alloc_map`, `Heap::alloc_set`).
    CollectionRecord(u32),
    /// A Wasm GC struct or array (`Heap::alloc_wasm_gc`), whose head holds its payload.
    WasmGcRecord(u32),
}

#[cfg(feature = "profile-aggregate")]
#[derive(Clone, Copy)]
#[repr(usize)]
pub(crate) enum ProfileKind {
    Undefined,
    Null,
    Boolean,
    Integer,
    Double,
    Heap,
}

#[cfg(feature = "profile-aggregate")]
impl ProfileKind {
    pub(crate) const COUNT: usize = Self::Heap as usize + 1;
    pub(crate) const NAMES: [&'static str; Self::COUNT] =
        ["undefined", "null", "boolean", "integer", "double", "heap"];
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct Value(u64);

/// The integer tag as a value. Interpreter code that keeps it in a machine
/// register (passing it along like any other argument) encodes an integer
/// with one bitwise or instead of first materializing the tag constant.
#[derive(Clone, Copy)]
#[repr(transparent)]
pub struct IntegerEncoding(u64);

impl IntegerEncoding {
    pub const TAG: Self = Self(TAG_INT);

    #[inline(always)]
    pub fn encode(self, value: i32) -> Value {
        Value(self.0 | u64::from(value as u32))
    }
}

/// Two operands classified by one pass over their tags: both int32, both Numbers (an int32 widened), or not both Numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NumericPair {
    Ints(i32, i32),
    Numbers(f64, f64),
    Other,
}

impl NumericPair {
    /// Both operands as doubles: an int32 widened (exact), a double as it is. `None` for
    /// `Other`, whose operands are not both Numbers. Matches `number_pair` on the same operands.
    #[inline(always)]
    pub(crate) fn as_doubles(self) -> Option<(f64, f64)> {
        match self {
            Self::Ints(left, right) => Some((f64::from(left), f64::from(right))),
            Self::Numbers(left, right) => Some((left, right)),
            Self::Other => None,
        }
    }
}

impl Value {
    pub const UNDEFINED: Self = Self(TAG_UNDEFINED);
    pub const NULL: Self = Self(TAG_NULL);
    pub const FALSE: Self = Self(TAG_BOOL);
    pub const TRUE: Self = Self(TAG_TRUE);

    /// The Boolean `value`.
    #[inline(always)]
    pub const fn boolean(value: bool) -> Self {
        if value { Self::TRUE } else { Self::FALSE }
    }
    pub const DELETED: Self = Self(TAG_DELETED);
    /// The canonical NaN `number` stores every NaN as.
    pub(crate) const NAN: Self = Self(CANONICAL_NAN);
    /// An activation's `arguments` binding whose object does not exist yet
    /// (`CallPlan::forwards_arguments`). Not a heap reference, and distinct from every value a
    /// guest operation produces.
    pub const UNMATERIALIZED_ARGUMENTS: Self = Self(TAG_DELETED | 1);

    /// An environment slot that shares its owner environment's slot of the same index
    /// (`EnvironmentSlot::shared`): a `TAG_DELETED` payload of `SHARED_ENVIRONMENT_SLOT_BIT`
    /// and the owner's heap payload, which no guest operation produces.
    pub(crate) fn shared_environment_slot(owner: Self) -> Self {
        debug_assert!(owner.is_heap() && owner.0 & SHARED_ENVIRONMENT_SLOT_BIT == 0);
        Self(TAG_DELETED | SHARED_ENVIRONMENT_SLOT_BIT | (owner.0 & PAYLOAD_MASK))
    }

    /// A slot index or length inside a sparse environment's slot storage
    /// (`EnvironmentSlots`): a `TAG_DELETED` payload of `ENVIRONMENT_INDEX_BIT` and the number,
    /// which no guest operation produces.
    pub(crate) fn environment_index(index: u32) -> Self {
        Self(TAG_DELETED | ENVIRONMENT_INDEX_BIT | u64::from(index))
    }

    /// How the `environment_index` word `self` orders against the number `index`: the
    /// number fills the low payload bits under one fixed tag, so the words order as their
    /// numbers do and a search needs no decoding.
    #[inline(always)]
    pub(crate) fn cmp_environment_index(self, index: u32) -> std::cmp::Ordering {
        debug_assert!(self.as_environment_index().is_some());
        self.0.cmp(&Self::environment_index(index).0)
    }

    /// The number of an `environment_index`.
    #[inline(always)]
    pub(crate) fn as_environment_index(self) -> Option<u32> {
        (self.0 & (TAG_MASK | ENVIRONMENT_INDEX_BIT) == TAG_DELETED | ENVIRONMENT_INDEX_BIT)
            .then_some(self.0 as u32)
    }

    /// A call-only closure of `function` over `environment`, made without a function object
    /// (`Function::prototype_unobservable` names the functions whose closure value only ever
    /// reaches a binding read as a callee): the environment's record reference with the
    /// function id in the payload bits between the record index and the reference family, which
    /// no other heap value sets. The collector reads it as the environment it names; a call
    /// enters `function` of the running program over that environment, and any other consumer
    /// first makes the real closure (`Vm::known_closure_function`). `None` when the
    /// value is not an environment or the id does not fit.
    #[inline(always)]
    pub fn known_closure(function: u32, environment: Self) -> Option<Self> {
        let fits = function != 0 && u64::from(function) <= KNOWN_CLOSURE_FUNCTION_MASK;
        (fits
            && environment.0 & (TAG_MASK | HEAP_REFERENCE_BITS | KNOWN_CLOSURE_FUNCTION_BITS)
                == TAG_HEAP | DIRECT_ENVIRONMENT_HANDLE_BITS)
            .then(|| Self(environment.0 | (u64::from(function) << KNOWN_CLOSURE_FUNCTION_SHIFT)))
    }

    /// The function id and environment of a `known_closure`.
    #[inline(always)]
    pub fn as_known_closure(self) -> Option<(u32, Self)> {
        let function = (self.0 >> KNOWN_CLOSURE_FUNCTION_SHIFT) & KNOWN_CLOSURE_FUNCTION_MASK;
        (self.0 & (TAG_MASK | HEAP_REFERENCE_BITS) == TAG_HEAP | DIRECT_ENVIRONMENT_HANDLE_BITS
            && function != 0)
            .then(|| (function as u32, Self(self.0 & !KNOWN_CLOSURE_FUNCTION_BITS)))
    }

    /// The owner environment of a `shared_environment_slot`.
    /// An environment slot word's edge for a collection, branch-free: the owner a shared
    /// slot names, else the word itself; and whether that edge is a heap value.
    #[inline(always)]
    pub(crate) fn environment_slot_edge(self) -> (Self, bool) {
        // A shared slot is `TAG_DELETED | SHARED_ENVIRONMENT_SLOT_BIT | payload`; its owner is
        // `TAG_HEAP | payload`, one xor away.
        const SHARED_PATTERN: u64 = TAG_DELETED | SHARED_ENVIRONMENT_SLOT_BIT;
        const TO_OWNER: u64 = TAG_DELETED ^ TAG_HEAP ^ SHARED_ENVIRONMENT_SLOT_BIT;
        let shared = self.0 & (TAG_MASK | SHARED_ENVIRONMENT_SLOT_BIT) == SHARED_PATTERN;
        let edge = self.0 ^ (TO_OWNER & (shared as u64).wrapping_neg());
        (Self(edge), edge & TAG_MASK == TAG_HEAP)
    }

    /// Whether this word is a shared environment slot (`shared_environment_slot`).
    #[inline(always)]
    pub(crate) fn is_shared_environment_slot(self) -> bool {
        self.0 & (TAG_MASK | SHARED_ENVIRONMENT_SLOT_BIT)
            == TAG_DELETED | SHARED_ENVIRONMENT_SLOT_BIT
    }
    #[inline(always)]
    pub(crate) fn shared_environment_owner(self) -> Option<Self> {
        (self.0 & (TAG_MASK | SHARED_ENVIRONMENT_SLOT_BIT)
            == TAG_DELETED | SHARED_ENVIRONMENT_SLOT_BIT)
            .then_some(Self(
                TAG_HEAP | (self.0 & PAYLOAD_MASK & !SHARED_ENVIRONMENT_SLOT_BIT),
            ))
    }

    #[inline]
    pub fn is_undefined(self) -> bool {
        self.0 == TAG_UNDEFINED
    }

    #[inline]
    pub fn is_null(self) -> bool {
        self.0 == TAG_NULL
    }

    /// ToNumber where the value alone decides it: a Number, a Boolean, `null` or `undefined`
    /// (the deleted marker reads as `undefined`). `None` for a heap value, whose conversion
    /// reads its cell and may run guest code.
    #[inline(always)]
    pub(crate) fn immediate_number(self) -> Option<f64> {
        if let Some(number) = self.as_number() {
            return Some(number);
        }
        if let Some(value) = self.as_bool() {
            return Some(if value { 1.0 } else { 0.0 });
        }
        if self.is_null() {
            return Some(0.0);
        }
        (self.is_undefined() || self.is_deleted()).then_some(f64::NAN)
    }

    /// ToBoolean where the value alone decides it: Numbers, the primitive tags, and every direct
    /// family but strings, which is never "", 0n or the IsHTMLDDA object (a legacy slot,
    /// `staged::value::may_be_undetectable`). `None` leaves a string or a legacy slot to its cell.
    #[inline(always)]
    pub fn truthiness(self) -> Option<bool> {
        // The common jump operands first, each one compare and no decode: the two booleans, then
        // an int32 (its low word is nonzero). Everything else takes the general test.
        if self.0 == Self::TRUE.0 {
            return Some(true);
        }
        if self.0 == Self::FALSE.0 {
            return Some(false);
        }
        if (self.0 & TAG_MASK) == TAG_INT {
            return Some(self.0 as u32 != 0);
        }
        let (undecided, truthy) = crate::staged::value::tagged_truthiness(
            &mut crate::staged::Concrete::new(std::ptr::null()),
            self.0,
        );
        (!undecided).then_some(truthy)
    }

    #[inline(always)]
    pub fn is_heap(self) -> bool {
        (self.0 & TAG_MASK) == TAG_HEAP
    }

    /// Appends the heap values of `values` to `out`, in order: a branch-free compaction that
    /// writes every value into reserved space and advances past the heap ones only.
    #[inline(always)]
    pub(crate) fn extend_heap_values(out: &mut Vec<Value>, values: &[Value]) {
        out.reserve(values.len());
        let start = out.len();
        let mut kept = 0;
        for &value in values {
            // SAFETY: `kept` never passes the values read so far, so every write lands
            // within the `values.len()` slots reserved past `start`.
            unsafe { out.as_mut_ptr().add(start + kept).write(value) };
            kept += usize::from(value.is_heap());
        }
        // SAFETY: the first `kept` slots past `start` were written above.
        unsafe { out.set_len(start + kept) };
    }

    #[inline]
    pub fn is_deleted(self) -> bool {
        self.0 == TAG_DELETED
    }

    /// Whether this is any `TAG_DELETED` marker: `DELETED`, a shared environment slot, an
    /// environment index or unmaterialized arguments. None is a value a program observes.
    #[inline(always)]
    pub fn is_internal_marker(self) -> bool {
        self.0 & TAG_MASK == TAG_DELETED
    }

    #[inline(always)]
    pub(crate) fn is_tagged(self) -> bool {
        Self::tagged_field((self.0 >> TAG_SHIFT) as u32)
    }

    /// Whether a tag field (`bits >> TAG_SHIFT`) lies in the tag range: one small range test.
    #[inline(always)]
    fn tagged_field(field: u32) -> bool {
        field.wrapping_sub((FIRST_TAG >> TAG_SHIFT) as u32)
            <= ((LAST_TAG - FIRST_TAG) >> TAG_SHIFT) as u32
    }

    #[cfg(feature = "profile-aggregate")]
    pub(crate) fn profile_kind(self) -> ProfileKind {
        if self.is_undefined() {
            ProfileKind::Undefined
        } else if self.is_null() {
            ProfileKind::Null
        } else if self.as_bool().is_some() {
            ProfileKind::Boolean
        } else if self.as_int().is_some() {
            ProfileKind::Integer
        } else if self.as_number().is_some() {
            ProfileKind::Double
        } else {
            ProfileKind::Heap
        }
    }
}

impl fmt::Debug for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(number) = self.as_number() {
            write!(f, "{number}")
        } else if let Some(boolean) = self.as_bool() {
            write!(f, "{boolean}")
        } else if self.is_null() {
            f.write_str("null")
        } else if self.is_undefined() {
            f.write_str("undefined")
        } else {
            write!(f, "heap({})", self.heap_index().unwrap_or_default())
        }
    }
}

#[cfg(test)]
mod tests;
