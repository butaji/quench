//! The field steps of the Wasm GC value opcodes: `struct.get`/`set` and `array.get`/`set`, whose
//! operands are decoded from their registers and whose access the GC rules make on the heap.

use super::super::super::wasm_gc::GcFieldIndex;
use super::*;
use crate::staged::wasm_gc::{Aggregate, field_read, field_write};
use crate::wasm::gc::{GcField, GcFieldAccess, static_offset};
use crate::bytecode::Register;

/// A field access's operands (`Vm::wasm_field_operands`): the object, the field or element, its
/// storage and access, and the value a write stores.
pub struct FieldOperands {
    pub reference: Value,
    pub location: GcFieldIndex,
    pub field: GcField,
    pub access: GcFieldAccess,
    pub value: Option<Value>,
    /// A struct access's field's static payload offset (`static_offset` of the `c` operand, which a read
    /// and a write both carry), `None` for an array access or an operand that does not carry it.
    pub offset: Option<u32>,
    /// Whether the access is a `*Raw` form: the data register holds the field's Wasm bits as a raw
    /// word (`compile::liveness::raw_webs`), which moves to or from the storage untouched.
    pub raw: bool,
}

impl Vm {
    /// The operands of the field step `step` (`struct.get`/`set`, `array.get`/`set`) of the
    /// instruction `i`, read from its registers.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn wasm_field_operands(
        &self,
        step: GcStep,
        i: WideInstruction,
        read: impl Fn(&Self, Register) -> Value,
    ) -> Result<FieldOperands, JsError> {
        let (aggregate, access) = step.field().expect("field step");
        let field = GcField::from_tag(i.imm()).expect("validated field operand");
        let raw = i.op().traits().has(crate::bytecode::Traits::RAW_FORM);
        match aggregate {
            Aggregate::Struct => Ok(self.wasm_struct_field_operands(i, read, field, access, raw)),
            Aggregate::Array => self.wasm_array_field_operands(i, read, field, access, raw),
        }
    }

    /// The operands of a struct field access: the struct's reference, the field's index, and the
    /// value a write stores, with the field's static offset from `c`.
    #[inline]
    fn wasm_struct_field_operands(
        &self,
        i: WideInstruction,
        read: impl Fn(&Self, Register) -> Value,
        field: GcField,
        access: GcFieldAccess,
        raw: bool,
    ) -> FieldOperands {
        let write = access == GcFieldAccess::Write;
        let reference = read(
            self,
            if write {
                i.register_a()
            } else {
                i.register_b()
            },
        );
        FieldOperands {
            reference,
            location: GcFieldIndex::Struct(field.index()),
            field,
            access,
            value: write.then(|| read(self, i.register_b())),
            offset: static_offset(i.c()),
            raw,
        }
    }

    /// The operands of an array element access: the array's reference, the element's index, and
    /// the value a write stores.
    #[inline]
    fn wasm_array_field_operands(
        &self,
        i: WideInstruction,
        read: impl Fn(&Self, Register) -> Value,
        field: GcField,
        access: GcFieldAccess,
        raw: bool,
    ) -> Result<FieldOperands, JsError> {
        let write = access == GcFieldAccess::Write;
        let (reference, index) = if write {
            (i.register_a(), i.register_b())
        } else {
            (i.register_b(), i.register_c())
        };
        let location = GcFieldIndex::Array(Self::wasm_u32_operand(read(self, index))?);
        let value = write.then(|| read(self, i.register_c()));
        Ok(FieldOperands {
            reference: read(self, reference),
            location,
            field,
            access,
            value,
            offset: None,
            raw,
        })
    }

    /// The bits a field write stores: a raw form stores the value's Wasm bits as they are.
    #[inline]
    fn wasm_field_stored_bits(&self, field: GcField, raw: bool, value: Value) -> u64 {
        if raw {
            value.to_bits()
        } else {
            self.wasm_stored_bits(field, value)
        }
    }

    /// The field access the GC rules make on the heap (`staged::wasm_gc`): the value it reads, or
    /// the trap or validation error a miss raises.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn wasm_field_rule(&mut self, operands: FieldOperands) -> Result<Option<Value>, JsError> {
        let FieldOperands {
            reference,
            location,
            field,
            access,
            value,
            offset,
            raw,
        } = operands;
        let (aggregate, index) = match location {
            GcFieldIndex::Struct(index) => (Aggregate::Struct, index),
            GcFieldIndex::Array(index) => (Aggregate::Array, index),
        };
        let (reference, index) = (reference.to_bits(), u64::from(index));
        let mut stage = HeapStage { vm: self };
        match value {
            Some(value) => {
                let bits = stage.vm.wasm_field_stored_bits(field, raw, value);
                field_write(&mut stage, aggregate, reference, index, field, bits, offset)
                    .map(|()| None)
            }
            None => {
                let word = field_read(
                    &mut stage, aggregate, reference, index, field, access, offset,
                )?;
                Ok(Some(if raw {
                    Value::from_bits(word)
                } else {
                    stage.vm.wasm_field_value(field, access, word)
                }))
            }
        }
    }

    /// The field step `step`, raising the trap a miss makes.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn wasm_field_step(
        &mut self,
        step: GcStep,
        i: WideInstruction,
        read: impl Fn(&Self, Register) -> Value + Copy,
    ) -> Result<Option<Value>, JsError> {
        let operands = self.wasm_field_operands(step, i, read)?;
        self.wasm_field_rule(operands)
    }
}
