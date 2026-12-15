// The value encoding: the tags of a NaN-boxed word, the handle bits of the heap record families, and
// the narrow form an inline property slot packs a value into. Bit encodings and the tables they index,
// nothing else. ONE source: `value.rs` re-exports these, `staged/layout_offsets.rs` aliases them as the
// stencil `words`, and the stencil crate mounts this file by `#[path]` (`stencils/layout.rs`). It names
// nothing but `core`, so it compiles in both builds.
#![allow(dead_code)]

#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// The high 16 bits of a word: its tag field.
pub(crate) const TAG_MASK: u64 = 0xffff_0000_0000_0000;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// The bits below the tag field: a tagged value's payload.
pub(crate) const PAYLOAD_MASK: u64 = 0x0000_ffff_ffff_ffff;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
pub(crate) const TAG_UNDEFINED: u64 = 0x7ff9_0000_0000_0000;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
pub(crate) const TAG_NULL: u64 = 0x7ffa_0000_0000_0000;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
pub(crate) const TAG_BOOL: u64 = 0x7ffb_0000_0000_0000;
pub const TAG_HEAP: u64 = 0x7ffc_0000_0000_0000;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
pub(crate) const TAG_INT: u64 = 0x7ffd_0000_0000_0000;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
pub(crate) const TAG_DELETED: u64 = 0x7ffe_0000_0000_0000;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
pub(crate) const CANONICAL_NAN: u64 =
    crate::float_layout::BINARY64.infinity() | crate::float_layout::BINARY64.quiet_bit();
/// The high dword of every int32's word (`Registers::int` compares it in memory).
pub const INT_TAG_HIGH: u32 = (TAG_INT >> 32) as u32;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// The `true` word: the `false` tag with bit 0 set.
pub(crate) const TAG_TRUE: u64 = TAG_BOOL | 1;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// A tag field is the bits at and above this shift: the payload's width.
pub(crate) const TAG_SHIFT: u32 = PAYLOAD_MASK.count_ones();
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// The first and last tag words.
pub(crate) const FIRST_TAG: u64 = TAG_UNDEFINED;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
pub(crate) const LAST_TAG: u64 = TAG_DELETED;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// The first tag's field, and the span of the tag fields above it: a value is tagged when its field
/// less `FIRST_TAG_FIELD` is at most `TAG_FIELD_SPAN`. The tags occupy one contiguous range of tag-field
/// values, so a tag test is one range comparison.
pub(crate) const FIRST_TAG_FIELD: u64 = FIRST_TAG >> TAG_SHIFT;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
pub(crate) const TAG_FIELD_SPAN: u64 = (LAST_TAG - FIRST_TAG) >> TAG_SHIFT;

const _: () = {
    let tags = [
        TAG_UNDEFINED,
        TAG_NULL,
        TAG_BOOL,
        TAG_HEAP,
        TAG_INT,
        TAG_DELETED,
    ];
    let step = 1 << TAG_SHIFT;
    let mut index = 1;
    while index < tags.len() {
        assert!(tags[index] == tags[index - 1] + step);
        index += 1;
    }
    assert!(tags[0] == FIRST_TAG && tags[tags.len() - 1] == LAST_TAG);
};

// The handle bits: the payload bits a heap reference's family code takes, above the record index.
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
pub(crate) const DIRECT_OBJECT_HANDLE_BIT: u64 = 1 << 47;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
pub(crate) const DIRECT_ARRAY_HANDLE_BIT: u64 = 1 << 46;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
pub(crate) const DIRECT_PROMISE_HANDLE_BIT: u64 = 1 << 45;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// The Wasm vector record family's code: a bit below `HEAP_FAMILY_BITS`, every combination of which
/// another family names. No narrow upper word sets it, so a vector is never narrow.
pub(crate) const DIRECT_V128_HANDLE_BIT: u64 = 1 << 44;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// A shared environment slot (`Value::shared_environment_slot`) is a `TAG_DELETED` payload with this bit.
pub(crate) const SHARED_ENVIRONMENT_SLOT_BIT: u64 = DIRECT_OBJECT_HANDLE_BIT;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// The `TAG_DELETED` payload bit of `Value::environment_index`.
pub(crate) const ENVIRONMENT_INDEX_BIT: u64 = DIRECT_ARRAY_HANDLE_BIT;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// Both direct-handle bits: the function record family's code.
pub(crate) const DIRECT_FUNCTION_HANDLE_BITS: u64 =
    DIRECT_OBJECT_HANDLE_BIT | DIRECT_ARRAY_HANDLE_BIT;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// The await-state record family's code.
