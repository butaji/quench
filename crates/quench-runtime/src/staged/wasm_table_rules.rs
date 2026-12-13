//! Staged rules of the u-jit projection: the emitting bodies of the Wasm table, memory and vector stages,
//! written once over the machine traits, so only staged rules call machine primitives (`machine::Staged`).
//! A stage calls a rule with the Cranelift values it holds (blocks, slots, signatures, flags); a rule that
//! takes a slow path or entry source names it as a parameter, since its declaring crate's inventory is the
//! only place those are written.
#![cfg(not(stencil_build))]

use super::machine::{
    CallTarget, EntrySource, Lane, MachineAccess, MachineFlow, MachineStage, MachineTail, MachineVector, SlowPath,
    Staged,
};
use super::wasm::Width;
use super::wasm_memory::Access;
use super::wasm_simd::{Lanes, Native};
use crate::WasmTrap;
use crate::tier_surface::{TableTarget, TableWords};
use crate::wasm::V128_BYTES;
use crate::wasm::conversion::ScalarConversionOperator as Conversion;
use crate::wasm::integer::{I64BinaryOperator as Binary, I64UnaryOperator as Unary};
use crate::wasm::simd::SimdKernel;

/// Continues at `then` where `flag` is nonzero, else at `otherwise`, each with its arguments.
pub fn branch<M: MachineFlow>(
    machine: &mut M,
    flag: M::Word,
    then: (M::Block, &[M::Word]),
    otherwise: (M::Block, &[M::Word]),
) {
    machine.branch_if(Staged::WITNESS, flag, then, otherwise);
}

/// Continues at `block` with `arguments` as its parameters.
pub fn jump<M: MachineFlow>(machine: &mut M, block: M::Block, arguments: &[M::Word]) {
    machine.goto(Staged::WITNESS, block, arguments);
}

/// The `width` word `offset` bytes from `base`.
pub fn load_word<M: MachineAccess>(
    machine: &mut M,
    width: Width,
    flags: M::Flags,
    base: M::Word,
    offset: i32,
) -> M::Word {
    machine.load_word(Staged::WITNESS, width, flags, base, offset)
}

/// Stores `value`, a word of its own lane, `offset` bytes from `base`.
pub fn store_word<M: MachineAccess>(
    machine: &mut M,
    flags: M::Flags,
    value: M::Word,
    base: M::Word,
    offset: i32,
) {
    machine.store_word(Staged::WITNESS, flags, value, base, offset);
}

/// The lane `lane` loaded `offset` bytes from `base`, unextended.
pub fn raw_load<M: MachineAccess>(
    machine: &mut M,
    lane: Lane,
    flags: M::Flags,
    base: M::Word,
    offset: i32,
) -> M::Word {
    machine.raw_load(Staged::WITNESS, lane, flags, base, offset)
}

/// The `access` at `address`, narrow bytes extended as the access asks, in its type.
pub fn load_access<M: MachineAccess>(
    machine: &mut M,
    access: Access,
    flags: M::Flags,
    address: M::Word,
) -> M::Word {
    machine.load_access(Staged::WITNESS, access, flags, address)
}

/// The low bytes of `value` as `access` at `address`.
pub fn store_access<M: MachineAccess>(
    machine: &mut M,
    access: Access,
    flags: M::Flags,
    address: M::Word,
    value: M::Word,
) {
    machine.store_access(Staged::WITNESS, access, flags, address, value);
}

/// The address `offset` bytes into `slot`.
pub fn slot_address<M: MachineAccess>(machine: &mut M, slot: M::Slot, offset: i32) -> M::Word {
    machine.slot_address(Staged::WITNESS, slot, offset)
}

/// A call of the slow path `leaf` on word `arguments`: its word.
pub fn call_leaf<M: MachineAccess>(machine: &mut M, leaf: impl SlowPath, arguments: &[M::Word]) -> M::Word {
    machine.call_leaf(Staged::WITNESS, leaf, arguments)
}

/// A call of the code at `target` on word `arguments`: its word.
pub fn call_words<M: MachineAccess>(machine: &mut M, target: CallTarget<M::Word>, arguments: &[M::Word]) -> M::Word {
    machine.call_words(Staged::WITNESS, target, arguments)
}

