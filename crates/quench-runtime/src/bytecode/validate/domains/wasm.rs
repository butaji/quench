//! The WebAssembly immediates of the bytecode validator: the operator, reference and field
//! immediates the WebAssembly front end encodes, each bounded by its tag set.

/// The integer and memory operators of a WebAssembly immediate, else the float ones, which
/// `immediate_domains_in_bounds` leaves to the WebAssembly front end.
#[cfg(feature = "wasm")]
pub(super) fn wasm_immediate_in_bounds(instruction: crate::bytecode::WideInstruction) -> bool {
    match instruction.op().immediate_role() {
        crate::bytecode::ImmediateRole::WasmSimdOperator => {
            crate::wasm::simd::SimdOperator::from_selector(instruction.imm()).is_some()
        }
        crate::bytecode::ImmediateRole::WasmAtomicOperator => {
            crate::wasm::atomic::AtomicOperator::from_tag(instruction.imm()).is_some()
        }
        crate::bytecode::ImmediateRole::WasmMemoryLoadOperator => {
            crate::wasm::memory::MemoryLoad::from_tag(instruction.imm()).is_some()
        }
        crate::bytecode::ImmediateRole::WasmMemoryStoreOperator => {
            crate::wasm::memory::MemoryStore::from_tag(instruction.imm()).is_some()
        }
        crate::bytecode::ImmediateRole::WasmI64BinaryOperator => {
            crate::wasm::integer::I64BinaryOperator::from_tag(instruction.imm()).is_some()
        }
        crate::bytecode::ImmediateRole::WasmI64UnaryOperator => {
            crate::wasm::integer::I64UnaryOperator::from_tag(instruction.imm()).is_some()
        }
        _ => wasm_float_immediate_in_bounds(instruction),
    }
}

/// The float and conversion operators of a WebAssembly immediate, else the reference ones.
#[cfg(feature = "wasm")]
pub(super) fn wasm_float_immediate_in_bounds(
    instruction: crate::bytecode::WideInstruction,
) -> bool {
    match instruction.op().immediate_role() {
        crate::bytecode::ImmediateRole::WasmScalarConversionOperator => {
            crate::wasm::conversion::ScalarConversionOperator::from_tag(instruction.imm()).is_some()
        }
        crate::bytecode::ImmediateRole::WasmF32BinaryOperator => {
            crate::wasm::float::F32BinaryOperator::from_tag(instruction.imm()).is_some()
        }
        crate::bytecode::ImmediateRole::WasmF32UnaryOperator => {
            crate::wasm::float::F32UnaryOperator::from_tag(instruction.imm()).is_some()
        }
        crate::bytecode::ImmediateRole::WasmF64BinaryOperator => {
            crate::wasm::float::F64BinaryOperator::from_tag(instruction.imm()).is_some()
        }
        crate::bytecode::ImmediateRole::WasmF64UnaryOperator => {
            crate::wasm::float::F64UnaryOperator::from_tag(instruction.imm()).is_some()
        }
        _ => wasm_reference_immediate_in_bounds(instruction),
    }
}

/// Whether a WebAssembly reference, field or exception immediate names a valid index or tag.
#[cfg(feature = "wasm")]
pub(super) fn wasm_reference_immediate_in_bounds(
    instruction: crate::bytecode::WideInstruction,
) -> bool {
    match instruction.op().immediate_role() {
        crate::bytecode::ImmediateRole::WasmGcField => {
            crate::wasm::gc::GcField::from_tag(instruction.imm()).is_some()
        }
        crate::bytecode::ImmediateRole::WasmGcTypeIndex
        | crate::bytecode::ImmediateRole::WasmExceptionFieldIndex => true, // The attached graph owns this index domain.
        crate::bytecode::ImmediateRole::WasmNonNullCheck => {
            crate::wasm::reference::NonNullCheck::from_tag(instruction.imm()).is_some()
        }
        crate::bytecode::ImmediateRole::WasmReferenceTarget => {
            crate::wasm::reference::ReferenceTarget::from_tag(instruction.imm()).is_some()
        }
        crate::bytecode::ImmediateRole::WasmExternalConversion => {
            crate::wasm::reference::ExternalConversion::from_tag(instruction.imm()).is_some()
        }
        crate::bytecode::ImmediateRole::WasmI31Operator => {
            crate::wasm::i31::I31Operator::from_tag(instruction.imm()).is_some()
        }
        crate::bytecode::ImmediateRole::WasmI32UnaryOperator => {
            crate::wasm::integer::I32UnaryOperator::from_tag(instruction.imm()).is_some()
        }
        _ => true,
    }
}
