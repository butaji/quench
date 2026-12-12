//! Value-word reads every tier shares: which heap family a value names.

use super::Stage;
use super::machine::{Binary, Lane, MachineScalar, Relation, Unary};
use super::narrow::UPPER_WORD;
use super::region::Region;
use crate::value::ValueLayout;

#[path = "value/tag_ops.rs"]
mod tag_ops;
#[path = "value/truth_words.rs"]
mod truth_words;
#[path = "value/typeof_kind.rs"]
mod typeof_kind;
#[cfg(not(stencil_build))]
#[path = "value/int32_columns.rs"]
mod int32_columns;
#[cfg(not(stencil_build))]
pub use int32_columns::{column_safe_int32_words, safe_int32};
#[cfg(not(stencil_build))]
pub(crate) use typeof_kind::concrete_immediate_typeof_index;
use tag_ops::MachineTags;
pub use tag_ops::TagOps;
pub use truth_words::{TruthRule, nullish_or_false_truthy};
use truth_words::{immediate_truth, int32_truth, truth_state};
pub use typeof_kind::{TypeofKind, language_typeof_index};

/// The family field is the word's top bits, so a family test is one shift and a compare with
/// a small immediate, with no 64-bit mask or tag to load.
const FAMILY_SHIFT: u32 = ValueLayout::HEAP_FAMILY_MASK.trailing_zeros();
const _: () = assert!(ValueLayout::HEAP_FAMILY_MASK == u64::MAX << FAMILY_SHIFT);

#[inline(always)]
fn family_is<S: Stage>(stage: &mut S, bits: S::Word, tag: u64) -> S::Cond {
    let family = stage.shr_imm(bits, FAMILY_SHIFT);
    stage.eq_imm(family, tag >> FAMILY_SHIFT)
}

/// Whether `bits` is a direct object reference, whose low half names its record
/// (`Value::as_direct_object`).
#[inline(always)]
pub fn is_direct_object<S: Stage>(stage: &mut S, bits: S::Word) -> S::Cond {
    family_is(stage, bits, ValueLayout::DIRECT_OBJECT_TAG)
}

/// The id of the object record a direct object reference names, its low half (`Value::direct_object_index`).
#[inline(always)]
pub fn direct_object_id<S: Stage>(stage: &mut S, bits: S::Word) -> S::Word {
    stage.and_imm(bits, u64::from(u32::MAX))
}

/// Whether `bits` is an int32 (`Value::as_int`); an int32 has one tagged form, so two
/// distinct int-tagged words are two distinct values. At a machine it is a flag word.
#[inline(always)]
pub fn is_int<T: TagOps>(ops: &mut T, bits: T::Word) -> T::Flag {
    let tag = ops.and_imm(bits, ValueLayout::TAG_MASK);
    ops.eq_imm(tag, ValueLayout::INT_TAG)
}

/// The upper dword of the value word `value`: its bits 32..63, which hold the tag field and the family
/// bits with the low word cleared. A narrow form tests and decodes this dword (`upper_is_int`,
/// `narrow::reference_form`), so every caller derives it here.
#[inline(always)]
pub fn upper_word<S: Stage>(stage: &mut S, value: S::Word) -> S::Word {
    stage.and_imm(value, UPPER_WORD)
}

/// Whether the masked upper dword `upper` (`upper_word`) is the int32 tag. It is not `is_int`: that
/// tests only the 16-bit tag field (`TAG_MASK`), while this dword test also requires bits 32..47 to be
/// zero, so the two agree on every word a value holds but not on an arbitrary one.
#[inline(always)]
pub fn upper_is_int<S: Stage>(stage: &mut S, upper: S::Word) -> S::Cond {
    stage.eq_imm(upper, ValueLayout::INT_TAG)
}

/// Whether `bits` is a heap reference (`Value::is_heap`).
#[inline(always)]
pub fn is_heap<S: Stage>(stage: &mut S, bits: S::Word) -> S::Cond {
    let tag = stage.and_imm(bits, ValueLayout::TAG_MASK);
    stage.eq_imm(tag, ValueLayout::HEAP_TAG)
}

