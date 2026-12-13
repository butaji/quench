//! The dynamic word of a residual image (`aot::residual`, `Val::Dynamic`): a value whose kind the paths that reach it
//! disagree on, in one word that says what it holds. Its rows box a value of each kind and read the word's tag, written
//! once over the scalar machine, so the residual emitter runs them (`closed_code::scalar_machine`).
//!
//! The encoding (JavaScriptCore's: pointers bare, so the residual collector, which keeps a cell any word addresses,
//! marks through it as through any residual word):
//! - a Number is its binary64 bits, NaN canonical, plus `NUMBER_OFFSET`: every Number word is at least the offset,
//!   above every address;
//! - an object is its address, a multiple of the word;
//! - an array is its address plus `ARRAY_TAG`;
//! - a string value is its address plus `STRING_TAG`, inside its length word;
//! - `null` is 0, `undefined` the residual's absent object word (`closed_code::UNDEFINED_WORD`), `false` and `true` `FALSE_WORD` and `TRUE_WORD`: constants below
//!   `SMALL_WORDS`, which no address reaches (the first page is never mapped).
use super::machine::Staged;
use super::machine::{Binary, Lane, MachineScalar, Relation, Unary};
use crate::value::ValueLayout;

/// What a binary64's bits are offset by in a Number's word: past every user-space address.
pub const NUMBER_OFFSET: i64 = 1 << 49;
/// What an object's address is tagged by: nothing.
pub const OBJECT_TAG: i64 = 0;
/// What an array's address is tagged by.
pub const ARRAY_TAG: i64 = 4;
/// What a string value's address is tagged by, and the low bits of a word its alignment leaves for a tag.
pub const STRING_TAG: i64 = 2;
pub const TAG_BITS: i64 = 7;
/// The word of `null`.
pub const NULL_WORD: i64 = 0;
/// The words of `false` and `true`, which differ in their low bit alone.
pub const FALSE_WORD: i64 = 6;
pub const TRUE_WORD: i64 = 7;
/// The words below this are constants, never an address.
pub const SMALL_WORDS: i64 = 8;

/// The word of the binary64 `number`.
#[inline(always)]
pub fn boxed_number<M: MachineScalar>(machine: &mut M, number: M::Word) -> M::Word {
    let bits = machine.raw_unary(Staged::WITNESS, Unary::Bitcast(Lane::I64), number);
    let is_nan = machine.raw_compare(Staged::WITNESS, Relation::FloatUnordered, number, number);
    let canonical = machine.raw_const(Staged::WITNESS, Lane::I64, ValueLayout::CANONICAL_NAN as i64);
    let bits = machine.raw_select(Staged::WITNESS, is_nan, canonical, bits);
    machine.raw_binary_imm(Staged::WITNESS, Binary::Add, bits, NUMBER_OFFSET)
}

/// The word of the binary64 `number` the build holds: `boxed_number`'s, folded.
pub fn number_word(number: f64) -> i64 {
    let bits = match number.is_nan() {
        true => ValueLayout::CANONICAL_NAN,
        false => number.to_bits(),
    };
    (bits as i64).wrapping_add(NUMBER_OFFSET)
}

/// The word of `address`, an address tagged `tag` where it is one, and a constant word (`null`'s, `undefined`'s) where
/// it is below `SMALL_WORDS`.
pub fn boxed_nullable<M: MachineScalar>(machine: &mut M, address: M::Word, tag: i64) -> M::Word {
    let tagged = machine.raw_binary_imm(Staged::WITNESS, Binary::Add, address, tag);
    let constant = machine.raw_compare_imm(Staged::WITNESS, Relation::UnsignedLess, address, SMALL_WORDS);
    machine.raw_select(Staged::WITNESS, constant, address, tagged)
}

/// The binary64 a word that holds a Number holds.
#[inline(always)]
pub fn unboxed_number<M: MachineScalar>(machine: &mut M, word: M::Word) -> M::Word {
    let bits = machine.raw_binary_imm(Staged::WITNESS, Binary::Sub, word, NUMBER_OFFSET);
    machine.raw_unary(Staged::WITNESS, Unary::Bitcast(Lane::F64), bits)
}

/// The word of the boolean byte `byte` (0 or 1).
#[inline(always)]
pub fn boxed_boolean<M: MachineScalar>(machine: &mut M, byte: M::Word) -> M::Word {
    let wide = machine.raw_unary(Staged::WITNESS, Unary::ZeroExtend(Lane::I64), byte);
    machine.raw_binary_imm(Staged::WITNESS, Binary::Add, wide, FALSE_WORD)
}

