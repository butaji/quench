//! The word rules of a closed projection's accesses: the bounds tests and clamped indices of an element
//! access, the layout of a string value's length word, a closure set's member tag, a call's argument
//! record, the dispatch over a class set, and the growth write's element word. Each rule is written over
//! the machine primitives and names no Cranelift type: a lane stands for an `ir::Type` (the caller maps
//! it), and a memory access takes the flags the caller proved (`MachineAccess::Flags`). The emitter that
//! calls these keeps the plumbing that is Cranelift alone (blocks, stack slots, exception tables).
#![cfg(not(stencil_build))]

use super::machine::{
    Binary, EntrySource, Lane, MachineAccess, MachineFlow, MachineScalar, Relation, Staged,
    Unary,
};
use super::sealed::Held;

/// Bytes of a string value's length word, before its bytes.
pub const STRING_LENGTH_BYTES: i64 = 8;

/// The length word's flag of a string with a unit past ASCII.
pub const STRING_NON_ASCII: u64 = 1 << 63;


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

/// Whether the 64-bit key `wide` lies in `0..length` (an int32 count of words): one unsigned compare.
pub fn wide_in_bounds<M: MachineScalar>(m: &mut M, wide: M::Word, length: M::Word) -> M::Word {
    let bound = m.raw_unary(Staged::WITNESS, Unary::ZeroExtend(Lane::I64), length);
    m.raw_compare(Staged::WITNESS, Relation::UnsignedLess, wide, bound)
}

/// The int32 index of the 64-bit key `wide`, where it lies within an array's int32 length.
pub fn narrowed_index<M: MachineScalar>(m: &mut M, wide: M::Word) -> M::Word {
    m.raw_unary(Staged::WITNESS, Unary::Narrow(Lane::I32), wide)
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
