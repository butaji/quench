//! The Wasm memory access rows: one step per access kind, run on a frame (`wasm_access::step`).

use super::*;
use crate::staged::Arenas;

/// `destination = load[address + offset]` of the function's direct memory.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn direct_load<F: WasmFrame<Concrete<Arenas>>>(
    stage: &mut Concrete<Arenas>,
    frame: &mut F,
    op: DirectLoad,
) -> Step<u64, F::Control> {
    let DirectLoad {
        access,
        destination,
        address,
        offset,
    } = op;
    let Some(rep) = representation(access.ty) else {
        return Step::Unresolved;
    };
    let Some(index) = frame.wasm_read(stage, address, WasmRep::Int32) else {
        return Step::Unresolved;
    };
    let loaded = {
        let Some(memory) = frame.direct_memory() else {
            return Step::Unresolved;
        };
        wasm_memory::load(
            &mut ConcreteBytes { memory: &*memory },
            access,
            index,
            offset,
            None,
        )
    };
    let Ok(word) = loaded else {
        return Step::Unresolved;
    };
    frame
        .wasm_write(stage, destination, word, rep)
        .map_or(Step::Unresolved, Step::Value)
}

/// `store[address + offset] = source` of the function's direct memory.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn direct_store<F: WasmFrame<Concrete<Arenas>>>(
    stage: &mut Concrete<Arenas>,
    frame: &mut F,
    op: DirectStore,
) -> Step<u64, F::Control> {
    let DirectStore {
        access,
        source,
        address,
        offset,
    } = op;
    let Some(rep) = representation(access.ty) else {
        return Step::Unresolved;
    };
    let Some(index) = frame.wasm_read(stage, address, WasmRep::Int32) else {
        return Step::Unresolved;
    };
    let Some(tagged) = frame.wasm_read(stage, source, WasmRep::Tagged) else {
        return Step::Unresolved;
    };
    let Some(word) = frame.wasm_read(stage, source, rep) else {
        return Step::Unresolved;
    };
    let stored = {
        let Some(memory) = frame.direct_memory() else {
            return Step::Unresolved;
        };
        wasm_memory::store(
            &mut ConcreteMemory { memory },
            access,
            index,
            offset,
            word,
            None,
        )
    };
    stored.map_or(Step::Unresolved, |()| Step::Value(tagged))
}

/// `destination = load[address]` of the memory in `memory`, the scalar access `operator` names.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn generic_load<F: WasmFrame<Concrete<Arenas>>>(
    stage: &mut Concrete<Arenas>,
    frame: &mut F,
    operator: MemoryLoad,
    destination: Register,
    memory: Register,
    address: Register,
) -> Step<u64, F::Control> {
    let Some(access) = Access::of_load(operator) else {
        return Step::Unresolved;
    };
    let Some(rep) = representation(access.ty) else {
        return Step::Unresolved;
    };
    let Some(index) = frame.wasm_read(stage, address, WasmRep::Bits64) else {
        return Step::Unresolved;
    };
    let loaded = {
        let Some((bytes, _)) = frame.wasm_memory(stage, memory) else {
            return Step::Unresolved;
        };
        wasm_memory::load(
            &mut ConcreteBytes { memory: &*bytes },
            access,
            index,
            0,
            None,
        )
    };
    let Ok(word) = loaded else {
        return Step::Unresolved;
    };
    frame
        .wasm_write(stage, destination, word, rep)
        .map_or(Step::Unresolved, Step::Value)
}

/// `store[address] = source` of the memory in `memory`, the scalar access `operator` names.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn generic_store<F: WasmFrame<Concrete<Arenas>>>(
    stage: &mut Concrete<Arenas>,
    frame: &mut F,
    operator: MemoryStore,
    source: Register,
    memory: Register,
    address: Register,
) -> Step<u64, F::Control> {
    let access = Access::of_store(operator);
    let Some(rep) = representation(access.ty) else {
        return Step::Unresolved;
    };
    let Some(index) = frame.wasm_read(stage, address, WasmRep::Bits64) else {
        return Step::Unresolved;
    };
    let Some(tagged) = frame.wasm_read(stage, source, WasmRep::Tagged) else {
        return Step::Unresolved;
    };
    let Some(word) = frame.wasm_read(stage, source, rep) else {
        return Step::Unresolved;
    };
    let stored = {
        let Some((bytes, _)) = frame.wasm_memory(stage, memory) else {
            return Step::Unresolved;
        };
        wasm_memory::store(
            &mut ConcreteMemory { memory: bytes },
            access,
            index,
            0,
            word,
            None,
        )
    };
    stored.map_or(Step::Unresolved, |()| Step::Value(tagged))
}