/// Whether `bits` is an ordinary value, not an internal marker (`ValueLayout::INTERNAL_TAG`).
#[inline(always)]
pub(crate) fn is_ordinary<S: Stage>(stage: &mut S, bits: S::Word) -> S::Cond {
    let tag = stage.and_imm(bits, ValueLayout::TAG_MASK);
    stage.ne_imm(tag, ValueLayout::INTERNAL_TAG)
}

/// The language bits of a declared parameter's mask (the
/// order of `ValueType`'s discriminants; the runtime's `vm/compiled/base_region/declared.rs` asserts
/// they are these types' bits).
pub mod language {
    pub const UNDEFINED: u16 = 1 << 0;
    pub const NULL: u16 = 1 << 1;
    pub const BOOLEAN: u16 = 1 << 2;
    pub const NUMBER: u16 = 1 << 3;
    pub const STRING: u16 = 1 << 4;
    pub const OBJECT: u16 = 1 << 7;
    pub const FUNCTION: u16 = 1 << 8;
    pub const ARRAY: u16 = 1 << 9;
    pub const OBJECT_PLAIN: u16 = 1 << 10;
}

/// The language bits (`language`) a word's tag alone sets: a Number (an int32 or a double), a Boolean,
/// `null`, `undefined`, a direct object family record (`OBJECT`, and `OBJECT_PLAIN` for a plain one), a
/// direct array (`ARRAY`, with the `OBJECT` bit, as the family test the object family makes), a direct
/// function (`FUNCTION`), a direct string (`STRING`, the exact family test `is_direct_string` makes). A heap value
/// no tag decides (a rope or heap string, a symbol, a BigInt) sets none.
#[inline(always)]
pub(crate) fn tag_languages<S: Stage>(stage: &mut S, bits: S::Word) -> S::Word {
    let plain = family_is(stage, bits, ValueLayout::DIRECT_OBJECT_TAG);
    let array = family_is(stage, bits, ValueLayout::DIRECT_ARRAY_TAG);
    let function = family_is(stage, bits, ValueLayout::DIRECT_FUNCTION_TAG);
    let string = is_direct_string(stage, bits);
    let mut object = stage.any(plain, array);
    object = stage.any(object, function);
    for tag in [
        ValueLayout::DIRECT_PROMISE_TAG,
        ValueLayout::DIRECT_ITERATOR_TAG,
    ] {
        let family = family_is(stage, bits, tag);
        object = stage.any(object, family);
    }
    let int = is_int(stage, bits);
    let double = is_double(stage, bits);
    let number = stage.any(int, double);
    let (boolean, null, undefined) = immediate_classes(stage, bits);
    let classes = [
        (number, language::NUMBER),
        (boolean, language::BOOLEAN),
        (null, language::NULL),
        (undefined, language::UNDEFINED),
        (object, language::OBJECT),
        (plain, language::OBJECT_PLAIN),
        (array, language::ARRAY),
        (function, language::FUNCTION),
        (string, language::STRING),
    ];
    class_language_bits(stage, classes)
}

/// The Boolean, `null` and `undefined` tests of `bits`: the immediates whose tag alone names their language.
#[inline(always)]
fn immediate_classes<S: Stage>(stage: &mut S, bits: S::Word) -> (S::Cond, S::Cond, S::Cond) {
    let boolean = is_boolean(stage, bits);
    let null = stage.eq_imm(bits, crate::Value::NULL.to_bits());
    let undefined = stage.eq_imm(bits, crate::Value::UNDEFINED.to_bits());
    (boolean, null, undefined)
}

/// The OR of the language bits of the `classes` whose test holds: each class contributes its bit where
/// its condition holds, and none elsewhere.
#[inline(always)]
fn class_language_bits<S: Stage, const N: usize>(
    stage: &mut S,
    classes: [(S::Cond, u16); N],
) -> S::Word {
    let mut languages = stage.constant(0);
    for (hit, bit) in classes {
        let flag = stage.constant(u64::from(bit));
        let none = stage.constant(0);
        let added = stage.select(hit, flag, none);
        languages = stage.or(languages, added);
    }
    languages
}

/// Whether `bits` is `true` or `false` (`Value::as_bool`).
#[inline(always)]
pub fn is_boolean<S: Stage>(stage: &mut S, bits: S::Word) -> S::Cond {
    let (truthy, falsy) = (
        stage.eq_imm(bits, crate::Value::TRUE.to_bits()),
        stage.eq_imm(bits, crate::Value::FALSE.to_bits()),
    );
    stage.any(truthy, falsy)
}

