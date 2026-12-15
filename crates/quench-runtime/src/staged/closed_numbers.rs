//! The number, arithmetic and control words of a closed function, as staged rules over the machine primitives.
//! The representations of a Number-or-absent value (a binary64 that holds an int32, NaN or the bits of `null`, and
//! the int32-or-absent word that holds the same value; the Number-or-undefined binary64 that holds any Number beside
//! `undefined`), the integer arithmetic of int64 and int32 values, and the
//! branches, selections and dispatch of a closed function's blocks. Each rule is written once over `MachineScalar`
//! or `MachineFlow`; a backend (the Cranelift builder of `quench-compiled`'s `closed_code`) only supplies the
//! primitives. The absent words a closed function's values hold are
//! `ValueLayout`'s (the one home, which the image support object includes too).

use super::value_encoding::ValueLayout;
use super::machine::{Binary, Lane, MachineScalar, Relation, Staged, Unary};
#[cfg(not(stencil_build))]
use super::machine::MachineFlow;

// ---- Numbers: the representations of a Number-or-absent value ----

/// A value a closed word holds whole, with no record of its own: `undefined` or `null`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Absent {
    Undefined,
    Null,
}

/// The word `absent` is among objects and strings (`closed::Rep::Word`): 0 for `null`, `ValueLayout::UNDEFINED_WORD` for
/// `undefined`, both below every record's address.
const fn absent_bits(absent: Absent) -> i64 {
    match absent {
        Absent::Undefined => ValueLayout::UNDEFINED_WORD,
        Absent::Null => ValueLayout::NULL_WORD,
    }
}

/// The word of `absent` (`absent_bits`).
pub fn absent_word<M: MachineScalar>(m: &mut M, absent: Absent) -> M::Word {
    m.raw_const(Staged::WITNESS, Lane::I64, absent_bits(absent))
}

/// The bytes a data cell holds `absent` in, as its word (`absent_bits`).
pub const fn absent_bytes(absent: Absent) -> [u8; 8] {
    absent_bits(absent).to_le_bytes()
}

/// The integer constant `bits` of `lane` (an int32, a word, a byte).
pub fn constant<M: MachineScalar>(m: &mut M, lane: Lane, bits: i64) -> M::Word {
    m.raw_const(Staged::WITNESS, lane, bits)
}

/// The binary64 constant `value`.
pub fn number<M: MachineScalar>(m: &mut M, value: f64) -> M::Word {
    m.raw_const(Staged::WITNESS, Lane::F64, value.to_bits() as i64)
}

/// An int32 widened to the binary64 that holds it exactly (the join of an int32 fact and a Number one).
pub fn widen<M: MachineScalar>(m: &mut M, int32: M::Word) -> M::Word {
    m.raw_unary(Staged::WITNESS, Unary::FromSigned(Lane::F64), int32)
}

/// A binary64 a fact proves an int32 (a relation held of an int32 or `undefined`, which NaN fails) as that int32.
pub fn narrow<M: MachineScalar>(m: &mut M, number: M::Word) -> M::Word {
    m.raw_unary(Staged::WITNESS, Unary::ToSignedSaturating(Lane::I32), number)
}

/// Whether a binary64 that holds an int32 or NaN for an absent value (`undefined`, `null`) holds the int32: the
/// union's tag, read off its word.
pub fn present<M: MachineScalar>(m: &mut M, number: M::Word) -> M::Word {
    m.raw_compare(Staged::WITNESS, Relation::FloatEqual, number, number)
}

/// The Number a relation or arithmetic reads an int32-or-absent word as: its int32, 0 for `null` (`ValueLayout::NULL_INT32`, whose
/// low half is 0), NaN for `undefined`.
pub fn optional_null_zero<M: MachineScalar>(m: &mut M, word: M::Word) -> M::Word {
    let int32 = m.raw_unary(Staged::WITNESS, Unary::Narrow(Lane::I32), word);
    let value = widen(m, int32);
    let nan = number(m, f64::NAN);
    let undefined = m.raw_compare_imm(Staged::WITNESS, Relation::Equal, word, ValueLayout::ABSENT_INT32);
    m.raw_select(Staged::WITNESS, undefined, nan, value)
}