/// `destination = index + offset`, the effective address of a generic access.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn effective_address<F: WasmFrame<Concrete<Arenas>>>(
    stage: &mut Concrete<Arenas>,
    frame: &mut F,
    destination: Register,
    index: Register,
    memory: Register,
    offset: u64,
) -> Step<u64, F::Control> {
    let Some((_, wide)) = frame.wasm_memory(stage, memory) else {
        return Step::Unresolved;
    };
    let Some(address) = frame.wasm_read(stage, index, index_representation(wide)) else {
        return Step::Unresolved;
    };
    let Some(effective) = address.checked_add(offset) else {
        return Step::Unresolved;
    };
    frame
        .wasm_write(stage, destination, effective, WasmRep::Bits64)
        .map_or(Step::Unresolved, Step::Value)
}

/// `destination = memory.size` of the memory in `memory`: its length in pages.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn memory_size<F: WasmFrame<Concrete<Arenas>>>(
    stage: &mut Concrete<Arenas>,
    frame: &mut F,
    op: MemorySize,
) -> Step<u64, F::Control> {
    let MemorySize {
        destination,
        memory,
    } = op;
    let Some(page_bits) = frame.wasm_memory_page_bits(stage, memory) else {
        return Step::Unresolved;
    };
    let (pages, wide) = {
        let Some((bytes, wide)) = frame.wasm_memory(stage, memory) else {
            return Step::Unresolved;
        };
        (
            wasm_memory::pages(&mut ConcreteBytes { memory: &*bytes }, page_bits),
            wide,
        )
    };
    frame
        .wasm_write(stage, destination, pages, index_representation(wide))
        .map_or(Step::Unresolved, Step::Value)
}

/// The index representation of the memory in `memory`; `None` where the frame does not hold it.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn memory_index_representation<F: WasmFrame<Concrete<Arenas>>>(
    stage: &mut Concrete<Arenas>,
    frame: &mut F,
    memory: Register,
) -> Option<WasmRep> {
    let (_, wide) = frame.wasm_memory(stage, memory)?;
    Some(index_representation(wide))
}

/// `memory.fill` of the memory in `memory`: `length` copies of the byte in `byte` from `output`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn memory_fill<F: WasmFrame<Concrete<Arenas>>>(
    stage: &mut Concrete<Arenas>,
    frame: &mut F,
    op: MemoryFill,
) -> Step<u64, F::Control> {
    let MemoryFill {
        memory,
        byte,
        length,
        output,
    } = op;
    // The index type is the memory's: resolved once for the operands, then again for the
    // bytes, which the operand reads must not hold borrowed.
    let Some(rep) = memory_index_representation(stage, frame, memory) else {
        return Step::Unresolved;
    };
    let Some(index) = frame.wasm_read(stage, output, rep) else {
        return Step::Unresolved;
    };
    let Some(count) = frame.wasm_read(stage, length, rep) else {
        return Step::Unresolved;
    };
    let Some(value) = frame.wasm_read(stage, byte, WasmRep::Int32) else {
        return Step::Unresolved;
    };
    let Some(tagged) = frame.wasm_read(stage, byte, WasmRep::Tagged) else {
        return Step::Unresolved;
    };
    let filled = {
        let Some((bytes, _)) = frame.wasm_memory(stage, memory) else {
            return Step::Unresolved;
        };
        wasm_memory::fill(&mut ConcreteMemory { memory: bytes }, index, value, count)
    };
    filled.map_or(Step::Unresolved, |()| Step::Value(tagged))
}

/// `memory.copy` within the memory in `destination`: `length` bytes from `input` to `output`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn memory_copy<F: WasmFrame<Concrete<Arenas>>>(
    stage: &mut Concrete<Arenas>,
    frame: &mut F,
    op: MemoryCopy,
) -> Step<u64, F::Control> {
    let MemoryCopy {
        destination,
        source,
        length,
        output,
        input,
    } = op;
    // One memory: both registers hold the same memory value, so one index type reads all
    // three operands (`copy_length_type` of two equal types is that type).
    let Some(memory) = frame.wasm_read(stage, destination, WasmRep::Tagged) else {
        return Step::Unresolved;
    };
    if frame.wasm_read(stage, source, WasmRep::Tagged) != Some(memory) {
        return Step::Unresolved;
    }
    let Some(rep) = memory_index_representation(stage, frame, destination) else {
        return Step::Unresolved;
    };
    let Some(to) = frame.wasm_read(stage, output, rep) else {
        return Step::Unresolved;
    };
    let Some(from) = frame.wasm_read(stage, input, rep) else {
        return Step::Unresolved;
    };
    let Some(count) = frame.wasm_read(stage, length, rep) else {
        return Step::Unresolved;
    };
    let Some((bytes, _)) = frame.wasm_memory(stage, destination) else {
        return Step::Unresolved;
    };
    let copied = wasm_memory::copy(&mut ConcreteMemory { memory: bytes }, to, from, count);
    copied.map_or(Step::Unresolved, |()| Step::Value(memory))
}