pub(crate) const DIRECT_AWAIT_HANDLE_BITS: u64 =
    DIRECT_PROMISE_HANDLE_BIT | DIRECT_ARRAY_HANDLE_BIT;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// The iterator record family's code.
pub(crate) const DIRECT_ITERATOR_HANDLE_BITS: u64 =
    DIRECT_PROMISE_HANDLE_BIT | DIRECT_OBJECT_HANDLE_BIT;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// The string record family's code: every family bit.
pub(crate) const DIRECT_STRING_HANDLE_BITS: u64 =
    DIRECT_PROMISE_HANDLE_BIT | DIRECT_OBJECT_HANDLE_BIT | DIRECT_ARRAY_HANDLE_BIT;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// The payload bits that code the reference families a narrow value packs.
pub(crate) const HEAP_FAMILY_BITS: u64 = DIRECT_FUNCTION_HANDLE_BITS | DIRECT_PROMISE_HANDLE_BIT;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// The environment record family's code: the vector bit with the promise bit.
pub(crate) const DIRECT_ENVIRONMENT_HANDLE_BITS: u64 =
    DIRECT_V128_HANDLE_BIT | DIRECT_PROMISE_HANDLE_BIT;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// The symbol record family's code: the vector bit with the object bit.
pub(crate) const DIRECT_SYMBOL_HANDLE_BITS: u64 = DIRECT_V128_HANDLE_BIT | DIRECT_OBJECT_HANDLE_BIT;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// The Map and Set record family's code: the vector, promise and object bits.
pub(crate) const DIRECT_COLLECTION_HANDLE_BITS: u64 =
    DIRECT_V128_HANDLE_BIT | DIRECT_PROMISE_HANDLE_BIT | DIRECT_OBJECT_HANDLE_BIT;
/// The Wasm GC object record family's code: the vector bit with the array bit (no narrow word sets
/// the vector bit, so it names no narrow family; `family_is` compares every family bit exactly).
pub const DIRECT_WASM_GC_HANDLE_BITS: u64 = DIRECT_V128_HANDLE_BIT | DIRECT_ARRAY_HANDLE_BIT;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// The payload bits that code a heap value's reference family.
pub(crate) const HEAP_REFERENCE_BITS: u64 = HEAP_FAMILY_BITS | DIRECT_V128_HANDLE_BIT;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// Where a known closure keeps its function id: the payload bits above the 32-bit slot index and below
/// `HEAP_REFERENCE_BITS`.
pub(crate) const KNOWN_CLOSURE_FUNCTION_SHIFT: u32 = u32::BITS;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
pub(crate) const KNOWN_CLOSURE_FUNCTION_MASK: u64 =
    (1 << (DIRECT_V128_HANDLE_BIT.trailing_zeros() - KNOWN_CLOSURE_FUNCTION_SHIFT)) - 1;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
pub(crate) const KNOWN_CLOSURE_FUNCTION_BITS: u64 =
    KNOWN_CLOSURE_FUNCTION_MASK << KNOWN_CLOSURE_FUNCTION_SHIFT;
/// The bits that name a heap value's reference family.
pub const HEAP_FAMILY_MASK: u64 = TAG_MASK | HEAP_REFERENCE_BITS;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// The shift of the family bits within the payload, to the family's index.
pub(crate) const HEAP_FAMILY_SHIFT: u32 = HEAP_FAMILY_BITS.trailing_zeros();