/// Whether `word` holds a Number.
#[inline(always)]
pub fn is_number<M: MachineScalar>(machine: &mut M, word: M::Word) -> M::Word {
    machine.raw_compare_imm(Staged::WITNESS, Relation::UnsignedGreaterEqual, word, NUMBER_OFFSET)
}

/// Whether `word` holds `null` or `undefined` (held as `undefined_word`).
pub fn is_nullish<M: MachineScalar>(
    machine: &mut M,
    word: M::Word,
    undefined_word: i64,
) -> M::Word {
    let null = machine.raw_compare_imm(Staged::WITNESS, Relation::Equal, word, NULL_WORD);
    let undefined = machine.raw_compare_imm(Staged::WITNESS, Relation::Equal, word, undefined_word);
    machine.raw_binary(Staged::WITNESS, Binary::Or, null, undefined)
}

/// Whether `word` holds a boolean.
#[inline(always)]
pub fn is_boolean<M: MachineScalar>(machine: &mut M, word: M::Word) -> M::Word {
    let raised = machine.raw_binary_imm(Staged::WITNESS, Binary::Or, word, TRUE_WORD ^ FALSE_WORD);
    machine.raw_compare_imm(Staged::WITNESS, Relation::Equal, raised, TRUE_WORD)
}

/// Whether `word` holds an address tagged `tag`: an object's (`OBJECT_TAG`) or a string value's (`STRING_TAG`).
#[inline(always)]
pub fn is_tagged<M: MachineScalar>(machine: &mut M, word: M::Word, tag: i64) -> M::Word {
    let low = machine.raw_binary_imm(Staged::WITNESS, Binary::And, word, TAG_BITS);
    let tagged = machine.raw_compare_imm(Staged::WITNESS, Relation::Equal, low, tag);
    let above = machine.raw_compare_imm(Staged::WITNESS, Relation::UnsignedGreaterEqual, word, SMALL_WORDS);
    let below = machine.raw_compare_imm(Staged::WITNESS, Relation::UnsignedLess, word, NUMBER_OFFSET);
    let address = machine.raw_binary(Staged::WITNESS, Binary::And, above, below);
    machine.raw_binary(Staged::WITNESS, Binary::And, tagged, address)
}

/// Whether `word` holds a value whose `typeof` is `TYPEOF_NAMES[name]`, `undefined` held as `undefined_word`: a word
/// holds no function, symbol or bigint, and `null`'s `typeof` is "object".
#[inline(always)]
pub fn typeof_is<M: MachineScalar>(
    machine: &mut M,
    word: M::Word,
    name: usize,
    undefined_word: i64,
) -> M::Word {
    use crate::bytecode::typeof_name_index as index;
    match Some(name) {
        at if at == index("undefined") => {
            machine.raw_compare_imm(Staged::WITNESS, Relation::Equal, word, undefined_word)
        }
        at if at == index("object") => {
            let null = machine.raw_compare_imm(Staged::WITNESS, Relation::Equal, word, NULL_WORD);
            let object = is_tagged(machine, word, OBJECT_TAG);
            let array = is_tagged(machine, word, ARRAY_TAG);
            let either = machine.raw_binary(Staged::WITNESS, Binary::Or, object, array);
            machine.raw_binary(Staged::WITNESS, Binary::Or, null, either)
        }
        at if at == index("boolean") => is_boolean(machine, word),
        at if at == index("number") => is_number(machine, word),
        at if at == index("string") => is_tagged(machine, word, STRING_TAG),
        _ => machine.raw_const(Staged::WITNESS, Lane::I8, 0),
    }
}

/// Whether two words are one: the identity of the values they hold, where neither is a Number or a string value.
#[inline(always)]
pub fn same<M: MachineScalar>(machine: &mut M, left: M::Word, right: M::Word) -> M::Word {
    machine.raw_compare(Staged::WITNESS, Relation::Equal, left, right)
}

/// Whether `word` holds the binary64 `number`: a Number equal to it (NaN equal to none, the zeros to each other).
#[inline(always)]
pub fn number_equal<M: MachineScalar>(machine: &mut M, word: M::Word, number: M::Word) -> M::Word {
    let is = is_number(machine, word);
    let held = unboxed_number(machine, word);
    let equal = machine.raw_compare(Staged::WITNESS, Relation::FloatEqual, held, number);
    machine.raw_binary(Staged::WITNESS, Binary::And, is, equal)
}