/// The Number a relation or arithmetic reads a Number-or-absent binary64 `number` as: 0 where it holds `null`
/// (`ValueLayout::NULL_NUMBER`), else itself (`undefined`'s NaN stays NaN).
pub fn null_as_zero<M: MachineScalar>(m: &mut M, number: M::Word) -> M::Word {
    let null = null_number(m, number);
    // The bits of +0.0 are 0.
    let zero = m.raw_const(Staged::WITNESS, Lane::F64, 0);
    m.raw_select(Staged::WITNESS, null, zero, number)
}

/// Whether an int32-or-absent word (`ValueLayout::ABSENT_INT32`) holds an int32.
pub fn optional_present<M: MachineScalar>(m: &mut M, word: M::Word) -> M::Word {
    // A sign-extended int32 is at least `i32::MIN`; both absent words lie below it.
    m.raw_compare_imm(Staged::WITNESS, Relation::SignedGreaterEqual, word, i64::from(i32::MIN))
}

/// The int32-or-absent word split into its int32 (its low half, which an absent word holds as 0) and the flag that
/// it holds an int32. The flag is read first, so the word is still whole where it is tested.
pub fn optional_int<M: MachineScalar>(m: &mut M, word: M::Word) -> (M::Word, M::Word) {
    let present = optional_present(m, word);
    let int32 = m.raw_unary(Staged::WITNESS, Unary::Narrow(Lane::I32), word);
    (int32, present)
}

/// The truthiness of an int32-or-absent word as a flag that is nonzero where its int32 is: both absent words have a
/// low half of 0, so ToBoolean reads them as `false`.
pub fn optional_truthy<M: MachineScalar>(m: &mut M, word: M::Word) -> M::Word {
    let int32 = m.raw_unary(Staged::WITNESS, Unary::Narrow(Lane::I32), word);
    m.raw_compare_imm(Staged::WITNESS, Relation::NotEqual, int32, 0)
}

/// An int32-or-absent word as the Number it reads as: its int32, or NaN for `undefined` (and for `null` where an
/// operator that reads `null` as NaN never sees one, `ops::numeric`).
pub fn optional_number<M: MachineScalar>(m: &mut M, word: M::Word) -> M::Word {
    let int32 = m.raw_unary(Staged::WITNESS, Unary::Narrow(Lane::I32), word);
    let value = widen(m, int32);
    let nan = number(m, f64::NAN);
    let present = optional_present(m, word);
    m.raw_select(Staged::WITNESS, present, value, nan)
}

/// An int32 as the int32-or-absent word: sign-extended, which no absent word is.
pub fn optional_of_int32<M: MachineScalar>(m: &mut M, int32: M::Word) -> M::Word {
    m.raw_unary(Staged::WITNESS, Unary::SignExtend(Lane::I64), int32)
}

/// An absent value's word among objects and strings (`absent_bits`: `null`'s or `undefined`'s) as the int32-or-absent
/// word: `ValueLayout::NULL_INT32` for `null`, `ValueLayout::ABSENT_INT32` for `undefined`.
pub fn optional_of_absent<M: MachineScalar>(m: &mut M, word: M::Word) -> M::Word {
    let null = m.raw_compare_imm(Staged::WITNESS, Relation::Equal, word, absent_bits(Absent::Null));
    let null_word = m.raw_const(Staged::WITNESS, Lane::I64, ValueLayout::NULL_INT32);
    let undefined_word = m.raw_const(Staged::WITNESS, Lane::I64, ValueLayout::ABSENT_INT32);
    m.raw_select(Staged::WITNESS, null, null_word, undefined_word)
}