// Heap tags: the tag and family bits that distinguish each direct record family.
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// Tag and family bits that distinguish a direct ordinary-array record.
pub(crate) const DIRECT_ARRAY_TAG: u64 = TAG_HEAP | DIRECT_ARRAY_HANDLE_BIT;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// Tag and family bits that distinguish a direct ordinary-object record.
pub(crate) const DIRECT_OBJECT_TAG: u64 = TAG_HEAP | DIRECT_OBJECT_HANDLE_BIT;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// Tag and family bits that distinguish a direct function record.
pub(crate) const DIRECT_FUNCTION_TAG: u64 = TAG_HEAP | DIRECT_FUNCTION_HANDLE_BITS;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// Tag and family bits that distinguish a direct promise record.
pub(crate) const DIRECT_PROMISE_TAG: u64 = TAG_HEAP | DIRECT_PROMISE_HANDLE_BIT;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// Tag and family bits that distinguish a direct iterator record.
pub(crate) const DIRECT_ITERATOR_TAG: u64 = TAG_HEAP | DIRECT_ITERATOR_HANDLE_BITS;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// Tag and family bits that distinguish a direct collection record (a Map, Set, WeakMap or WeakSet).
pub(crate) const DIRECT_COLLECTION_TAG: u64 = TAG_HEAP | DIRECT_COLLECTION_HANDLE_BITS;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// Tag and family bits that distinguish a direct string record.
pub(crate) const DIRECT_STRING_TAG: u64 = TAG_HEAP | DIRECT_STRING_HANDLE_BITS;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// The upper word of a direct object handle, and its narrow code: its family bits, as `to_narrow`'s
/// table names them; `to_narrow_reference` packs it without the lookup.
pub(crate) const DIRECT_OBJECT_UPPER: u64 = TAG_HEAP | DIRECT_OBJECT_HANDLE_BIT;

