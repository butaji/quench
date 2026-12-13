//! Staged rules of the u-jit projection: bodies of the Emit stage implementation, written once over the machine
//! traits, so only staged rules call machine primitives (`machine::Staged`).
//!
//! The Wasm GC, exception and native-root emission: the slow-path callouts, the field and root
//! accesses, and the operand block a callout reads its operands from.

use super::machine::{Extend, Lane, MachineAccess, MachineFlow, MachineStage, SlowPath, Staged};
use super::wasm::Width;
use crate::Value;
use crate::wasm::integer::I64BinaryOperator as Binary;

/// The operand sections of a callout's operand block: register, kind, then bits, each `count` words long.
pub const OPERAND_SECTIONS: usize = 3;
/// The bits section's index among the operand sections.
pub const BITS_SECTION: usize = 2;
/// The bytes of a word, which an operand block is laid out in.
const WORD: usize = size_of::<u64>();
/// The bytes of one native root.
const ROOT: usize = size_of::<Value>();

/// A call of the slow path `leaf` on `arguments`: its word.
pub fn call_leaf<M: MachineAccess>(
    m: &mut M,
    leaf: impl SlowPath,
    arguments: &[M::Word],
) -> M::Word {
    m.call_leaf(Staged::WITNESS, leaf, arguments)
}

/// The `width` word `offset` bytes from `base` under `flags`.
pub fn load_word<M: MachineAccess>(
    m: &mut M,
    width: Width,
    flags: M::Flags,
    base: M::Word,
    offset: i32,
) -> M::Word {
    m.load_word(Staged::WITNESS, width, flags, base, offset)
}

/// Stores `value`, a word of its own lane, `offset` bytes from `base` under `flags`.
pub fn store_word<M: MachineAccess>(
    m: &mut M,
    flags: M::Flags,
    value: M::Word,
    base: M::Word,
    offset: i32,
) {
    m.store_word(Staged::WITNESS, flags, value, base, offset);
}

/// The address `offset` bytes into `slot`.
pub fn slot_address<M: MachineAccess>(m: &mut M, slot: M::Slot, offset: i32) -> M::Word {
    m.slot_address(Staged::WITNESS, slot, offset)
}

/// The word of a field stored in the `cell` lane at `slot`, zero-extended to the word: an `I64` field is loaded
/// whole, any narrower cell extended.
pub fn read_field<M: MachineAccess>(
    m: &mut M,
    cell: Lane,
    flags: M::Flags,
    slot: M::Word,
) -> M::Word {
    match cell {
        Lane::I64 => m.raw_load(Staged::WITNESS, Lane::I64, flags, slot, 0),
        cell => m.raw_load_extended(
            Staged::WITNESS,
            cell,
            Extend::Zero,
            Lane::I64,
            flags,
            slot,
            0,
        ),
    }
}

/// Stores the low `lane` bits of `value` to the field storage at `slot`.
pub fn write_field<M: MachineAccess>(
    m: &mut M,
    lane: Lane,
    flags: M::Flags,
    value: M::Word,
    slot: M::Word,
) {
    m.raw_store(Staged::WITNESS, lane, flags, (value, false), slot, 0);
}

/// Continues where `flag` is 0 and at `then` where it is nonzero, each with its arguments.
pub fn branch_if<M: MachineFlow>(
    m: &mut M,
    flag: M::Word,
    then: (M::Block, &[M::Word]),
    otherwise: (M::Block, &[M::Word]),
) {
    m.branch_if(Staged::WITNESS, flag, then, otherwise);
}

/// Continues building at `block`, whose every predecessor has been built.
pub fn enter<M: MachineFlow>(m: &mut M, block: M::Block) {
    m.enter(Staged::WITNESS, block);
}

/// Continues at `block` with `arguments` as its parameters.
pub fn goto<M: MachineFlow>(m: &mut M, block: M::Block, arguments: &[M::Word]) {
    m.goto(Staged::WITNESS, block, arguments);
}

/// Spills each operand's `[register, kind, bits]` words into the operand block `slot` in three runs, then calls
/// the callout `leaf` over `leading`, the block's address, its operand count and the result word's address. Returns
/// the callout's status and that result address.
pub fn operand_callout<M: MachineAccess + MachineStage>(
    m: &mut M,
    leaf: impl SlowPath,
    leading: &[M::Word],
    slot: M::Slot,
    flags: M::Flags,
    operands: &[[M::Word; 3]],
) -> (M::Word, M::Word) {
    let count = operands.len();
    for (index, [register, kind, bits]) in operands.iter().enumerate() {
        for (word, value) in [
            (index, *register),
            (count + index, *kind),
            (BITS_SECTION * count + index, *bits),
        ] {
            let address = m.slot_address(Staged::WITNESS, slot, (word * WORD) as i32);
            m.store_word(Staged::WITNESS, flags, value, address, 0);
        }
    }
    let operand_address = m.slot_address(Staged::WITNESS, slot, 0);
    let count_word = m.constant(Width::I64, count as i64);
    let out = m.slot_address(
        Staged::WITNESS,
        slot,
        (OPERAND_SECTIONS * count * WORD) as i32,
    );
    let mut arguments = leading.to_vec();
    arguments.extend([operand_address, count_word, out]);
    let status = m.call_leaf(Staged::WITNESS, leaf, &arguments);
    (status, out)
}

/// Stores `value` at root `index` of the native roots `roots`, whose `depth` names the first free root. `slots` is
/// the byte offset of the roots' slot table in `roots`.
pub fn store_root<M: MachineStage + MachineAccess>(
    m: &mut M,
    flags: M::Flags,
    roots: M::Word,
    depth: M::Word,
    slots: i32,
    index: usize,
    value: M::Word,
) {
    let table = m.load_word(Staged::WITNESS, Width::I64, flags, roots, slots);
    let size = m.constant(Width::I64, ROOT as i64);
    let offset = m.operate(Binary::Multiply, Width::I64, depth, size);
    let top = m.operate(Binary::Add, Width::I64, table, offset);
    m.store_word(Staged::WITNESS, flags, value, top, (index * ROOT) as i32);
}