/// A call of the code at `target` under `signature`: all of its results.
pub fn call_signature<M: MachineAccess>(
    machine: &mut M,
    signature: M::Signature,
    target: CallTarget<M::Word>,
    arguments: &[M::Word],
) -> Vec<M::Word> {
    machine.call_signature(Staged::WITNESS, signature, target, arguments)
}

/// The call target `source` declares, the word `offset` bytes from `base`.
pub fn entry_target<M: MachineAccess>(
    machine: &mut M,
    source: impl EntrySource,
    flags: M::Flags,
    base: M::Word,
    offset: i32,
) -> CallTarget<M::Word> {
    machine.entry_target(Staged::WITNESS, source, flags, base, offset)
}

/// A tail call of the code at `target` under `signature`, which ends the function.
pub fn tail_call_indirect<M: MachineTail>(
    machine: &mut M,
    signature: M::Signature,
    target: CallTarget<M::Word>,
    arguments: &[M::Word],
) {
    machine.tail_call_indirect(Staged::WITNESS, signature, target, arguments);
}

/// The word `value` stored `offset` bytes into `slot`, at its own lane.
pub fn spill_word<M: MachineAccess>(machine: &mut M, flags: M::Flags, slot: M::Slot, offset: i32, value: M::Word) {
    let address = machine.slot_address(Staged::WITNESS, slot, offset);
    machine.store_word(Staged::WITNESS, flags, value, address, 0);
}

/// The base of the table at `table`'s published words: the context holds the array of those words at
/// `context_words`, and the table's words sit at `table` in it.
pub fn table_words<M: MachineAccess>(
    machine: &mut M,
    flags: M::Flags,
    context: M::Word,
    context_words: i32,
    table: i32,
) -> M::Word {
    let array = load_word(machine, Width::I64, flags, context, context_words);
    load_word(machine, Width::I64, flags, array, table)
}

/// The address of the row of element `index`: the table's first row plus the index's row size.
pub fn table_row<M: MachineAccess + MachineStage>(machine: &mut M, flags: M::Flags, words: M::Word, index: M::Word) -> M::Word {
    let base = load_word(machine, Width::I64, flags, words, TableWords::BASE);
    let size = machine.constant(Width::I64, TableTarget::SIZE);
    let offset = machine.operate(Binary::Multiply, Width::I64, index, size);
    machine.operate(Binary::Add, Width::I64, base, offset)
}

/// The flag that `extent` elements from `index` pass the table's end.
pub fn table_range_exceeds<M: MachineAccess + MachineStage>(
    machine: &mut M,
    flags: M::Flags,
    words: M::Word,
    index: M::Word,
    extent: M::Word,
) -> M::Word {
    let end = machine.operate(Binary::Add, Width::I64, index, extent);
    let length = load_word(machine, Width::I64, flags, words, TableWords::LENGTH);
    machine.operate(Binary::GreaterUnsigned, Width::I64, end, length)
}

/// The row of element `index` and its signature word, each read once.
pub fn row_and_signature<M: MachineAccess + MachineStage>(
    machine: &mut M,
    flags: M::Flags,
    words: M::Word,
    index: M::Word,
) -> (M::Word, M::Word) {
    let row = table_row(machine, flags, words, index);
    let id = load_word(machine, Width::I32, flags, row, TableTarget::SIGNATURE);
    (row, id)
}

/// Traps where the VM does not relate the element's type to the expected one: the call of `leaf`
/// answers 1 where it does, else the trap is taken. `(table, expected)` are the binding and the type index.
pub fn signature_mismatch<M: MachineAccess + MachineStage>(
    machine: &mut M,
    leaf: impl SlowPath,
    context: M::Word,
    (table, expected): (i64, i64),
    reference: M::Word,
) -> Result<(), M::Exit> {
    let table = machine.constant(Width::I64, table);
    let expected = machine.constant(Width::I64, expected);
    let related = call_leaf(machine, leaf, &[context, table, reference, expected]);
    let related = machine.convert(Conversion::WrapI64, related);
    let mismatch = machine.operate_unary(Unary::EqualZero, Width::I32, related);
    machine.trap_when(mismatch, WasmTrap::IndirectCallTypeMismatch)
}