/// A binary64 that holds an int32 or NaN for an absent value as the int32-or-absent word: `null`'s NaN
/// (`ValueLayout::NULL_NUMBER`) as `ValueLayout::NULL_INT32`, any other NaN as `undefined`'s `ValueLayout::ABSENT_INT32`.
pub fn optional_of_number<M: MachineScalar>(m: &mut M, number: M::Word) -> M::Word {
    let int32 = m.raw_unary(Staged::WITNESS, Unary::ToSignedSaturating(Lane::I32), number);
    let word = m.raw_unary(Staged::WITNESS, Unary::SignExtend(Lane::I64), int32);
    let null = null_number(m, number);
    let null_word = m.raw_const(Staged::WITNESS, Lane::I64, ValueLayout::NULL_INT32);
    let undefined_word = m.raw_const(Staged::WITNESS, Lane::I64, ValueLayout::ABSENT_INT32);
    let absent = m.raw_select(Staged::WITNESS, null, null_word, undefined_word);
    let present = present(m, number);
    m.raw_select(Staged::WITNESS, present, word, absent)
}

/// The IEEE bits of the binary64 `number`, which tell `undefined`'s NaN from `null`'s (`ValueLayout::NULL_NUMBER`).
pub fn number_bits<M: MachineScalar>(m: &mut M, number: M::Word) -> M::Word {
    m.raw_unary(Staged::WITNESS, Unary::Bitcast(Lane::I64), number)
}

/// The binary64 whose IEEE bits are `bits`: `number_bits`'s inverse, which a catch reads a thrown Number's payload
/// through.
pub fn number_from_bits<M: MachineScalar>(m: &mut M, bits: M::Word) -> M::Word {
    m.raw_unary(Staged::WITNESS, Unary::Bitcast(Lane::F64), bits)
}

/// Whether the Number-or-absent binary64 `number` is `null` (`ValueLayout::NULL_NUMBER`).
pub fn null_number<M: MachineScalar>(m: &mut M, number: M::Word) -> M::Word {
    let bits = number_bits(m, number);
    m.raw_compare_imm(Staged::WITNESS, Relation::Equal, bits, ValueLayout::NULL_NUMBER as i64)
}

/// Whether two Number-or-absent binary64s are equal, strictly or loosely: equal numbers (NaN is no number such a value
/// holds), or, strictly, one absent value twice (its NaN's bits, `undefined`'s or `null`'s `ValueLayout::NULL_NUMBER`), loosely,
/// any two absent values (`undefined == null`).
pub fn absent_equal<M: MachineScalar>(m: &mut M, [left, right]: [M::Word; 2], strict: bool) -> M::Word {
    let numbers = m.raw_compare(Staged::WITNESS, Relation::FloatEqual, left, right);
    let absent = if strict {
        let bits = [number_bits(m, left), number_bits(m, right)];
        m.raw_compare(Staged::WITNESS, Relation::Equal, bits[0], bits[1])
    } else {
        let left_absent = m.raw_compare(Staged::WITNESS, Relation::FloatUnordered, left, left);
        let right_absent = m.raw_compare(Staged::WITNESS, Relation::FloatUnordered, right, right);
        m.raw_binary(Staged::WITNESS, Binary::And, left_absent, right_absent)
    };
    m.raw_binary(Staged::WITNESS, Binary::Or, numbers, absent)
}

/// An int32-or-absent word as the binary64 Number-or-absent value that holds it: its int32, `null`'s NaN
/// (`ValueLayout::NULL_NUMBER`) for `ValueLayout::NULL_INT32`, `undefined`'s for `ValueLayout::ABSENT_INT32`. A conversion of the value, which keeps `null`
/// apart, where `optional_number` is a read of it.
pub fn optional_as_number<M: MachineScalar>(m: &mut M, word: M::Word) -> M::Word {
    let value = optional_number(m, word);
    let null = m.raw_compare_imm(Staged::WITNESS, Relation::Equal, word, ValueLayout::NULL_INT32);
    let null_value = m.raw_const(Staged::WITNESS, Lane::F64, ValueLayout::NULL_NUMBER as i64);
    m.raw_select(Staged::WITNESS, null, null_value, value)
}