// Narrow values: a `Value` packed into 32 bits for an object's inline property slot. Bit 0 set holds a
// `NARROW_INTEGER_BITS` integer above it. Bit 0 clear holds a `NARROW_CODE_BITS` code above it, naming the
// value's upper word in `NARROW_UPPER_WORDS`, and the lower word above that, at most `NARROW_INDEX_BITS` wide.
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
pub(crate) const NARROW_INTEGER_FLAG: u32 = 1;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
pub(crate) const NARROW_CODE_BITS: u32 = 4;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
pub(crate) const NARROW_CODE_SHIFT: u32 = NARROW_INTEGER_FLAG.trailing_ones();
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
pub(crate) const NARROW_CODE_MASK: u32 = (1 << NARROW_CODE_BITS) - 1;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
pub(crate) const NARROW_INDEX_SHIFT: u32 = NARROW_CODE_SHIFT + NARROW_CODE_BITS;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// Lower-word width of a narrow non-integer: it leaves the top two bits clear.
pub(crate) const NARROW_INDEX_BITS: u32 = u32::BITS - NARROW_INDEX_SHIFT - 2;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// Integer width of a narrow integer: its top two bits copy the sign.
pub(crate) const NARROW_INTEGER_BITS: u32 = u32::BITS - NARROW_CODE_SHIFT - 1;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
pub(crate) const LOWER_WORD: u64 = u32::MAX as u64;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
pub(crate) const NARROW_HEAP_FAMILIES: usize = 1 << HEAP_FAMILY_BITS.count_ones();
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// Codes `to_narrow` can compute: a constant's base plus stray family bits. Codes past the packed field
/// name no upper word any value has.
pub(crate) const NARROW_LOOKUP_CODES: usize = 2 * (1 << NARROW_CODE_BITS);
/// Upper words of narrow non-integers by code: the eight heap reference families in `HEAP_FAMILY_BITS`
/// order, then the tagged constants. Unused codes hold zero, the upper word of a number, which `to_narrow`
/// never looks up.
pub const NARROW_UPPER_WORDS: [u64; NARROW_LOOKUP_CODES] = {
    let mut words = [0; NARROW_LOOKUP_CODES];
    let mut family = 0;
    while family < NARROW_HEAP_FAMILIES {
        words[family] = TAG_HEAP | (family as u64) << HEAP_FAMILY_SHIFT;
        family += 1;
    }
    words[NARROW_HEAP_FAMILIES] = TAG_UNDEFINED;
    words[NARROW_HEAP_FAMILIES + 1] = TAG_NULL;
    words[NARROW_HEAP_FAMILIES + 2] = TAG_BOOL;
    words[NARROW_HEAP_FAMILIES + 3] = TAG_DELETED;
    words
};
/// The symbol an AOT image names the narrow decode's upper-word table by
/// (`aot_image::Symbol::NarrowUpperWords`).
pub const NARROW_UPPER_WORDS_SYMBOL: &str = "QUENCH_NARROW_UPPER_WORDS";
/// The position of `tag` in tag order from `FIRST_TAG`.
const fn tag_index(tag: u64) -> usize {
    ((tag - FIRST_TAG) >> TAG_SHIFT) as usize
}
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// First narrow code of each tag, in tag order from `FIRST_TAG`; a value's code adds its family bits. The
/// integer tag's entry is unused: integers pack apart.
pub(crate) const NARROW_TAG_CODES: [usize; ((LAST_TAG - FIRST_TAG) >> TAG_SHIFT) as usize + 1] = {
    let mut codes = [0; ((LAST_TAG - FIRST_TAG) >> TAG_SHIFT) as usize + 1];
    codes[tag_index(TAG_UNDEFINED)] = NARROW_HEAP_FAMILIES;
    codes[tag_index(TAG_NULL)] = NARROW_HEAP_FAMILIES + 1;
    codes[tag_index(TAG_BOOL)] = NARROW_HEAP_FAMILIES + 2;
    codes[tag_index(TAG_HEAP)] = 0;
    codes[tag_index(TAG_DELETED)] = NARROW_HEAP_FAMILIES + 3;
    codes
};
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// `null`'s narrow form, as `to_narrow` computes it.
pub(crate) const NULL_NARROW: u32 = ((NARROW_HEAP_FAMILIES + 1) as u32) << NARROW_CODE_SHIFT;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// The narrow code of a direct object handle's upper word.
pub(crate) const DIRECT_OBJECT_NARROW_CODE: u32 =
    ((DIRECT_OBJECT_UPPER & HEAP_FAMILY_BITS) >> HEAP_FAMILY_SHIFT) as u32;

const _: () = assert!(NARROW_HEAP_FAMILIES == 8);
const _: () = assert!(HEAP_FAMILY_BITS >> HEAP_FAMILY_SHIFT == NARROW_HEAP_FAMILIES as u64 - 1);
const _: () = assert!(NARROW_HEAP_FAMILIES + 4 <= 1 << NARROW_CODE_BITS);
const _: () = assert!(NARROW_HEAP_FAMILIES + 3 + NARROW_HEAP_FAMILIES <= NARROW_LOOKUP_CODES);
const _: () = assert!(NARROW_UPPER_WORDS[NARROW_HEAP_FAMILIES + 1] == TAG_NULL);
const _: () =
    assert!(NARROW_UPPER_WORDS[DIRECT_OBJECT_NARROW_CODE as usize] == DIRECT_OBJECT_UPPER);

/// The word of the int32 `value`: the int tag over its 32 bits (`Value::integer`).
#[inline(always)]
pub(crate) const fn int_bits(value: i32) -> u64 {
    TAG_INT | value as u32 as u64
}

/// Whether `word` is an int32's: its tag field is the int tag's (a shift, so no 64-bit mask constant).
#[inline(always)]
pub(crate) const fn is_int_bits(word: u64) -> bool {
    word >> TAG_SHIFT == TAG_INT >> TAG_SHIFT
}

