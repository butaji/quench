//! ProgramStore: wasm signature records.

use super::*;

impl ProgramStore {
    /// Attach the module's canonical type facts; a code identity cannot acquire
    /// a different signature authority after functions have been registered.
    #[quench_macros::test_visible]
    pub(crate) fn attach_wasm_signatures(
        &mut self,
        id: ProgramId,
        signatures: &Rc<crate::wasm::WasmSignatures>,
    ) -> bool {
        let Some(entry) = self.entry_mut(id) else {
            return false;
        };
        if let Some(existing) = &entry.wasm_signatures {
            return Rc::ptr_eq(existing, signatures);
        }
        if entry.residual.validate_unless_proven().is_err()
            || signatures.defined_count() != entry.residual.function_count()
        {
            return false;
        }
        // A function its module lowers on its first call reads only the module's own pool.
        for function in entry
            .residual
            .functions
            .iter()
            .filter_map(crate::bytecode::FunctionSlot::record)
        {
            for instruction in &function.code {
                let instruction = function.widened(*instruction);
                if !wasm_record_instruction_valid(signatures, function, instruction) {
                    return false;
                }
            }
        }
        entry.wasm_signatures = Some(signatures.clone());
        true
    }

    pub fn wasm_function_signature(
        &self,
        id: ProgramId,
        index: u32,
    ) -> Option<&crate::WasmSignature> {
        self.entry(id)?
            .wasm_signatures
            .as_ref()?
            .defined_signature(index)
    }

    #[inline]
    pub fn wasm_signatures(&self, id: ProgramId) -> Option<&crate::wasm::WasmSignatures> {
        self.entry(id)?.wasm_signatures.as_deref()
    }

    /// The program's signature pool, shared: a caller that runs the program keeps its
    /// signatures and declarations borrowed across the call without copying them.
    pub fn wasm_signatures_shared(&self, id: ProgramId) -> Option<Rc<crate::wasm::WasmSignatures>> {
        self.entry(id)?.wasm_signatures.clone()
    }
}

/// Whether one instruction's operands name what the module declares for them.
fn wasm_record_instruction_valid(
    signatures: &crate::wasm::WasmSignatures,
    function: &crate::bytecode::Function,
    instruction: crate::bytecode::WideInstruction,
) -> bool {
    match crate::staged::wasm_record_check(instruction.op()) {
        crate::staged::WasmRecordCheck::RefFunc => {
            signatures.get(instruction.imm() as usize).is_some()
        }
        crate::staged::WasmRecordCheck::IndirectTarget => {
            signatures.type_signature(instruction.imm()).is_some()
        }
        _ if matches!(
            crate::staged::wasm_gc::GcStep::of(instruction.op()),
            Some(crate::staged::wasm_gc::GcStep::StructNew { .. })
        ) =>
        {
            wasm_struct_new_valid(signatures, instruction)
        }
        crate::staged::WasmRecordCheck::RefGetDesc => signatures
            .declarations
            .descriptor_type(instruction.imm())
            .is_some(),
        crate::staged::WasmRecordCheck::ArraySegment => {
            wasm_array_segment_valid(signatures, instruction)
        }
        crate::staged::WasmRecordCheck::ArrayNew => {
            wasm_array_new_valid(signatures, function, instruction)
        }
        crate::staged::WasmRecordCheck::DescriptorReference => {
            wasm_reference_descriptor_valid(signatures, instruction)
        }
        crate::staged::WasmRecordCheck::ReferenceTest => {
            wasm_reference_test_valid(signatures, instruction)
        }
        _ => true,
    }
}

/// A reference's target tag must name a descriptor type the module declares.
fn wasm_reference_descriptor_valid(
    signatures: &crate::wasm::WasmSignatures,
    instruction: crate::bytecode::WideInstruction,
) -> bool {
    crate::wasm::reference::ReferenceTarget::from_tag(instruction.imm())
        .and_then(|target| target.descriptor_type(&signatures.declarations))
        .is_some()
}

/// A reference test's target tag must name a reference type the module declares as callable.
fn wasm_reference_test_valid(
    signatures: &crate::wasm::WasmSignatures,
    instruction: crate::bytecode::WideInstruction,
) -> bool {
    crate::wasm::reference::ReferenceTarget::from_tag(instruction.imm())
        .and_then(|target| target.reference_type())
        .and_then(|ty| {
            signatures
                .declarations
                .callable_value_type(wasmparser::ValType::Ref(ty))
        })
        .is_some()
}

/// The `struct.new` family: its descriptor and field types must be declared and defaultable.
fn wasm_struct_new_valid(
    signatures: &crate::wasm::WasmSignatures,
    instruction: crate::bytecode::WideInstruction,
) -> bool {
    let Some(crate::staged::wasm_gc::GcStep::StructNew {
        default,
        descriptor,
    }) = crate::staged::wasm_gc::GcStep::of(instruction.op())
    else {
        unreachable!("guarded by the struct constructor test")
    };
    signatures
        .declarations
        .struct_fields(instruction.imm())
        .is_some_and(|fields| {
            descriptor
                == signatures
                    .declarations
                    .descriptor_type(instruction.imm())
                    .is_some()
                && fields.iter().all(|field| match field.element_type {
                    wasmparser::StorageType::I8 | wasmparser::StorageType::I16 => true,
                    wasmparser::StorageType::Val(ty) => {
                        signatures.declarations.callable_value_type(ty).is_some()
                            && (!default || ty.is_defaultable())
                    }
                })
                && (default && !descriptor
                    || usize::from(instruction.register_window().count)
                        == if default {
                            1
                        } else {
                            fields.len() + usize::from(descriptor)
                        })
        })
}

/// The `array.segment` family: the window's count and the element kind must match the field.
fn wasm_array_segment_valid(
    signatures: &crate::wasm::WasmSignatures,
    instruction: crate::bytecode::WideInstruction,
) -> bool {
    use crate::wasm::gc::ArraySegmentInput;
    instruction.register_window().count == ArraySegmentInput::COUNT
        && signatures
            .declarations
            .array_field(instruction.imm())
            .is_some_and(|field| {
                matches!(
                    crate::staged::wasm_gc::GcStep::of(instruction.op()),
                    Some(crate::staged::wasm_gc::GcStep::ArraySegment { kind, .. })
                        if kind.accepts(field.element_type)
                ) && match field.element_type {
                    wasmparser::StorageType::Val(ty) => {
                        signatures.declarations.callable_value_type(ty).is_some()
                    }
                    _ => true,
                }
            })
}

/// The `array.new` family: the element type must be declared, and a fixed-length
/// constructor's operands must lie within the function's registers.
fn wasm_array_new_valid(
    signatures: &crate::wasm::WasmSignatures,
    function: &crate::bytecode::Function,
    instruction: crate::bytecode::WideInstruction,
) -> bool {
    signatures
        .declarations
        .array_field(instruction.imm())
        .is_some_and(|field| {
            let valid = match field.element_type {
                wasmparser::StorageType::I8 | wasmparser::StorageType::I16 => true,
                wasmparser::StorageType::Val(ty) => {
                    signatures.declarations.callable_value_type(ty).is_some()
                        && (!crate::staged::wasm_array_new_defaulted(instruction.op())
                            || ty.is_defaultable())
                }
            };
            valid
                && (!crate::staged::wasm_array_new_fixed(instruction.op())
                    || usize::from(instruction.register_b())
                        .checked_add(usize::from(instruction.register_window().count))
                        .is_some_and(|end| end <= usize::from(function.registers)))
        })
}