// ---- Number-or-undefined binary64: any Number, NaN included, or `undefined` as `ValueLayout::UNDEFINED_NUMBER` ----

/// The binary64 bits of `absent` where a binary64 holds it: `ValueLayout::UNDEFINED_NUMBER` for `undefined`,
/// `ValueLayout::NULL_NUMBER` for `null`.
pub const fn absent_number_bits(absent: Absent) -> u64 {
    match absent {
        Absent::Undefined => ValueLayout::UNDEFINED_NUMBER,
        Absent::Null => ValueLayout::NULL_NUMBER,
    }
}

/// The binary64 of `absent` (`absent_number_bits`).
pub fn absent_number<M: MachineScalar>(m: &mut M, absent: Absent) -> M::Word {
    m.raw_const(Staged::WITNESS, Lane::F64, absent_number_bits(absent) as i64)
}

/// Whether a Number-or-undefined binary64 holds a Number: its bits are not `ValueLayout::UNDEFINED_NUMBER`'s.
pub fn maybe_present<M: MachineScalar>(m: &mut M, word: M::Word) -> M::Word {
    let bits = number_bits(m, word);
    m.raw_compare_imm(Staged::WITNESS, Relation::NotEqual, bits, ValueLayout::UNDEFINED_NUMBER as i64)
}

/// A Number-or-undefined binary64 read as a Number, once where it is read: itself, any NaN (`undefined`'s among
/// them) as the canonical NaN, so no Number value carries an absent value's payload.
pub fn maybe_number<M: MachineScalar>(m: &mut M, word: M::Word) -> M::Word {
    let number = present(m, word);
    let nan = m.raw_const(Staged::WITNESS, Lane::F64, ValueLayout::CANONICAL_NAN as i64);
    m.raw_select(Staged::WITNESS, number, word, nan)
}

/// An absent value's word among objects and strings (`absent_bits`) as the Number-or-undefined binary64:
/// `undefined`'s as `ValueLayout::UNDEFINED_NUMBER`; `null`'s, which no Number-or-undefined value holds, as
/// `ValueLayout::NULL_NUMBER`, so the conversion is total.
pub fn maybe_of_absent<M: MachineScalar>(m: &mut M, word: M::Word) -> M::Word {
    let null = m.raw_compare_imm(Staged::WITNESS, Relation::Equal, word, absent_bits(Absent::Null));
    let null_number = absent_number(m, Absent::Null);
    let undefined_number = absent_number(m, Absent::Undefined);
    m.raw_select(Staged::WITNESS, null, null_number, undefined_number)
}

/// An int32-or-absent word as the Number-or-undefined binary64: its int32 widened, `ValueLayout::ABSENT_INT32` as
/// `ValueLayout::UNDEFINED_NUMBER`, `ValueLayout::NULL_INT32` as `ValueLayout::NULL_NUMBER`.
pub fn maybe_of_optional<M: MachineScalar>(m: &mut M, word: M::Word) -> M::Word {
    let int32 = m.raw_unary(Staged::WITNESS, Unary::Narrow(Lane::I32), word);
    let value = widen(m, int32);
    let null = m.raw_compare_imm(Staged::WITNESS, Relation::Equal, word, ValueLayout::NULL_INT32);
    let null_number = absent_number(m, Absent::Null);
    let undefined_number = absent_number(m, Absent::Undefined);
    let absent = m.raw_select(Staged::WITNESS, null, null_number, undefined_number);
    let present = optional_present(m, word);
    m.raw_select(Staged::WITNESS, present, value, absent)
}

