//! Emit functions for the Wasm lowering's reference, i31, table, segment, global, memory and
//! atomic operations. Each one names the meaning of an instruction (a type test, a table store, a
//! memory access) and returns the `WideInstruction` it lowers to: the same opcode and operands the
//! lowering built before, so the bytecode is unchanged.

use crate::bytecode::{ImmediateLayout, Op, Register, WideInstruction};
use super::three_registers;
use crate::wasm::i31::I31Operator;

/// `result = conversion(input)`, an externref internalize or externalize, `conversion` the
/// lowering's selector.
pub(crate) fn external_conversion(result: Register, input: Register, conversion: u32) -> WideInstruction {
    three_registers(Op::WasmExternalConversion, result, input, Register::from_raw(0), conversion)
}

/// `result = left === right` on references.
pub(crate) fn ref_eq(result: Register, left: Register, right: Register) -> WideInstruction {
    super::three_registers(Op::WasmRefEq, result, left, right, 0)
}

/// `result = reference is target`, a plain test, or a descriptor-matched test where
/// `descriptor` names the descriptor register.
pub(crate) fn ref_test(
    result: Register,
    reference: Register,
    descriptor: Option<Register>,
    target: u32,
) -> WideInstruction {
    match descriptor {
        Some(descriptor) => super::three_registers(
            Op::WasmDescriptorTest,
            result,
            reference,
            descriptor,
            target),
        None => three_registers(Op::WasmRefTest, result, reference, Register::from_raw(0), target),
    }
}

/// `result = input cast to target`, a plain cast, or a descriptor-matched cast where
/// `descriptor` names the descriptor register.
pub(crate) fn ref_cast(
    result: Register,
    input: Register,
    descriptor: Option<Register>,
    target: u32,
) -> WideInstruction {
    match descriptor {
        Some(descriptor) => {
            super::three_registers(Op::WasmDescriptorCast, result, input, descriptor, target)
        }
        None => three_registers(Op::WasmRefCast, result, input, Register::from_raw(0), target),
    }
}

/// `result = input` where `input` is non-null, trapping with the `check` diagnostic otherwise.
pub(crate) fn ref_as_non_null(result: Register, input: Register, check: u32) -> WideInstruction {
    three_registers(Op::WasmRefAsNonNull, result, input, Register::from_raw(0), check)
}

/// `result = input is null`.
pub(crate) fn ref_is_null(result: Register, input: Register) -> WideInstruction {
    three_registers(Op::WasmRefIsNull, result, input, Register::from_raw(0), 0)
}

/// `target` is the reference an indirect call of `signature` reads from `table` at the index
/// `target` holds, in place: the result and the index are the same register.
pub(crate) fn indirect_target(target: Register, table: Register, signature: u32) -> WideInstruction {
    super::three_registers(Op::WasmIndirectTarget, target, table, target, signature)
}

/// `result = the function reference of function_index`.
pub(crate) fn ref_func(result: Register, function_index: u32) -> WideInstruction {
    three_registers(Op::WasmRefFunc, result, Register::from_raw(0), Register::from_raw(0), function_index)
}

/// `result = table[index]`, `table` the table's binding register.
pub(crate) fn table_get(result: Register, table: Register, index: Register) -> WideInstruction {
    super::three_registers(Op::WasmTableGet, result, table, index, 0)
}

/// `table[index] = value`, `table` the table's binding register.
pub(crate) fn table_set(value: Register, table: Register, index: Register) -> WideInstruction {
    super::three_registers(Op::WasmTableSet, value, table, index, 0)
}

/// `result = the size of table`.
pub(crate) fn table_size(result: Register, table: Register) -> WideInstruction {
    three_registers(Op::WasmTableSize, result, table, Register::from_raw(0), 0)
}

/// `result = table.grow(delta, initial)`, `delta` the growth register.
pub(crate) fn table_grow(
    result: Register,
    table: Register,
    initial: Register,
    delta: Register,
) -> WideInstruction {
    super::three_registers(
        Op::WasmTableGrow,
        result,
        table,
        initial,
        ImmediateLayout::register_pair_immediate(delta, delta))
}

/// `table[output .. output + length] = value`, a fill of `length` elements from `output`.
pub(crate) fn table_fill(
    table: Register,
    value: Register,
    length: Register,
    output: Register,
) -> WideInstruction {
    super::three_registers(
        Op::WasmTableFill,
        table,
        value,
        length,
        ImmediateLayout::register_pair_immediate(output, output))
}

/// `table[output .. output + length] = source[input ..]`, a copy of `length` elements from
/// `source` at `input` into `table` at `output`.
pub(crate) fn table_copy(
    table: Register,
    source: Register,
    length: Register,
    output: Register,
    input: Register,
) -> WideInstruction {
    super::three_registers(
        Op::WasmTableCopy,
        table,
        source,
        length,
        ImmediateLayout::register_pair_immediate(output, input))
}

/// `destination = the instance binding of slot`, the register a memory or data segment is read
/// through.
pub(crate) fn instance_binding(destination: Register, slot: u32) -> WideInstruction {
    three_registers(Op::WasmInstanceBinding, destination, Register::from_raw(0), Register::from_raw(0), slot)
}

/// `destination = global`, the global whose binding register is `binding`.
pub(crate) fn global_get(destination: Register, binding: Register) -> WideInstruction {
    three_registers(Op::WasmGlobalGet, destination, binding, Register::from_raw(0), 0)
}