/// Whether `bits` is `undefined`.
#[inline(always)]
pub fn is_undefined<S: Stage>(stage: &mut S, bits: S::Word) -> S::Cond {
    stage.eq_imm(bits, crate::Value::UNDEFINED.to_bits())
}

/// Whether `bits` is `null`.
#[inline(always)]
pub fn is_null<S: Stage>(stage: &mut S, bits: S::Word) -> S::Cond {
    stage.eq_imm(bits, crate::Value::NULL.to_bits())
}

/// The value word of an int32 whose 64-bit `payload` is its zero-extended bits (`Value::int`).
#[inline(always)]
pub fn int_word<S: Stage>(stage: &mut S, payload: S::Word) -> S::Word {
    stage.or_imm(payload, ValueLayout::INT_TAG)
}

/// The payload of an int32 value word `bits`, the inverse of `int_word`: the word less the int tag,
/// which for an int word is its zero-extended payload. A caller that has not tested the tag reads the
/// result as the offset past it (an element frame's `index_offset`).
#[inline(always)]
pub fn int_payload<S: Stage>(stage: &mut S, bits: S::Word) -> S::Word {
    stage.add_imm(bits, ValueLayout::INT_TAG.wrapping_neg())
}

/// The index an int32 cursor word names: the cursor is the int tag plus that index plus one.
#[inline(always)]
pub(crate) fn int_cursor_index<S: Stage>(stage: &mut S, cursor: S::Word) -> S::Word {
    let past = stage.constant(ValueLayout::INT_TAG + 1);
    stage.sub(cursor, past)
}

/// The int32 tag as a plain word, for a frame that holds `u64`s rather than a `Stage`.
pub(crate) const INT_TAG_WORD: u64 = ValueLayout::INT_TAG;

/// Whether `bits` is a direct string reference (`Value::as_direct_string`).
#[inline(always)]
pub fn is_direct_string<S: Stage>(stage: &mut S, bits: S::Word) -> S::Cond {
    family_is(stage, bits, ValueLayout::DIRECT_STRING_TAG)
}

/// The int32 value word of a `length`: `None` (leaving at `miss`) past int32, which
/// `Value::length` holds as a double.
#[inline(always)]
pub fn length_value<S: Stage>(stage: &mut S, length: S::Word, miss: S::Miss) -> Option<S::Word> {
    let beyond = stage.ugt_imm(length, i32::MAX as u64);
    let within = stage.not(beyond);
    stage.guard(within, miss)?;
    Some(stage.or_imm(length, ValueLayout::INT_TAG))
}

/// Whether `bits` is a direct array reference (`Value::as_direct_array`).
#[inline(always)]
pub fn is_direct_array<S: Stage>(stage: &mut S, bits: S::Word) -> S::Cond {
    family_is(stage, bits, ValueLayout::DIRECT_ARRAY_TAG)
}

/// Whether `bits` is a direct Map or Set reference (`Value::direct_collection`).
#[inline(always)]
pub fn is_direct_collection<S: Stage>(stage: &mut S, bits: S::Word) -> S::Cond {
    family_is(stage, bits, ValueLayout::DIRECT_COLLECTION_TAG)
}

/// Whether `bits` is a legacy slot reference (`Value::legacy_heap_index`): a heap value of no
/// record family, whose low half is its slot.
#[inline(always)]
pub(crate) fn is_legacy_slot<S: Stage>(stage: &mut S, bits: S::Word) -> S::Cond {
    family_is(stage, bits, ValueLayout::HEAP_TAG)
}

/// Whether `masked`, a heap word with only its family or upper bits kept, is the legacy cell tag.
#[inline(always)]
pub(crate) fn is_legacy_tag<S: Stage>(stage: &mut S, masked: S::Word) -> S::Cond {
    stage.eq_imm(masked, ValueLayout::HEAP_TAG)
}

/// Whether `bits` is a direct function reference (`Value::as_direct_function`).
#[inline(always)]
pub fn is_direct_function<S: Stage>(stage: &mut S, bits: S::Word) -> S::Cond {
    family_is(stage, bits, ValueLayout::DIRECT_FUNCTION_TAG)
}