/// Whether a Number-or-undefined binary64 holds an absent value: `undefined`'s or `null`'s bits.
fn maybe_absent<M: MachineScalar>(m: &mut M, bits: M::Word) -> M::Word {
    let undefined = m.raw_compare_imm(Staged::WITNESS, Relation::Equal, bits, ValueLayout::UNDEFINED_NUMBER as i64);
    let null = m.raw_compare_imm(Staged::WITNESS, Relation::Equal, bits, ValueLayout::NULL_NUMBER as i64);
    m.raw_binary(Staged::WITNESS, Binary::Or, undefined, null)
}

/// Whether two Number-or-undefined binary64s are equal, strictly or loosely: equal Numbers (NaN equals none, as its
/// absent values' payloads are NaNs too), or, strictly, one absent value twice, loosely, any two absent values.
pub fn maybe_equal<M: MachineScalar>(m: &mut M, [left, right]: [M::Word; 2], strict: bool) -> M::Word {
    let numbers = m.raw_compare(Staged::WITNESS, Relation::FloatEqual, left, right);
    let bits = [number_bits(m, left), number_bits(m, right)];
    let left_absent = maybe_absent(m, bits[0]);
    let paired = if strict {
        m.raw_compare(Staged::WITNESS, Relation::Equal, bits[0], bits[1])
    } else {
        maybe_absent(m, bits[1])
    };
    let absent = m.raw_binary(Staged::WITNESS, Binary::And, left_absent, paired);
    m.raw_binary(Staged::WITNESS, Binary::Or, numbers, absent)
}

/// The representation a Number operand's word holds: an int32, a binary64, an int32-or-absent word, or a
/// Number-or-undefined binary64 whose Number side is no int32 (`ValueLayout::UNDEFINED_NUMBER`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NumberHeld {
    Int32,
    Float64,
    Optional,
    MaybeNumber,
}

/// How an operand that may be absent reads as a binary64: `null` as 0 where a relation or arithmetic reads it so
/// (`Zero`), as NaN otherwise (`Nan`, where `undefined` is NaN too), and as a binary64 that keeps `null` apart from
/// `undefined` where an equality compares it (`Distinct`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reading {
    Zero,
    Nan,
    Distinct,
}

/// The binary64 that the Number operand `word` of `held` reads as under `reading`: an int32 widened exactly, a binary64
/// as itself (`null` as 0 under `Zero`), an int32-or-absent word by `reading`'s conversion, a Number-or-undefined
/// binary64 as its Number (`maybe_number`).
pub fn number_of<M: MachineScalar>(m: &mut M, word: M::Word, held: NumberHeld, reading: Reading) -> M::Word {
    match (held, reading) {
        (NumberHeld::Int32, _) => widen(m, word),
        (NumberHeld::Float64, Reading::Zero) => null_as_zero(m, word),
        (NumberHeld::Float64, _) => word,
        (NumberHeld::Optional, Reading::Zero) => optional_null_zero(m, word),
        (NumberHeld::Optional, Reading::Nan) => optional_number(m, word),
        (NumberHeld::Optional, Reading::Distinct) => optional_as_number(m, word),
        (NumberHeld::MaybeNumber, Reading::Zero) => {
            let number = null_as_zero(m, word);
            maybe_number(m, number)
        }
        (NumberHeld::MaybeNumber, Reading::Nan) => maybe_number(m, word),
        // Its own bits keep `undefined` apart; an equality compares them by `maybe_equal`.
        (NumberHeld::MaybeNumber, Reading::Distinct) => word,
    }
}

/// `word`, an object's address, `null`'s 0 or `undefined`'s `ValueLayout::UNDEFINED_WORD`, with `undefined` read as `null`: the one
/// word a loose equality or a truthiness test reads both as. An object's address is word aligned (its low bit is 0),
/// so clearing the low bit keeps it and makes `undefined` `null`: one instruction, no compare.
pub fn absent_as_null<M: MachineScalar>(m: &mut M, word: M::Word) -> M::Word {
    m.raw_binary_imm(Staged::WITNESS, Binary::And, word, !ValueLayout::UNDEFINED_WORD)
}

