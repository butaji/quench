//! The word rules of a closed projection's accesses: the bounds tests and clamped indices of an element
//! access, the layout of a string value's length word, a closure set's member tag, a call's argument
//! record, the dispatch over a class set, and the growth write's element word. Each rule is written over
//! the machine primitives and names no Cranelift type: a lane stands for an `ir::Type` (the caller maps
//! it), and a memory access takes the flags the caller proved (`MachineAccess::Flags`). The emitter that
//! calls these keeps the plumbing that is Cranelift alone (blocks, stack slots, exception tables).
#![cfg(not(stencil_build))]

use super::machine::{
    Binary, EntrySource, Extend, Lane, MachineAccess, MachineFlow, MachineScalar, Relation, Staged,
    Unary,
};
use super::sealed::Held;

/// Bytes of a string value's length word, before its bytes.
pub const STRING_LENGTH_BYTES: i64 = 8;

/// The length word's flag of a string with a unit past ASCII.
pub const STRING_NON_ASCII: u64 = 1 << 63;

/// `undefined`'s word where a word holds it among objects and `null` (0): apart from `null`'s, so a strict equality
/// tells them apart, and on the first page, so a field access through it faults as through `null`.
pub const UNDEFINED_WORD: i64 = 1;

/// What a closure's record is aligned to, and the low bits of a closure set's word that hold its member's tag, which
/// that alignment frees.
pub const CLOSURE_RECORD_ALIGN: i64 = 16;
pub const CLOSURE_TAG_MASK: i64 = CLOSURE_RECORD_ALIGN - 1;

/// Bytes of one word of a call's argument record: a trampoline loads word `n` from `n` times this.
pub const RECORD_WORD_BYTES: u32 = 8;

/// A machine's `lane` constant whose bits are `bits` (an int32 or a binary64's IEEE bits).
pub fn lane_constant<M: MachineScalar>(m: &mut M, lane: Lane, bits: i64) -> M::Word {
    m.raw_const(Staged::WITNESS, lane, bits)
}

/// The low int32 of the 64-bit word `word` (an int32-or-absent's low half, `ABSENT_INT32`).
pub fn narrow_int32<M: MachineScalar>(m: &mut M, word: M::Word) -> M::Word {
    m.raw_unary(Staged::WITNESS, Unary::Narrow(Lane::I32), word)
}

/// The flag that `word` is nonzero, as a word of `i8` (a condition's byte).
pub fn is_nonzero<M: MachineScalar>(m: &mut M, word: M::Word) -> M::Word {
    m.raw_compare_imm(Staged::WITNESS, Relation::NotEqual, word, 0)
}

/// Whether the int32 `key` lies in `0..length` (words): the one comparison a read of an element tests.
pub fn in_bounds<M: MachineScalar>(m: &mut M, key: M::Word, length: M::Word) -> M::Word {
    m.raw_compare(Staged::WITNESS, Relation::UnsignedLess, key, length)
}

/// An int32 `key` against an array of `length` words: the index it reads at (`key` where it lies in `0..length`, else
/// 0, so the load stays in the array) and whether it lies there, the tag a read selects its element or `undefined` by.
pub fn bounded_index<M: MachineScalar>(m: &mut M, key: M::Word, length: M::Word) -> (M::Word, M::Word) {
    let within = in_bounds(m, key, length);
    let zero = m.raw_const(Staged::WITNESS, Lane::I32, 0);
    (m.raw_select(Staged::WITNESS, within, key, zero), within)
}

/// A Number `key`'s int32 truncation, and whether it converts back to the key exactly (an integer: -0 names element 0,
/// NaN none).
fn integral_truncation<M: MachineScalar>(m: &mut M, key: M::Word) -> (M::Word, M::Word) {
    let truncated = m.raw_unary(Staged::WITNESS, Unary::ToSignedSaturating(Lane::I32), key);
    let back = m.raw_unary(Staged::WITNESS, Unary::FromSigned(Lane::F64), truncated);
    (truncated, m.raw_compare(Staged::WITNESS, Relation::FloatEqual, back, key))
}