/// The compiled body an entry or a row names at `base` plus `offset`: continues at `enter` where it has
/// one, else at `slow`. The target is the body's call target either way.
pub fn present_body<M: MachineAccess + MachineFlow + MachineStage>(
    machine: &mut M,
    source: impl EntrySource,
    flags: M::Flags,
    base: M::Word,
    offset: i32,
    (enter, slow): (M::Block, M::Block),
) -> CallTarget<M::Word> {
    let body = entry_target(machine, source, flags, base, offset);
    let none = machine.constant(Width::I64, 0);
    let compiled = machine.operate(Binary::NotEqual, Width::I64, body.word(), none);
    branch(machine, compiled, (enter, &[]), (slow, &[]));
    body
}

/// Splits on the instance a row names: continues at `local` where it is the running instance (its
/// context's `running_offset`), else at `foreign`. Returns the row's instance word.
pub fn select_instance<M: MachineAccess + MachineFlow + MachineStage>(
    machine: &mut M,
    flags: M::Flags,
    address: M::Word,
    context: M::Word,
    running_offset: i32,
    (local, foreign): (M::Block, M::Block),
) -> M::Word {
    let instance = load_word(machine, Width::I64, flags, address, TableTarget::INSTANCE);
    let running = load_word(machine, Width::I64, flags, context, running_offset);
    let mine = machine.operate(Binary::Equal, Width::I64, instance, running);
    branch(machine, mine, (local, &[]), (foreign, &[]));
    instance
}

/// The `Vector` value of `shape` the same bits as `value`.
pub fn vector_view<M: MachineVector>(machine: &mut M, shape: Lanes, value: M::Word) -> M::Word {
    machine.vector_view(Staged::WITNESS, shape, value)
}

/// The vector whose bits are `bits`.
pub fn vector_immediate<M: MachineVector>(machine: &mut M, bits: u128) -> M::Word {
    machine.vector_immediate(Staged::WITNESS, bits)
}

/// The row's operation `native` on `left` (and `right`, where it takes one).
pub fn operation_in_lane<M: MachineVector>(
    machine: &mut M,
    native: Native,
    left: M::Word,
    right: Option<M::Word>,
) -> M::Word {
    machine.operation_in_lane(Staged::WITNESS, native, left, right)
}

/// The vector of the byte `lanes` selected from the concatenation of `left` and `right`.
pub fn vector_shuffle_lanes<M: MachineVector>(
    machine: &mut M,
    lanes: [u8; V128_BYTES],
    left: M::Word,
    right: M::Word,
) -> M::Word {
    machine.vector_shuffle_lanes(Staged::WITNESS, lanes, left, right)
}

/// The SIMD kernel callout of `selector`: its operands spilled into `slot` at the words `operands_at`
/// (left, right), the kernel called through `leaf` under `signature`, and its result reloaded from the
/// word `result_at`.
pub fn kernel_call<M: MachineAccess + MachineStage + MachineVector>(
    machine: &mut M,
    leaf: impl SlowPath,
    signature: M::Signature,
    slot: M::Slot,
    (left, right): (M::Word, Option<M::Word>),
    selector: u32,
    (left_at, right_at, result_at): (usize, usize, usize),
) -> M::Word {
    let (kernel, lane) = SimdKernel::of(selector).expect("an admitted selector");
    machine.spill_operand(Staged::WITNESS, slot, left_at, left);
    if let Some(right) = right {
        machine.spill_operand(Staged::WITNESS, slot, right_at, right);
    }
    let target = machine.slow_path_target(Staged::WITNESS, leaf);
    let selector = machine.constant(Width::I64, i64::from(selector));
    let words = machine.slot_address(Staged::WITNESS, slot, 0);
    machine.call_signature(Staged::WITNESS, signature, target, &[selector, words]);
    machine.reload_result(Staged::WITNESS, slot, result_at, kernel.result_type(lane))
}