// ---- Arithmetic: the integer operations of int64 and int32 values ----

/// The int32 `value` plus one.
pub fn incremented<M: MachineScalar>(m: &mut M, value: M::Word) -> M::Word {
    m.raw_binary_imm(Staged::WITNESS, Binary::Add, value, 1)
}

/// The int32 `int32` sign-extended to a word.
pub fn sign_extended<M: MachineScalar>(m: &mut M, int32: M::Word) -> M::Word {
    m.raw_unary(Staged::WITNESS, Unary::SignExtend(Lane::I64), int32)
}

/// The int64 `value` plus `by`.
pub fn offset<M: MachineScalar>(m: &mut M, value: M::Word, by: i64) -> M::Word {
    m.raw_binary_imm(Staged::WITNESS, Binary::Add, value, by)
}

/// The int64 `first` less `second`.
pub fn difference<M: MachineScalar>(m: &mut M, first: M::Word, second: M::Word) -> M::Word {
    m.raw_binary(Staged::WITNESS, Binary::Sub, first, second)
}

/// The int64 `value` times `by`.
pub fn scaled<M: MachineScalar>(m: &mut M, value: M::Word, by: i64) -> M::Word {
    m.raw_binary_imm(Staged::WITNESS, Binary::Mul, value, by)
}

/// The int64 `first` plus `second`.
pub fn sum<M: MachineScalar>(m: &mut M, first: M::Word, second: M::Word) -> M::Word {
    m.raw_binary(Staged::WITNESS, Binary::Add, first, second)
}

/// The int32 low word of the int64 `wide`, which holds an int32 by its fact.
pub fn truncated<M: MachineScalar>(m: &mut M, wide: M::Word) -> M::Word {
    m.raw_unary(Staged::WITNESS, Unary::Narrow(Lane::I32), wide)
}

/// Whether the int64 `value` is at least 0, as a boolean byte (a loop's reach over its iterations).
pub fn non_negative<M: MachineScalar>(m: &mut M, value: M::Word) -> M::Word {
    m.raw_compare_imm(Staged::WITNESS, Relation::SignedGreaterEqual, value, 0)
}

/// The int64 tests `first` and `second` both hold (each is 0 or 1).
pub fn conjoin<M: MachineScalar>(m: &mut M, first: M::Word, second: M::Word) -> M::Word {
    m.raw_binary(Staged::WITNESS, Binary::And, first, second)
}

/// A count a word holds that its fact proves below 2^31 (a line's length), as its int32.
pub fn count<M: MachineScalar>(m: &mut M, word: M::Word) -> M::Word {
    m.raw_unary(Staged::WITNESS, Unary::Narrow(Lane::I32), word)
}

/// Whether `word` is 0, as a boolean byte (an iterator result's `done`, its line's address null past the last).
pub fn is_null<M: MachineScalar>(m: &mut M, word: M::Word) -> M::Word {
    m.raw_compare_imm(Staged::WITNESS, Relation::Equal, word, 0)
}

// ---- Control: the transfers, selections and dispatch of a closed function's blocks ----

/// Whether the word `word` is the constant `bits`, as a condition's byte: the compare an edge test makes of a word home.
pub fn word_is<M: MachineScalar>(m: &mut M, word: M::Word, bits: i64) -> M::Word {
    m.raw_compare_imm(Staged::WITNESS, Relation::Equal, word, bits)
}

/// Goes to `absent` where the pointer `word` is `null` (0) or `undefined` (`ValueLayout::UNDEFINED_WORD`), else to `present`.
#[cfg(not(stencil_build))]
pub fn branch_on_nullish<M: MachineFlow>(m: &mut M, word: M::Word, present: M::Block, absent: M::Block) {
    let nullish = m.raw_compare_imm(Staged::WITNESS, Relation::UnsignedLessEqual, word, ValueLayout::UNDEFINED_WORD);
    m.branch_if(Staged::WITNESS, nullish, (absent, &[]), (present, &[]));
}