/// Whether `bits` is a binary64 Number: past the span of the tag fields the immediates use. At a
/// machine it is a flag word.
#[inline(always)]
pub fn is_double<T: TagOps>(ops: &mut T, bits: T::Word) -> T::Flag {
    past_tag_fields(ops, bits, ValueLayout::TAG_FIELD_SPAN + 1)
}

/// Whether `bits` lies past the first `fields` tag fields (from `FIRST_TAG_FIELD`): past all of
/// them, a binary64 Number (`is_double`); past fewer, also the tags a narrower test admits (a
/// tested store's `site_bits::STORE_ADMITS_*`). `fields` is at least one.
#[inline(always)]
pub fn past_tag_fields<T: TagOps>(ops: &mut T, bits: T::Word, fields: u64) -> T::Flag {
    let field = ops.shr_imm(bits, u64::from(ValueLayout::TAG_SHIFT));
    let offset = ops.add_imm(field, ValueLayout::FIRST_TAG_FIELD.wrapping_neg());
    ops.ugt_imm(offset, fields - 1)
}

/// Both Number classes of `bits` from one shifted tag field, as `Value::as_number` reads them:
/// `(double, int)`. The int test compares the same field the double test offsets, so a stage
/// shifts the word once for both.
#[inline(always)]
pub fn number_classes<T: TagOps>(ops: &mut T, bits: T::Word) -> (T::Flag, T::Flag) {
    let field = ops.shr_imm(bits, u64::from(ValueLayout::TAG_SHIFT));
    let offset = ops.add_imm(field, ValueLayout::FIRST_TAG_FIELD.wrapping_neg());
    let double = ops.ugt_imm(offset, ValueLayout::TAG_FIELD_SPAN);
    let int = ops.eq_imm(field, ValueLayout::INT_TAG >> ValueLayout::TAG_SHIFT);
    (double, int)
}

/// The states `tagged_truthiness` sorts a word into: undecided by the word, falsy, or truthy.
const UNDECIDED: u64 = 0;
const FALSY: u64 = 1;
const TRUTHY: u64 = 2;

/// ToBoolean of `bits` as far as its own word decides it: `(undecided, truthy)`. A heap value
/// other than an object or array record is undecided, its cell deciding (a string's length, a
/// BigInt, the IsHTMLDDA object); `truthy` holds for any other truthy value: a record, a nonzero
/// int32 or Number, or an immediate but `null`, `undefined`, `false` and the deleted marker.
/// `Value::truthiness` is this at `Concrete`, so every stage decides the same cases.
#[inline(always)]
pub fn tagged_truthiness<S: Stage>(stage: &mut S, bits: S::Word) -> (S::Cond, S::Cond) {
    let tag = stage.and_imm(bits, ValueLayout::TAG_MASK);
    let heap = stage.eq_imm(tag, ValueLayout::HEAP_TAG);
    // A heap word is decided by its record's test alone; the immediate ladder runs only in its own arm.
    let state = stage.choose(
        heap,
        #[inline(always)]
        |stage| {
            let (object, array) = (is_direct_object(stage, bits), is_direct_array(stage, bits));
            let record = stage.any(object, array);
            truth_state(stage, record, UNDECIDED)
        },
        #[inline(always)]
        |stage| {
            let integer = stage.eq_imm(tag, ValueLayout::INT_TAG);
            stage.choose(
                integer,
                #[inline(always)]
                |stage| int32_truth(stage, bits),
                #[inline(always)]
                |stage| immediate_truth(stage, bits),
            )
        },
    );
    (stage.eq_imm(state, UNDECIDED), stage.eq_imm(state, TRUTHY))
}

/// ToBoolean of a Boolean's `bits`: `true` alone is truthy.
#[inline(always)]
pub fn boolean_truthy<S: Stage>(stage: &mut S, bits: S::Word) -> S::Cond {
    stage.eq_imm(bits, crate::Value::TRUE.to_bits())
}

/// ToBoolean of an integer word (an int32 or a 64-bit integer, as held): nonzero.
#[inline(always)]
pub fn int_truthy<S: Stage>(stage: &mut S, word: S::Word) -> S::Cond {
    stage.ne_imm(word, 0u32)
}

