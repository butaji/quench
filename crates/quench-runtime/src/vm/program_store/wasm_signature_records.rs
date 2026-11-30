//! ProgramStore: wasm signature records.

use super::*;

impl ProgramStore {
    /// Attach the module's canonical type facts; a code identity cannot acquire
    /// a different signature authority after functions have been registered.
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
        for function in entry.residual.functions.iter().filter_map(crate::bytecode::FunctionSlot::record) {
            for instruction in &function.code {
                let instruction = function.widened(*instruction);
                let valid = match crate::staged::wasm_record_check(instruction.op()) {
                    crate::staged::WasmRecordCheck::RefFunc => {
                        signatures.get(instruction.imm() as usize).is_some()
                    }
                    crate::staged::WasmRecordCheck::IndirectTarget => {
                        signatures.type_signature(instruction.imm()).is_some()
                    }
                    _ if matches!(
                        crate::staged::wasm_gc::GcStep::of(instruction.op()),
                        Some(crate::staged::wasm_gc::GcStep::StructNew { .. })
                    ) => {
                        let Some(crate::staged::wasm_gc::GcStep::StructNew { default, descriptor }) =
                            crate::staged::wasm_gc::GcStep::of(instruction.op())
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
                                        wasmparser::StorageType::I8
                                        | wasmparser::StorageType::I16 => true,
                                        wasmparser::StorageType::Val(ty) => {
                                            signatures
                                                .declarations
                                                .callable_value_type(ty)
                                                .is_some()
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
                    crate::staged::WasmRecordCheck::RefGetDesc => signatures
                        .declarations
                        .descriptor_type(instruction.imm())
                        .is_some(),
                    crate::staged::WasmRecordCheck::ArraySegment => {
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
                                            wasmparser::StorageType::Val(ty) => signatures
                                                .declarations
                                                .callable_value_type(ty)
                                                .is_some(),
                                            _ => true,
                                        }
                                })
                    }
                    crate::staged::WasmRecordCheck::ArrayNew => signatures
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
                                        .checked_add(usize::from(
                                            instruction.register_window().count,
                                        ))
                                        .is_some_and(|end| end <= usize::from(function.registers)))
                        }),
                    crate::staged::WasmRecordCheck::DescriptorReference => {
                        crate::wasm::reference::ReferenceTarget::from_tag(instruction.imm())
                            .and_then(|target| target.descriptor_type(&signatures.declarations))
                            .is_some()
                    }
                    crate::staged::WasmRecordCheck::ReferenceTest => {
                        crate::wasm::reference::ReferenceTarget::from_tag(instruction.imm())
                            .and_then(|target| target.reference_type())
                            .and_then(|ty| {
                                signatures
                                    .declarations
                                    .callable_value_type(wasmparser::ValType::Ref(ty))
                            })
                            .is_some()
                    }
                    _ => true,
                };
                if !valid {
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

    #[inline] pub fn wasm_signatures(&self, id: ProgramId) -> Option<&crate::wasm::WasmSignatures> {
        self.entry(id)?.wasm_signatures.as_deref()
    }

    /// The program's signature pool, shared: a caller that runs the program keeps its
    /// signatures and declarations borrowed across the call without copying them.
    pub fn wasm_signatures_shared(&self, id: ProgramId) -> Option<Rc<crate::wasm::WasmSignatures>> {
        self.entry(id)?.wasm_signatures.clone()
    }
}
