use super::*;

/// The vector and i32 types a region step reads and writes.
pub(super) fn admitted_type(ty: quench_runtime::WasmType) -> bool {
    matches!(
        ty,
        quench_runtime::WasmType::V128 | quench_runtime::WasmType::I32
    )
}

/// The staged operation `instruction` denotes, decoded with the run's constants: its constant
/// operands index `constants` as the lane's own do.
pub(super) fn decode_row(instruction: WideInstruction, constants: &[Value]) -> Option<Row> {
    let constant_at = |index: usize| {
        constants
            .get(index)
            .map(|&value| staged::Constant::untyped(value))
    };
    let constant_at: &dyn Fn(usize) -> Option<staged::Constant> = &constant_at;
    staged::Operation::decode(
        instruction,
        staged::DecodeContext {
            constant_at: Some(constant_at),
            ..staged::DecodeContext::EMPTY
        },
    )
}

/// What `instruction` is to a run, or `None` for an instruction that ends one.
pub(super) fn admit(
    instruction: WideInstruction,
    constants: &[Value],
    heap: quench_runtime::vm::tier_queries::HeapReads<'_>,
    memory: Option<u16>,
) -> Option<VectorAdmission> {
    let op = instruction.op();
    if let Some(operator) = I32BinaryOperator::from_register_op(op) {
        return Some(VectorAdmission::I32 {
            operator,
            immediate: None,
            row: decode_row(instruction, constants)?,
        });
    }
    if let Some(operator) = I32BinaryOperator::from_immediate_op(op) {
        let immediate = Some(instruction.imm() as i32);
        return Some(VectorAdmission::I32 {
            operator,
            immediate,
            row: decode_row(instruction, constants)?,
        });
    }
    if staged::wasm_simd(op) {
        return admit_simd(instruction, constants);
    }
    if staged::wasm_simd_shuffle(op) {
        return admit_shuffle(instruction, constants, heap);
    }
    if op.copies_register() {
        return Some(VectorAdmission::Move {
            row: decode_row(instruction, constants)?,
        });
    }
    if staged::loads_constant(op) {
        return admit_constant(instruction, constants, heap);
    }
    admit_memory(instruction, constants, memory)
}

/// The i32 comparison of a loop's back jump and its right operand: a register, or an immediate
/// for an immediate jump.
pub(super) fn loop_comparison(jump: WideInstruction) -> Option<(I32BinaryOperator, I32Right)> {
    let op = jump.op();
    match I32BinaryOperator::from_jump_op(op) {
        Some(comparison) => Some((comparison, I32Right::Register(quench_runtime::bytecode::Register::from_raw(jump.b())))),
        None => Some((
            I32BinaryOperator::from_immediate_jump_op(op)?,
            I32Right::Immediate(i32::from(jump.b() as i16)),
        )),
    }
}

/// A SIMD shuffle, whose lane indices are a v128 constant the row reads from the heap.
pub(super) fn admit_shuffle(
    instruction: WideInstruction,
    constants: &[Value],
    heap: quench_runtime::vm::tier_queries::HeapReads<'_>,
) -> Option<VectorAdmission> {
    heap.v128(instruction_constant(instruction, constants)?)?;
    Some(VectorAdmission::Shuffle {
        row: decode_row(instruction, constants)?,
    })
}

/// A SIMD operator the kernel of which runs on vectors and i32s alone.
pub(super) fn admit_simd(instruction: WideInstruction, constants: &[Value]) -> Option<VectorAdmission> {
    let (kernel, lane) = SimdKernel::of(instruction.imm())?;
    if !(admitted_type(kernel.left)
        && kernel.right.is_none_or(admitted_type)
        && admitted_type(kernel.result_type(lane)))
    {
        return None;
    }
    Some(VectorAdmission::Simd {
        kernel,
        lane,
        row: decode_row(instruction, constants)?,
    })
}

/// The constant an instruction names, when it has one in `constants`.
pub(super) fn instruction_constant(
    instruction: WideInstruction,
    constants: &[Value],
) -> Option<Value> {
    constants.get(instruction.constant_index()).copied()
}

/// A constant load: a v128 constant as its bytes, any other as the constant itself.
pub(super) fn admit_constant(
    instruction: WideInstruction,
    constants: &[Value],
    heap: quench_runtime::vm::tier_queries::HeapReads<'_>,
) -> Option<VectorAdmission> {
    let value = instruction_constant(instruction, constants)?;
    match heap.v128(value) {
        Some(bytes) => Some(VectorAdmission::VectorConstant(u128::from_le_bytes(bytes))),
        None => Some(VectorAdmission::Constant(value)),
    }
}

/// A v128 memory access on the memory register: an address, or a v128 load or store.
pub(super) fn admit_memory(
    instruction: WideInstruction,
    constants: &[Value],
    memory: Option<u16>,
) -> Option<VectorAdmission> {
    let op = instruction.op();
    if staged::wasm_memory_address(op) && Some(instruction.c()) == memory {
        Some(VectorAdmission::Address {
            row: decode_row(instruction, constants)?,
        })
    } else if staged::wasm_memory_load(op)
        && Some(instruction.b()) == memory
        && MemoryLoad::from_tag(instruction.imm()) == Some(MemoryLoad::V128Load)
    {
        Some(VectorAdmission::Load)
    } else if staged::wasm_memory_store(op)
        && Some(instruction.b()) == memory
        && MemoryStore::from_tag(instruction.imm()) == Some(MemoryStore::V128Store)
    {
        Some(VectorAdmission::Store)
    } else {
        None
    }
}
