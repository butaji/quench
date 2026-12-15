//! The word rules of a closed projection's accesses: the bounds tests and clamped indices of an element
//! access, the layout of a string value's length word, a closure set's member tag, a call's argument
//! record, the dispatch over a class set, and the growth write's element word. Each rule is written over
//! the machine primitives and names no Cranelift type: a lane stands for an `ir::Type` (the caller maps
//! it), and a memory access takes the flags the caller proved (`MachineAccess::Flags`). The emitter that
//! calls these keeps the plumbing that is Cranelift alone (blocks, stack slots, exception tables).
#![cfg(not(stencil_build))]

use super::emitted_words::constant;
use super::machine::{Lane, MachineAccess, MachineScalar, Relation, Staged, Unary};
use super::sealed::Held;

/// Bytes of one word of a call's argument record: a trampoline loads word `n` from `n` times this.
pub const RECORD_WORD_BYTES: u32 = 8;

/// The flag that `word` is nonzero, as a word of `i8` (a condition's byte).
pub fn is_nonzero<M: MachineScalar>(m: &mut M, word: M::Word) -> M::Word {
    m.raw_compare_imm(Staged::WITNESS, Relation::NotEqual, word, 0)
}

/// Whether the 64-bit key `wide` lies in `0..length` (an int32 count of words): one unsigned compare.
pub fn wide_in_bounds<M: MachineScalar>(m: &mut M, wide: M::Word, length: M::Word) -> M::Word {
    let bound = m.raw_unary(Staged::WITNESS, Unary::ZeroExtend(Lane::I64), length);
    m.raw_compare(Staged::WITNESS, Relation::UnsignedLess, wide, bound)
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

/// The element word an element at `held` holds for `word`: every element takes a word at its index, an int32
/// sign-extended, a binary64 its bits, a boolean its byte widened.
pub fn element_word<M: MachineScalar>(m: &mut M, held: Held, word: M::Word) -> M::Word {
    match held {
        Held::Word | Held::Optional => word,
        Held::Float64 => m.raw_unary(Staged::WITNESS, Unary::Bitcast(Lane::I64), word),
        Held::Int32 => m.raw_unary(Staged::WITNESS, Unary::SignExtend(Lane::I64), word),
        Held::Byte => m.raw_unary(Staged::WITNESS, Unary::ZeroExtend(Lane::I64), word),
    }
}

/// Initialize a word-rounded activation slot before any view can read it.
pub fn clear_words<M: MachineAccess>(m: &mut M, slot: M::Slot, words: u32) {
    let zero = constant(m, Lane::I64, 0);
    for word in 0..words {
        let offset = (word * RECORD_WORD_BYTES) as i32;
        m.slot_store(Staged::WITNESS, slot, Lane::I64, zero, offset);
    }
}