/// Whether `word` is a double's: no tag claims it, its tag field outside the tag fields' one range (a shift and a
/// 32-bit range test, no 64-bit constant).
#[inline(always)]
pub(crate) const fn is_double_bits(word: u64) -> bool {
    ((word >> TAG_SHIFT) as u32).wrapping_sub(FIRST_TAG_FIELD as u32) > TAG_FIELD_SPAN as u32
}

/// One kind's test over a word: `word >> shift`, less `lo`, is at most `span` (a point test when `span` is 0).
/// `outside` negates that range: the double test holds past the tag fields' one range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KindTest {
    pub shift: u32,
    pub lo: u64,
    pub span: u64,
    pub outside: bool,
}

/// The family field's shift: the family bits are every bit from here up (`HEAP_FAMILY_MASK`).
const FAMILY_SHIFT: u32 = HEAP_FAMILY_MASK.trailing_zeros();
const _: () = assert!(HEAP_FAMILY_MASK == u64::MAX << FAMILY_SHIFT);

/// The row of a whole-word test: the word is exactly `tag`.
const fn word_tag(tag: u64) -> KindTest {
    KindTest { shift: 0, lo: tag, span: 0, outside: false }
}

/// The row of a tag-field test: the word's tag field is `tag`'s.
const fn field_tag(tag: u64) -> KindTest {
    KindTest { shift: TAG_SHIFT, lo: tag >> TAG_SHIFT, span: 0, outside: false }
}

/// The row of a heap family test: the word's family field is `tag`'s, the family bits and the tag.
const fn family_tag(tag: u64) -> KindTest {
    KindTest { shift: FAMILY_SHIFT, lo: tag >> FAMILY_SHIFT, span: 0, outside: false }
}

/// Keep each discriminant and its encoding together. The array size follows
/// from the same list, so reordering or adding a kind preserves the lookup.
macro_rules! kinds {
    ($($kind:ident => $test:expr,)+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Kind { $($kind),+ }

        pub const KINDS: [KindTest; [$(Kind::$kind),+].len()] = [$($test),+];
    };
}

kinds! {
    Undefined => word_tag(TAG_UNDEFINED),
    Null => word_tag(TAG_NULL),
    // The two Boolean words: the shift drops bit 0, the payload, so both `false` and `true` match.
    Boolean => KindTest { shift: 1, lo: TAG_BOOL >> 1, span: 0, outside: false },
    Int32 => field_tag(TAG_INT),
    Double => KindTest { shift: TAG_SHIFT, lo: FIRST_TAG_FIELD, span: TAG_FIELD_SPAN, outside: true },
    Heap => field_tag(TAG_HEAP),
    Ordinary => KindTest { shift: TAG_SHIFT, lo: ValueLayout::INTERNAL_TAG >> TAG_SHIFT, span: 0, outside: true },
    LegacyTag => word_tag(TAG_HEAP),
    LegacySlot => family_tag(TAG_HEAP),
    DirectObject => family_tag(DIRECT_OBJECT_TAG),
    DirectArray => family_tag(DIRECT_ARRAY_TAG),
    DirectFunction => family_tag(DIRECT_FUNCTION_TAG),
    DirectPromise => family_tag(DIRECT_PROMISE_TAG),
    DirectIterator => family_tag(DIRECT_ITERATOR_TAG),
    DirectCollection => family_tag(DIRECT_COLLECTION_TAG),
    DirectString => family_tag(DIRECT_STRING_TAG),
}

impl Kind {
    #[inline(always)]
    pub const fn test(self) -> KindTest {
        // Promote the table once. Indexing a by-value array copies every row
        // into each inlined test before the optimizer can fold the index.
        (const { &KINDS })[self as usize]
    }
}

