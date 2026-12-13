//! Staged rules of the u-jit projection: bodies of the Emit stage implementation, written once over the machine
//! traits, so only staged rules call machine primitives (`machine::Staged`).
//!
//! The Wasm instance tier's rules: the loads and stores of a record and a call context, the native roots a
//! switched call holds, and the switch into another instance and back. Each takes the offsets it reads as
//! `SwitchLayout` and the words, blocks and leaves its caller computed as plain values.

use super::machine::{
    MachineAccess, MachineFlow, MachineStage, MachineTail, MachineVector, SlowPath, Staged,
};
use super::wasm::Width;
use crate::wasm::integer::I64BinaryOperator as Binary;

/// The offsets a switched call reads and writes: the instance record's words, the call context's native
/// roots and the roots' depth, capacity and slots.
#[derive(Clone, Copy)]
pub struct SwitchLayout {
    pub abi: i32,
    pub table: i32,
    pub environment: i32,
    pub memory_base: i32,
    pub roots: i32,
    pub root_depth: i32,
    pub root_capacity: i32,
    pub root_slots: i32,
}

/// The `width` word `offset` bytes from `base` under `flags`.
pub fn load_word<M: MachineAccess>(m: &mut M, width: Width, flags: M::Flags, base: M::Word, offset: i32) -> M::Word {
    m.load_word(Staged::WITNESS, width, flags, base, offset)
}

/// Stores `value` `offset` bytes from `base` under `flags`.
pub fn store_word<M: MachineAccess>(m: &mut M, flags: M::Flags, value: M::Word, base: M::Word, offset: i32) {
    m.store_word(Staged::WITNESS, flags, value, base, offset)
}

/// A call of the slow path `leaf` on `arguments`: its word.
pub fn call_leaf<M: MachineAccess>(m: &mut M, leaf: impl SlowPath, arguments: &[M::Word]) -> M::Word {
    m.call_leaf(Staged::WITNESS, leaf, arguments)
}

/// A call of the linked `target` on `arguments`: all of its results.
pub fn call_function<M: MachineAccess>(m: &mut M, target: M::Function, arguments: &[M::Word]) -> Vec<M::Word> {
    m.call_function(Staged::WITNESS, target, arguments)
}

/// The vector constant of `bits`.
pub fn vector_constant<M: MachineVector>(m: &mut M, bits: u128) -> M::Word {
    m.vector_immediate(Staged::WITNESS, bits)
}

/// Continues building at `block`, whose every predecessor has been built.
pub fn enter<M: MachineFlow>(m: &mut M, block: M::Block) {
    m.enter(Staged::WITNESS, block)
}

/// Continues at `block` with `arguments` as its parameters.
pub fn goto<M: MachineFlow>(m: &mut M, block: M::Block, arguments: &[M::Word]) {
    m.goto(Staged::WITNESS, block, arguments)
}

/// Continues at `then` where `flag` is nonzero, else at `otherwise`, each with its arguments.
pub fn branch_if<M: MachineFlow>(
    m: &mut M,
    flag: M::Word,
    then: (M::Block, &[M::Word]),
    otherwise: (M::Block, &[M::Word]),
) {
    m.branch_if(Staged::WITNESS, flag, then, otherwise)
}

/// Continues at the target of `table` that `selector` indexes.
pub fn dispatch<M: MachineFlow>(m: &mut M, selector: M::Word, table: M::Table) {
    m.dispatch(Staged::WITNESS, selector, table)
}

/// Leaves the function with `values`.
pub fn leave<M: MachineFlow>(m: &mut M, values: &[M::Word]) {
    m.leave(Staged::WITNESS, values)
}

/// A tail call of `target` on `arguments`: the caller's activation is replaced.
pub fn tail_call<M: MachineTail>(m: &mut M, target: M::Function, arguments: &[M::Word]) {
    m.tail_call(Staged::WITNESS, target, arguments)
}