/// The value of `table` at the word `index` (in its bounds), selected without a branch.
pub fn chosen<M: MachineScalar>(m: &mut M, index: M::Word, table: &[M::Word]) -> M::Word {
    let (first, rest) = table.split_first().expect("a table with a value");
    rest.iter().enumerate().fold(*first, |chosen, (at, value)| {
        let here = m.raw_compare_imm(Staged::WITNESS, Relation::Equal, index, at as i64 + 1);
        m.raw_select(Staged::WITNESS, here, *value, chosen)
    })
}

/// `value` where `test` is not zero, else `otherwise`.
pub fn nonzero_or<M: MachineScalar>(m: &mut M, test: M::Word, value: M::Word, otherwise: M::Word) -> M::Word {
    m.raw_select(Staged::WITNESS, test, value, otherwise)
}

/// Goes to `below` where the int32 `index` is less than the int32 `bound` (signed), else to `past`.
#[cfg(not(stencil_build))]
pub fn branch_below<M: MachineFlow>(m: &mut M, index: M::Word, bound: M::Word, below: M::Block, past: M::Block) {
    let is_below = m.raw_compare(Staged::WITNESS, Relation::SignedLess, index, bound);
    m.branch_if(Staged::WITNESS, is_below, (below, &[]), (past, &[]));
}

/// Goes to `block` with `arguments`.
#[cfg(not(stencil_build))]
pub fn jump<M: MachineFlow>(m: &mut M, block: M::Block, arguments: &[M::Word]) {
    m.goto(Staged::WITNESS, block, arguments);
}

/// Goes to `then` with `arguments` where `test` is not zero, else to `otherwise`: a loop's back edge.
#[cfg(not(stencil_build))]
pub fn branch_with<M: MachineFlow>(
    m: &mut M,
    test: M::Word,
    (then, arguments): (M::Block, &[M::Word]),
    otherwise: M::Block,
) {
    m.branch_if(Staged::WITNESS, test, (then, arguments), (otherwise, &[]));
}

/// Goes to `then` where `test` is not zero, else to `otherwise`.
#[cfg(not(stencil_build))]
pub fn branch<M: MachineFlow>(m: &mut M, test: M::Word, then: M::Block, otherwise: M::Block) {
    m.branch_if(Staged::WITNESS, test, (then, &[]), (otherwise, &[]));
}

/// Returns `values` from the function.
#[cfg(not(stencil_build))]
pub fn ret<M: MachineFlow>(m: &mut M, values: &[M::Word]) {
    m.leave(Staged::WITNESS, values);
}

/// Dispatches on the class word `word` of a sealed class set: to each case's block where the word is its
/// class, else to `last` (the set is exact, so the last class needs no test).
#[cfg(not(stencil_build))]
pub fn dispatch<M: MachineFlow>(m: &mut M, word: M::Word, cases: &[(u32, M::Block)], last: M::Block) {
    for (class, arm) in cases {
        let next = m.new_block(Staged::WITNESS);
        let is = m.raw_compare_imm(Staged::WITNESS, Relation::Equal, word, i64::from(*class));
        m.branch_if(Staged::WITNESS, is, (*arm, &[]), (next, &[]));
        // `next`'s only predecessor is the test just built, so it is entered sealed.
        m.enter(Staged::WITNESS, next);
    }
    m.goto(Staged::WITNESS, last, &[]);
}

/// Goes on to `holds` where the edge's answer `asked` (0 or not) is `answer`, else to `differs`.
#[cfg(not(stencil_build))]
pub fn branch_on_answer<M: MachineFlow>(m: &mut M, asked: M::Word, answer: bool, holds: M::Block, differs: M::Block) {
    let code = if answer { Relation::Equal } else { Relation::NotEqual };
    let wrong = m.raw_compare_imm(Staged::WITNESS, code, asked, 0);
    m.branch_if(Staged::WITNESS, wrong, (differs, &[]), (holds, &[]));
}