/// The word of Number `value` (`Value::number`), with `integer` its truncation toward zero by the caller's own
/// conversion (`cvttsd2si`, `fcvtzs`): any int32 whose conversion back differs from `value` where it has none.
/// An int32 other than -0 takes the int tag, NaN the canonical NaN, any other double its own bits. The tests are
/// ordered for the boxing's branches: a fraction leaves first, then NaN, then -0.
#[inline(always)]
pub(crate) fn number_bits(value: f64, integer: i32) -> u64 {
    let back = integer as f64;
    // Ordered and unequal (`fcmp one`): a non-integral double, never NaN. `!=` would be unordered-or-unequal
    // (`fcmp une`) and store a NaN's own bits, which may be a tag word.
    if back < value || back > value {
        return value.to_bits();
    }
    if value.is_nan() {
        core::hint::cold_path();
        return CANONICAL_NAN;
    }
    // Integral; -0 (which equals +0) keeps its sign as a double.
    if integer != 0 || value.to_bits() == 0 {
        return int_bits(integer);
    }
    value.to_bits()
}

/// The encoding facts compiled code tests and builds values with (`Value::number`, `Value::is_tagged`).
pub struct ValueLayout;

impl ValueLayout {
    pub const TAG_MASK: u64 = TAG_MASK;
    pub const INT_TAG: u64 = TAG_INT;
    /// Tag shared by TDZ and internal environment-slot markers.
    pub const INTERNAL_TAG: u64 = TAG_DELETED;
    /// The tag of every heap reference (`Value::heap_index`).
    pub const HEAP_TAG: u64 = TAG_HEAP;
    pub const DIRECT_ARRAY_TAG: u64 = DIRECT_ARRAY_TAG;
    pub const DIRECT_OBJECT_TAG: u64 = DIRECT_OBJECT_TAG;
    #[cfg_attr(feature = "test-support", quench_macros::test_visible)]
    pub(crate) const DIRECT_FUNCTION_TAG: u64 = DIRECT_FUNCTION_TAG;
    #[cfg_attr(feature = "test-support", quench_macros::test_visible)]
    pub(crate) const DIRECT_PROMISE_TAG: u64 = DIRECT_PROMISE_TAG;
    #[cfg_attr(feature = "test-support", quench_macros::test_visible)]
    pub(crate) const DIRECT_ITERATOR_TAG: u64 = DIRECT_ITERATOR_TAG;
    #[cfg_attr(feature = "test-support", quench_macros::test_visible)]
    pub(crate) const DIRECT_COLLECTION_TAG: u64 = DIRECT_COLLECTION_TAG;
    pub const HEAP_FAMILY_MASK: u64 = HEAP_FAMILY_MASK;
    #[cfg_attr(feature = "test-support", quench_macros::test_visible)]
    pub(crate) const DIRECT_STRING_TAG: u64 = DIRECT_STRING_TAG;
    pub const CANONICAL_NAN: u64 = CANONICAL_NAN;
    /// The binary64 a Number-or-absent value holds `null` as: a quiet NaN of its own payload, so the word tells `null`
    /// (which a relation and arithmetic read as 0) from `undefined` (the canonical NaN, read as NaN), and every equality
    /// with a Number is false for both, as NaN's is. No Number the residual computes carries this payload: its NaNs are
    /// the canonical one, and it declines the typed arrays that could build another.
    pub const NULL_NUMBER: u64 = Self::CANONICAL_NAN | 1;
    /// The binary64 a Number-or-`undefined` home (`closed::Rep::MaybeNumber`) holds `undefined` as, beside every
    /// Number including NaN: a quiet NaN of its own payload, apart from `NULL_NUMBER`'s. No arithmetic on canonical
    /// inputs produces these exact bits (a NaN result carries an input's payload or the machine's default NaN), and
    /// a read of the home as a Number turns them into the canonical NaN, so no Number value ever carries them.
    pub const UNDEFINED_NUMBER: u64 = Self::CANONICAL_NAN | 2;
    /// The int32-or-absent word (`undefined` or `null`) holds where it is absent: an int32 is held sign-extended
    /// to a word, and this word is no sign-extended int32. Its low half is 0, so ToInt32 of the value (0 for `undefined`
    /// and `null`) and its truthiness read the low half alone.
    pub const ABSENT_INT32: i64 = i64::MIN;
    /// The word an int32-or-absent value holds `null` as, apart from `undefined`'s (`ValueLayout::ABSENT_INT32`): no sign-extended
    /// int32 either, with a low half of 0 too, so ToInt32 and truthiness read it as `undefined`'s; a relation and
    /// arithmetic read it as 0 (`optional_null_zero`).
    pub const NULL_INT32: i64 = i64::MIN + (1 << 32);
    /// `null`'s word where a word holds it among objects and strings: 0, below every record's address. The one home of
    /// the fact; closed, edge and replay code name this constant rather than a literal 0.
    pub const NULL_WORD: i64 = 0;
    /// `undefined`'s word where a word holds it among objects and `null` (`NULL_WORD`): apart from `null`'s, so a strict
    /// equality tells them apart, and on the first page, so a field access through it faults as through `null`.
    pub const UNDEFINED_WORD: i64 = 1;
    /// Bytes of a string value's length word, before its bytes.
    pub const STRING_LENGTH_BYTES: i64 = 8;
    /// The length word's flag of a string with a unit past ASCII.
    pub const STRING_NON_ASCII: u64 = 1 << 63;
    /// The length word of a string of `length` bytes: `length`, with `STRING_NON_ASCII` set where the string holds a
    /// unit past ASCII (`string_length` reads the length back).
    pub const fn string_length_word(length: u64, non_ascii: bool) -> u64 {
        if non_ascii {
            length | Self::STRING_NON_ASCII
        } else {
            length
        }
    }
    /// The byte length of a string, from its length word: the word without `STRING_NON_ASCII`.
    pub const fn string_length(word: u64) -> u64 {
        word & !Self::STRING_NON_ASCII
    }
    #[cfg_attr(feature = "test-support", quench_macros::test_visible)]
    /// A tag field is the bits at and above this shift.
    pub(crate) const TAG_SHIFT: u32 = TAG_SHIFT;
    #[cfg_attr(feature = "test-support", quench_macros::test_visible)]
    /// The first tag's field; a value is tagged when its field less this is at most the span.
    pub(crate) const FIRST_TAG_FIELD: u64 = FIRST_TAG_FIELD;
    #[cfg_attr(feature = "test-support", quench_macros::test_visible)]
    pub(crate) const TAG_FIELD_SPAN: u64 = TAG_FIELD_SPAN;
}