/// Holds the environment of the instance at `record` in the native roots, returning the depth before.
pub fn push_root<M: MachineAccess + MachineStage>(
    m: &mut M,
    layout: SwitchLayout,
    context: M::Word,
    record: M::Word,
    (flags, invariant): (M::Flags, M::Flags),
) -> M::Word {
    let roots = load_word(m, Width::I64, invariant, context, layout.roots);
    let depth = load_word(m, Width::I64, flags, roots, layout.root_depth);
    let environment = load_word(m, Width::I64, flags, record, layout.environment);
    let slots = load_word(m, Width::I64, flags, roots, layout.root_slots);
    let size = m.constant(Width::I64, size_of::<crate::Value>() as i64);
    let offset = m.operate(Binary::Multiply, Width::I64, depth, size);
    let slot = m.operate(Binary::Add, Width::I64, slots, offset);
    store_word(m, flags, environment, slot, 0);
    let one = m.constant(Width::I64, 1);
    let deeper = m.operate(Binary::Add, Width::I64, depth, one);
    store_word(m, flags, deeper, roots, layout.root_depth);
    depth
}

/// Releases the roots held since the depth `depth`.
pub fn pop_root<M: MachineAccess>(
    m: &mut M,
    layout: SwitchLayout,
    context: M::Word,
    (flags, invariant): (M::Flags, M::Flags),
    depth: M::Word,
) {
    let roots = load_word(m, Width::I64, invariant, context, layout.roots);
    store_word(m, flags, depth, roots, layout.root_depth);
}

/// Enters the instance at `record` from the call context: each of `switched` (its context offset, its
/// record offset and width) is saved and copied, then the memory base is read and the memory length
/// refreshed. Returns the saved words, the base and the length.
pub fn switch_in<M: MachineAccess + MachineStage, L: SlowPath>(
    m: &mut M,
    layout: SwitchLayout,
    switched: &[(i32, i32, Width)],
    leaf: L,
    context: M::Word,
    record: M::Word,
    flags: M::Flags,
) -> (Vec<M::Word>, M::Word, M::Word) {
    let mut saved = Vec::with_capacity(switched.len());
    for &(at, _, width) in switched {
        saved.push(load_word(m, width, flags, context, at));
    }
    for &(at, from, width) in switched {
        let word = load_word(m, width, flags, record, from);
        store_word(m, flags, word, context, at);
    }
    let base = load_word(m, Width::I64, flags, record, layout.memory_base);
    let length = call_leaf(m, leaf, &[context]);
    (saved, base, length)
}

/// Leaves the instance entered by `switch_in`: the saved words are restored into the call context and the
/// memory length refreshed again, as the callee may have grown a memory the caller shares.
pub fn restore_in<M: MachineAccess, L: SlowPath>(
    m: &mut M,
    switched: &[(i32, i32, Width)],
    leaf: L,
    context: M::Word,
    flags: M::Flags,
    saved: Vec<M::Word>,
) {
    for (&(at, _, _), word) in switched.iter().zip(saved) {
        store_word(m, flags, word, context, at);
    }
    call_leaf(m, leaf, &[context]);
}

/// The foreign call's check: the record's ABI is the one this artifact compiled for and the native roots
/// have room, else the call leaves for `slow`; otherwise it continues at `lookup`.
pub fn foreign_room<M: MachineAccess + MachineFlow + MachineStage>(
    m: &mut M,
    layout: SwitchLayout,
    record: M::Word,
    context: M::Word,
    abi: M::Word,
    (flags, invariant): (M::Flags, M::Flags),
    (lookup, slow): (M::Block, M::Block),
) {
    let published = load_word(m, Width::I64, flags, record, layout.abi);
    let same_abi = m.operate(Binary::Equal, Width::I64, published, abi);
    let roots = load_word(m, Width::I64, invariant, context, layout.roots);
    let depth = load_word(m, Width::I64, flags, roots, layout.root_depth);
    let capacity = load_word(m, Width::I64, flags, roots, layout.root_capacity);
    let room = m.operate(Binary::LessUnsigned, Width::I64, depth, capacity);
    let usable = m.operate(Binary::And, Width::I32, same_abi, room);
    branch_if(m, usable, (lookup, &[]), (slow, &[]));
}