/// A Number `key` against an array of `length` words, unclamped: the int32 index it reads at (valid where `present`)
/// and whether it names an element there, an integer in `0..length`.
pub fn number_test<M: MachineScalar>(m: &mut M, key: M::Word, length: M::Word) -> (M::Word, M::Word) {
    let (truncated, integral) = integral_truncation(m, key);
    let within = in_bounds(m, truncated, length);
    (truncated, m.raw_binary(Staged::WITNESS, Binary::And, integral, within))
}

/// `number_test` with the index clamped to 0 where absent, so a fixed literal's load stays in the array.
pub fn bounded_number_index<M: MachineScalar>(
    m: &mut M,
    key: M::Word,
    length: M::Word,
) -> (M::Word, M::Word) {
    let (truncated, present) = number_test(m, key, length);
    let zero = m.raw_const(Staged::WITNESS, Lane::I32, 0);
    (m.raw_select(Staged::WITNESS, present, truncated, zero), present)
}

/// A Number `key` that is an integer or an infinity (`Val::Integer`), against an array of `length` words: the int32
/// index it reads at (`key` where it lies in `0..length`, else 0, valid where `present`) and whether it lies there. The
/// conversion is the key's value saturated (no NaN, no fraction), so one unsigned compare of the 64-bit value tests the bounds.
pub fn integer_index<M: MachineScalar>(m: &mut M, key: M::Word, length: M::Word) -> (M::Word, M::Word) {
    let wide = integer_key(m, key);
    let within = wide_in_bounds(m, wide, length);
    let index = narrowed_index(m, wide);
    let zero = m.raw_const(Staged::WITNESS, Lane::I32, 0);
    (m.raw_select(Staged::WITNESS, within, index, zero), within)
}

/// The 64-bit key a Number that is an integer or an infinity (`Val::Integer`) names: its value, saturated past `i64`
/// (an infinity or a magnitude past 2^63 lies past every array, as the saturated word does).
pub fn integer_key<M: MachineScalar>(m: &mut M, key: M::Word) -> M::Word {
    m.raw_unary(Staged::WITNESS, Unary::ToSignedSaturating(Lane::I64), key)
}

/// Whether the 64-bit key `wide` lies in `0..length` (an int32 count of words): one unsigned compare.
pub fn wide_in_bounds<M: MachineScalar>(m: &mut M, wide: M::Word, length: M::Word) -> M::Word {
    let bound = m.raw_unary(Staged::WITNESS, Unary::ZeroExtend(Lane::I64), length);
    m.raw_compare(Staged::WITNESS, Relation::UnsignedLess, wide, bound)
}

/// The int32 index of the 64-bit key `wide`, where it lies within an array's int32 length.
pub fn narrowed_index<M: MachineScalar>(m: &mut M, wide: M::Word) -> M::Word {
    m.raw_unary(Staged::WITNESS, Unary::Narrow(Lane::I32), wide)
}

/// Whether every key `base + low` and `base + reach + high` lies in `0..length` (int64 words, signed): the entry
/// guard of an access whose key advances by `reach` over the loop's iterations (`reach` 0 where it does not).
pub fn keys_within<M: MachineScalar>(
    m: &mut M,
    base: M::Word,
    reach: M::Word,
    (low, high): (i64, i64),
    length: M::Word,
) -> M::Word {
    let first = m.raw_binary_imm(Staged::WITNESS, Binary::Add, base, low);
    let far = m.raw_binary(Staged::WITNESS, Binary::Add, base, reach);
    let far = m.raw_binary_imm(Staged::WITNESS, Binary::Add, far, high);
    let from_start = m.raw_compare_imm(Staged::WITNESS, Relation::SignedGreaterEqual, first, 0);
    let before_end = m.raw_compare(Staged::WITNESS, Relation::SignedLess, far, length);
    m.raw_binary(Staged::WITNESS, Binary::And, from_start, before_end)
}