/// The narrow-value facts compiled code decodes an inline property slot with, as `Value::from_narrow`
/// does: an integer below the flag, else an upper word by code with the lower word above the code.
pub struct NarrowLayout;

impl NarrowLayout {
    #[cfg_attr(feature = "test-support", quench_macros::test_visible)]
    pub(crate) const INTEGER_FLAG: u32 = NARROW_INTEGER_FLAG;
    #[cfg_attr(feature = "test-support", quench_macros::test_visible)]
    pub(crate) const INTEGER_BITS: u32 = NARROW_INTEGER_BITS;
    #[cfg_attr(feature = "test-support", quench_macros::test_visible)]
    pub(crate) const CODE_SHIFT: u32 = NARROW_CODE_SHIFT;
    #[cfg_attr(feature = "test-support", quench_macros::test_visible)]
    pub(crate) const CODE_MASK: u32 = NARROW_CODE_MASK;
    #[cfg_attr(feature = "test-support", quench_macros::test_visible)]
    pub(crate) const INDEX_SHIFT: u32 = NARROW_INDEX_SHIFT;
    #[cfg_attr(feature = "test-support", quench_macros::test_visible)]
    pub(crate) const INDEX_BITS: u32 = NARROW_INDEX_BITS;
    #[cfg_attr(feature = "test-support", quench_macros::test_visible)]
    pub(crate) const DIRECT_OBJECT_UPPER: u64 = DIRECT_OBJECT_UPPER;
}
