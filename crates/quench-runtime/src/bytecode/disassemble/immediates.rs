//! The Wasm immediates of an instruction, for `write_immediate`.

use super::*;

/// The tag, index or field a Wasm immediate of a reference, exception or GC instruction names.
pub(super) fn write_wasm_tag_value(
    output: &mut String,
    instruction: WideInstruction,
) -> fmt::Result {
    match instruction.op().immediate_role() {
        ImmediateRole::WasmGcField => write!(
            output,
            " field={:?}",
            crate::wasm::gc::GcField::from_tag(instruction.imm())
        ),
        ImmediateRole::WasmExceptionFieldIndex => write!(output, " payload={}", instruction.imm()),
        ImmediateRole::WasmGcTypeIndex => write!(output, " type={}", instruction.imm()),
        ImmediateRole::WasmNonNullCheck => write!(
            output,
            " check={:?}",
            crate::wasm::reference::NonNullCheck::from_tag(instruction.imm())
        ),
        _ => write_wasm_reference_value(output, instruction),
    }
}

/// The target, conversion or operator of a Wasm reference, i31 or integer immediate.
fn write_wasm_reference_value(output: &mut String, instruction: WideInstruction) -> fmt::Result {
    match instruction.op().immediate_role() {
        #[cfg(feature = "wasm")]
        ImmediateRole::WasmReferenceTarget => write!(
            output,
            " target={:?}",
            crate::wasm::reference::ReferenceTarget::from_tag(instruction.imm())
                .and_then(|target| target.reference_type())
        ),
        #[cfg(not(feature = "wasm"))]
        ImmediateRole::WasmReferenceTarget => write!(output, " target={}", instruction.imm()),
        ImmediateRole::WasmExternalConversion => write!(
            output,
            " conversion={:?}",
            crate::wasm::reference::ExternalConversion::from_tag(instruction.imm())
        ),
        ImmediateRole::WasmI31Operator => write!(
            output,
            "{:?}",
            crate::wasm::i31::I31Operator::from_tag(instruction.imm())
        ),
        ImmediateRole::WasmI32UnaryOperator => write!(
            output,
            " operator={:?}",
            crate::wasm::integer::I32UnaryOperator::from_tag(instruction.imm())
        ),
        _ => Ok(()),
    }
}