/// `global = value`, the global whose binding register is `binding`.
pub(crate) fn global_set(value: Register, binding: Register) -> WideInstruction {
    three_registers(Op::WasmGlobalSet, value, binding, Register::from_raw(0), 0)
}

/// `result = operator(input)` on an i31 reference, the operator its selector.
pub(crate) fn i31_operation(result: Register, input: Register, operator: I31Operator) -> WideInstruction {
    three_registers(Op::WasmI31, result, input, Register::from_raw(0), operator as u32)
}

/// `effective = address + offset`, a memory32 effective address on `memory`, `offset` the
/// constant the lowering appended to the constant pool.
pub(crate) fn memory_address(
    effective: Register,
    address: Register,
    memory: Register,
    offset: u32,
) -> WideInstruction {
    super::three_registers(Op::WasmMemoryAddress, effective, address, memory, offset)
}

/// `result = memory[selector] at effective`, a scalar or vector load from `memory`.
pub(crate) fn memory_load(
    result: Register,
    memory: Register,
    effective: Register,
    selector: u32,
) -> WideInstruction {
    super::three_registers(Op::WasmMemoryLoad, result, memory, effective, selector)
}

/// `memory[selector] at effective = value`, a scalar or vector store to `memory`.
pub(crate) fn memory_store(
    value: Register,
    memory: Register,
    effective: Register,
    selector: u32,
) -> WideInstruction {
    super::three_registers(Op::WasmMemoryStore, value, memory, effective, selector)
}

/// `result = vector` with lane `selector` replaced by `scalar`.
pub(crate) fn lane_replace(
    result: Register,
    vector: Register,
    scalar: Register,
    selector: u32,
) -> WideInstruction {
    super::three_registers(Op::WasmSimd, result, vector, scalar, selector)
}

/// `scalar = the lane selector of vector`.
pub(crate) fn lane_extract(scalar: Register, vector: Register, selector: u32) -> WideInstruction {
    three_registers(Op::WasmSimd, scalar, vector, Register::from_raw(0), selector)
}

/// `result = left op right` for the SIMD operator `selector` names (lane in its high bits).
pub(crate) fn simd(result: Register, left: Register, right: Option<Register>, selector: u32) -> WideInstruction {
    super::with_right(Op::WasmSimd, result, left, right, selector)
}

/// `result = shuffle(left, right)` by the 16 lane indices in constant slot `constant`.
pub(crate) fn simd_shuffle(
    result: Register,
    left: Register,
    right: Register,
    constant: u32,
) -> WideInstruction {
    super::three_registers(Op::WasmSimdShuffle, result, left, right, constant)
}

/// `result = memory.grow(delta)`.
pub(crate) fn memory_grow(result: Register, memory: Register, delta: Register) -> WideInstruction {
    super::three_registers(Op::WasmMemoryGrow, result, memory, delta, 0)
}

/// `result = the size of memory`.
pub(crate) fn memory_size(result: Register, memory: Register) -> WideInstruction {
    three_registers(Op::WasmMemorySize, result, memory, Register::from_raw(0), 0)
}

/// `memory[output ..] = source[input ..]` over `length` bytes, the source a data segment's
/// instance binding.
pub(crate) fn memory_init(
    memory: Register,
    source: Register,
    length: Register,
    output: Register,
    input: Register,
) -> WideInstruction {
    super::three_registers(
        Op::WasmMemoryInit,
        memory,
        source,
        length,
        ImmediateLayout::register_pair_immediate(output, input))
}

/// `memory[output ..] = source[input ..]` over `length` bytes, a copy between memories.
pub(crate) fn memory_copy(
    memory: Register,
    source: Register,
    length: Register,
    output: Register,
    input: Register,
) -> WideInstruction {
    super::three_registers(
        Op::WasmMemoryCopy,
        memory,
        source,
        length,
        ImmediateLayout::register_pair_immediate(output, input))
}

/// `memory[output .. output + length] = value`, a fill of `memory`.
pub(crate) fn memory_fill(
    memory: Register,
    value: Register,
    length: Register,
    output: Register,
) -> WideInstruction {
    super::three_registers(
        Op::WasmMemoryFill,
        memory,
        value,
        length,
        ImmediateLayout::register_pair_immediate(output, output))
}

/// A sequentially consistent fence.
pub(crate) fn atomic_fence() -> WideInstruction {
    three_registers(Op::WasmAtomicFence, Register::from_raw(0), Register::from_raw(0), Register::from_raw(0), 0)
}

/// `result = the atomic operator (operator) on memory`, its window `inputs` registers wide.
pub(crate) fn atomic_access(
    result: Register,
    memory: Register,
    inputs: u16,
    operator: u32,
) -> WideInstruction {
    WideInstruction::new(Op::WasmAtomicAccess, result.raw(), memory.raw(), inputs, operator)
}

/// Drops the instance binding of element or data segment `slot`.
pub(crate) fn segment_drop(slot: u16) -> WideInstruction {
    three_registers(Op::WasmSegmentDrop, Register::from_raw(0), Register::from_raw(0), Register::from_raw(0), u32::from(slot))
}

/// Copies `length` items of element segment `elements` into `table` at `output`, from `input`.
pub(crate) fn table_init(
    table: Register,
    elements: Register,
    length: Register,
    output: Register,
    input: Register,
) -> WideInstruction {
    super::three_registers(
        Op::WasmTableInit,
        table,
        elements,
        length,
        ImmediateLayout::register_pair_immediate(output, input))
}