/// The address of the bytes of the string value at `string`: past its length word.
pub fn string_bytes<M: MachineScalar>(m: &mut M, string: M::Word) -> M::Word {
    m.raw_binary_imm(Staged::WITNESS, Binary::Add, string, STRING_LENGTH_BYTES)
}

/// Whether the word `string` of a string that may be absent addresses one: `null`'s 0 and `undefined`'s word lie below
/// every string value's address.
pub fn string_present<M: MachineScalar>(m: &mut M, string: M::Word) -> M::Word {
    m.raw_compare_imm(Staged::WITNESS, Relation::UnsignedGreater, string, UNDEFINED_WORD)
}

/// The length word of the string value at `string`, its flag included. `flags` are the caller's proof of the
/// access (a string is immutable: trusted).
pub fn string_word<M: MachineAccess>(m: &mut M, flags: M::Flags, string: M::Word) -> M::Word {
    m.raw_load(Staged::WITNESS, Lane::I64, flags, string, 0)
}

/// The bytes and byte count of the string value at `string`.
pub fn string_text<M: MachineAccess>(m: &mut M, flags: M::Flags, string: M::Word) -> (M::Word, M::Word) {
    let word = string_word(m, flags, string);
    let count = m.raw_binary_imm(Staged::WITNESS, Binary::And, word, !(STRING_NON_ASCII as i64));
    (string_bytes(m, string), count)
}

/// Whether the length word `word` is an ASCII string's, whose byte count is its unit count.
pub fn string_ascii<M: MachineScalar>(m: &mut M, word: M::Word) -> M::Word {
    m.raw_compare_imm(Staged::WITNESS, Relation::SignedGreaterEqual, word, 0)
}

/// Whether the int32 `index` names a unit of the ASCII string whose length word is `word`: false for a string past
/// ASCII, whose flagged word no unsigned index lies below once the flag reads as a negative bound.
pub fn ascii_unit_within<M: MachineScalar>(m: &mut M, word: M::Word, index: M::Word) -> M::Word {
    let wide = m.raw_unary(Staged::WITNESS, Unary::SignExtend(Lane::I64), index);
    let below = m.raw_compare(Staged::WITNESS, Relation::UnsignedLess, wide, word);
    let ascii = string_ascii(m, word);
    m.raw_binary(Staged::WITNESS, Binary::And, below, ascii)
}

/// The int32 unit at the int32 `index` of the ASCII string value at `string`, an index `ascii_unit_within` proved.
pub fn ascii_unit<M: MachineAccess>(m: &mut M, flags: M::Flags, string: M::Word, index: M::Word) -> M::Word {
    let wide = m.raw_unary(Staged::WITNESS, Unary::ZeroExtend(Lane::I64), index);
    let at = m.raw_binary(Staged::WITNESS, Binary::Add, string, wide);
    m.raw_load_extended(
        Staged::WITNESS,
        Lane::I8,
        Extend::Zero,
        Lane::I32,
        flags,
        at,
        STRING_LENGTH_BYTES as i32,
    )
}

/// The word `lane` reads at `address`: a frame slot's (an out parameter, trusted: the frame owns it).
pub fn slot_word<M: MachineAccess>(m: &mut M, flags: M::Flags, lane: Lane, address: M::Word) -> M::Word {
    m.raw_load(Staged::WITNESS, lane, flags, address, 0)
}

/// The word of a closure set's member (`tag` in 1..=`CLOSURE_TAG_MASK`): the record address `word`
/// (`CLOSURE_RECORD_ALIGN`-aligned, 0 for a closure with no record) with the member's tag in its low bits.
pub fn tagged<M: MachineScalar>(m: &mut M, word: M::Word, tag: i64) -> M::Word {
    m.raw_binary_imm(Staged::WITNESS, Binary::Or, word, tag)
}