#[cfg(not(stencil_build))]
use crate::bytecode::typeof_name_index as name_index;
// The stencil build mounts the same self-contained file as `crate::bytecode`'s `typeof_names`.
#[cfg(stencil_build)]
#[path = "../bytecode/typeof_names.rs"]
mod typeof_names;
#[cfg(stencil_build)]
use typeof_names::typeof_name_index as name_index;

/// The index in `bytecode::TYPEOF_NAMES` of a name some value's `typeof` is.
const fn typeof_name_index(name: &str) -> u64 {
    match name_index(name) {
        Some(index) => index as u64,
        None => panic!("a typeof name"),
    }
}

/// The indexes in `bytecode::TYPEOF_NAMES` of the names a value's tag alone decides: `typeof` of
/// `undefined`, of `null` (an object) and a boolean and a Number.
pub(crate) const TYPEOF_UNDEFINED: u64 = typeof_name_index("undefined");
pub(crate) const TYPEOF_OBJECT: u64 = typeof_name_index("object");
pub(crate) const TYPEOF_BOOLEAN: u64 = typeof_name_index("boolean");
pub(crate) const TYPEOF_NUMBER: u64 = typeof_name_index("number");

/// The tag classes `typeof` reads from a value's own word: a Number (int32 or double), a boolean,
/// and `null`. Every `typeof` row selects its name from these.
#[inline(always)]
pub(crate) fn typeof_classes<S: Stage>(
    stage: &mut S,
    bits: S::Word,
) -> (S::Cond, S::Cond, S::Cond) {
    let tag = stage.and_imm(bits, ValueLayout::TAG_MASK);
    let integer = stage.eq_imm(tag, ValueLayout::INT_TAG);
    let double = is_double(stage, bits);
    let number = stage.any(integer, double);
    let boolean = stage.eq_imm(tag, crate::Value::TRUE.to_bits() & ValueLayout::TAG_MASK);
    let null = stage.eq_imm(bits, crate::Value::NULL.to_bits());
    (number, boolean, null)
}

/// The index in `bytecode::TYPEOF_NAMES` of `typeof` of the value `bits` where its tag alone decides
/// it (`undefined` and the deleted marker, `null`, a boolean, an int32 or a double): a heap value,
/// whose cell decides (a string, BigInt, symbol, object or function), or an internal marker leaves
/// at `miss`.
#[inline(always)]
pub(crate) fn immediate_typeof_index<S: Stage>(
    stage: &mut S,
    bits: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    // A Number is the first test: its arm runs no boolean, `null`, `undefined` or deleted compare. The
    // other arm is the same ladder as before, its guard left at `miss` where no class decides the word.
    let tag = stage.and_imm(bits, ValueLayout::TAG_MASK);
    let integer = stage.eq_imm(tag, ValueLayout::INT_TAG);
    let double = is_double(stage, bits);
    let number = stage.any(integer, double);
    stage.choose_leaving(
        number,
        #[inline(always)]
        |stage| Some(stage.constant(TYPEOF_NUMBER)),
        #[inline(always)]
        |stage| {
            let boolean = stage.eq_imm(tag, crate::Value::TRUE.to_bits() & ValueLayout::TAG_MASK);
            let null = stage.eq_imm(bits, crate::Value::NULL.to_bits());
            // Spelled out, not as array `map`s: the interpreter's row ran each closure as a call.
            let undefined_value = stage.eq_imm(bits, crate::Value::UNDEFINED.to_bits());
            let deleted = stage.eq_imm(bits, crate::Value::DELETED.to_bits());
            let decided = stage.any(boolean, null);
            let decided = stage.any(decided, undefined_value);
            let decided = stage.any(decided, deleted);
            stage.guard(decided, miss)?;
            let undefined = stage.constant(TYPEOF_UNDEFINED);
            let object = stage.constant(TYPEOF_OBJECT);
            let boolean_name = stage.constant(TYPEOF_BOOLEAN);
            let word = stage.select(boolean, boolean_name, undefined);
            Some(stage.select(null, object, word))
        },
    )
}