/// A closure set's word as its member's tag and its record's address.
pub fn untagged<M: MachineScalar>(m: &mut M, word: M::Word) -> (M::Word, M::Word) {
    let tag = m.raw_binary_imm(Staged::WITNESS, Binary::And, word, CLOSURE_TAG_MASK);
    let record = m.raw_binary_imm(Staged::WITNESS, Binary::And, word, !CLOSURE_TAG_MASK);
    (tag, record)
}

/// Stores each of `arguments` into the argument record `slot`, word `n` at `n` times `RECORD_WORD_BYTES`.
pub fn store_record<M: MachineAccess>(m: &mut M, slot: M::Slot, lane: Lane, arguments: &[M::Word]) {
    for (word, argument) in arguments.iter().enumerate() {
        let offset = (RECORD_WORD_BYTES * word as u32) as i32;
        m.slot_store(Staged::WITNESS, slot, lane, *argument, offset);
    }
}

/// A call of `callee` on `arguments` (already passed as the callee takes them): all of its results.
pub fn call<M: MachineAccess>(m: &mut M, callee: M::Function, arguments: &[M::Word]) -> Vec<M::Word> {
    m.call_function(Staged::WITNESS, callee, arguments)
}

/// The function a class set's dispatch table `table` holds for the class word `word`: the set is exact, so the word
/// indexes an entry, and the entry at `table + word * bytes` is read `lowest` classes back (the lowest class's bias is
/// the load's displacement, so the address is one operand). One load and one indirect call of `signature`.
#[allow(clippy::too_many_arguments)]
pub fn table_call<M: MachineAccess>(
    m: &mut M,
    source: impl EntrySource,
    flags: M::Flags,
    (table, lowest): (M::Word, i64),
    bytes: i64,
    word: M::Word,
    signature: M::Signature,
    arguments: &[M::Word],
) -> Vec<M::Word> {
    let offset = m.raw_binary_imm(Staged::WITNESS, Binary::Mul, word, bytes);
    let entry = m.raw_binary(Staged::WITNESS, Binary::Add, table, offset);
    let bias = i32::try_from(lowest * bytes).unwrap_or(i32::MAX);
    let callee = m.entry_target(Staged::WITNESS, source, flags, entry, -bias);
    m.call_signature(Staged::WITNESS, signature, callee, arguments)
}

/// The element word an element at `held` holds for `word`: every element takes a word at its index, an int32
/// sign-extended, a binary64 its bits, a boolean its byte widened.
pub fn element_word<M: MachineScalar>(m: &mut M, held: Held, word: M::Word) -> M::Word {
    match held {
        Held::Word => word,
        Held::Float64 => m.raw_unary(Staged::WITNESS, Unary::Bitcast(Lane::I64), word),
        Held::Int32 => m.raw_unary(Staged::WITNESS, Unary::SignExtend(Lane::I64), word),
        Held::Byte => m.raw_unary(Staged::WITNESS, Unary::ZeroExtend(Lane::I64), word),
    }
}

/// Continues where `flag` is nonzero, else where it is 0, each with no arguments.
pub fn branch_if<M: MachineFlow>(m: &mut M, flag: M::Word, taken: M::Block, otherwise: M::Block) {
    m.branch_if(Staged::WITNESS, flag, (taken, &[]), (otherwise, &[]));
}

/// Continues at the target of `entries` that `index` selects, the last entry for any index past the others.
pub fn table<M: MachineFlow>(m: &mut M, index: M::Word, entries: &[M::Block]) {
    let Some((last, cases)) = entries.split_last() else {
        return;
    };
    let jump_table = m.jump_table(Staged::WITNESS, cases, (*last, &[]));
    m.dispatch(Staged::WITNESS, index, jump_table);
}