/// The `typeof` result string of the value `bits` where its tag alone decides it: the entry of `names`,
/// the address of the table of the eight result strings (`Vm::typeof_names`, interned when the heap is
/// made and indexed as `bytecode::TYPEOF_NAMES`), at the value's index; a heap value leaves at `miss`.
#[inline(always)]
pub(crate) fn immediate_typeof_string<S: Stage>(
    stage: &mut S,
    bits: S::Word,
    names: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let index = immediate_typeof_index(stage, bits, miss)?;
    let offset = stage.mul_imm(index, core::mem::size_of::<crate::Value>() as u64);
    let entry = stage.add(names, offset);
    Some(stage.load_table(Region::HeapMeta.readonly(), entry))
}

/// The binary64 value of the int32 whose tagged word is `bits`: its low half, sign-extended and
/// converted (`Value::as_int` read as a Number). Both int32 unboxing rows share it.
#[inline(always)]
pub(crate) fn int32_as_f64<M: MachineScalar>(machine: &mut M, bits: M::Word) -> M::Word {
    let low = machine.raw_unary(Unary::Narrow(Lane::I32), bits);
    machine.raw_unary(Unary::FromSigned(Lane::F64), low)
}

/// The exact int32 projection of the binary64 `number` (`Value::number`'s integer test): its
/// saturating truncation, and whether that truncation round-trips to the same bits, which rejects
/// fractions, nonfinite values, saturation and -0. Returns `(integer, exact)`.
#[inline(always)]
pub fn exact_int32<M: MachineScalar>(machine: &mut M, number: M::Word) -> (M::Word, M::Word) {
    let integer = machine.raw_unary(Unary::ToSignedSaturating(Lane::I32), number);
    let round_trip = machine.raw_unary(Unary::FromSigned(Lane::F64), integer);
    let bits = machine.raw_unary(Unary::Bitcast(Lane::I64), number);
    let round_trip_bits = machine.raw_unary(Unary::Bitcast(Lane::I64), round_trip);
    let exact = machine.raw_compare(Relation::Equal, bits, round_trip_bits);
    (integer, exact)
}

/// The tagged word of the binary64 `number` under `Value::number`'s encoding, without a branch: an
/// exact int32 takes the int tag, a NaN the canonical NaN, and anything else its own bits.
#[inline(always)]
pub fn number_word<M: MachineScalar>(machine: &mut M, number: M::Word) -> M::Word {
    let (integer, is_integer) = exact_int32(machine, number);
    let bits = machine.raw_unary(Unary::Bitcast(Lane::I64), number);
    let integer_bits = machine.raw_unary(Unary::ZeroExtend(Lane::I64), integer);
    let int_tag = machine.raw_const(Lane::I64, ValueLayout::INT_TAG as i64);
    let integer_bits = machine.raw_binary(Binary::Or, integer_bits, int_tag);
    let encoded = machine.raw_select(is_integer, integer_bits, bits);
    let is_nan = machine.raw_compare(Relation::FloatUnordered, number, number);
    let canonical_nan = machine.raw_const(Lane::I64, ValueLayout::CANONICAL_NAN as i64);
    machine.raw_select(is_nan, canonical_nan, encoded)
}

/// The binary64 value of a Number the caller proved numeric, whose tagged word is `bits`: an int32
/// converts (`int32_as_f64`), any other word is its own double.
#[inline(always)]
pub fn known_number_f64<M: MachineScalar>(machine: &mut M, bits: M::Word) -> M::Word {
    let integer = is_int(&mut MachineTags(&mut *machine), bits);
    let int = int32_as_f64(machine, bits);
    let double = machine.raw_unary(Unary::Bitcast(Lane::F64), bits);
    machine.raw_select(integer, int, double)
}

/// The double bits of `number` and whether they are its cold encoding: a whole, signed-zero or NaN
/// result takes `number_word` (`truncated == number`, or unordered). Returns `(cold, bits)`.
#[inline(always)]
pub fn number_bits_unless_whole<M: MachineScalar>(
    machine: &mut M,
    number: M::Word,
) -> (M::Word, M::Word) {
    let bits = machine.raw_unary(Unary::Bitcast(Lane::I64), number);
    let truncated = machine.raw_unary(Unary::Truncate, number);
    let cold = machine.raw_compare(Relation::FloatUnorderedEqual, truncated, number);
    (cold, bits)
}

#[cfg(test)]
mod typeof_tests;
