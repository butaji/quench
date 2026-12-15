//! GC operations use the common heap and activation registers.
use crate::wasm::unsupported::WasmUnsupported;
use crate::staged::wasm_gc::{Aggregate, GcStep};
use wasmparser::{FieldType, StorageType};

mod field;
pub(crate) mod layout;
pub(crate) use layout::WORD;
mod array;
mod storage;
pub use field::{GcField, GcFieldValue, NO_STATIC_OFFSET, static_offset};
pub(crate) use layout::ObjectLayout;
pub(crate) use storage::storage_subtype;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum GcFieldAccess {
    Read,
    ReadSigned,
    ReadUnsigned,
    Write,
}

impl GcFieldAccess {
    pub(crate) fn supports(self, field: FieldType) -> bool {
        match self {
            Self::Write => field.mutable,
            Self::Read => matches!(field.element_type, StorageType::Val(_)),
            Self::ReadSigned | Self::ReadUnsigned => {
                matches!(field.element_type, StorageType::I8 | StorageType::I16)
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ArraySegmentKind {
    Data,
    Element,
}

impl ArraySegmentKind {
    pub(crate) fn accepts(self, storage: StorageType) -> bool {
        match self {
            Self::Data => Self::data_load(storage).is_some(),
            Self::Element => matches!(storage, StorageType::Val(wasmparser::ValType::Ref(_))),
        }
    }
    pub(crate) fn data_load(storage: StorageType) -> Option<super::memory::MemoryLoad> {
        use super::memory::MemoryLoad;
        Some(match storage {
            StorageType::I8 => MemoryLoad::I32Load8U,
            StorageType::I16 => MemoryLoad::I32Load16U,
            StorageType::Val(wasmparser::ValType::I32) => MemoryLoad::I32Load,
            StorageType::Val(wasmparser::ValType::I64) => MemoryLoad::I64Load,
            StorageType::Val(wasmparser::ValType::F32) => MemoryLoad::F32Load,
            StorageType::Val(wasmparser::ValType::F64) => MemoryLoad::F64Load,
            StorageType::Val(wasmparser::ValType::V128) => MemoryLoad::V128Load,
            _ => return None,
        })
    }
}

/// The complete constructor operand/root window; the type index remains immediate.
#[repr(u16)]
pub enum ArraySegmentInput {
    Offset,
    Count,
    Segment,
}
impl ArraySegmentInput {
    pub const COUNT: u16 = Self::Segment as u16 + 1;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StructConstruction {
    New,
    Default,
    Described,
    DefaultDescribed,
}
impl StructConstruction {
    pub(crate) fn defaulted(self) -> bool {
        matches!(self, Self::Default | Self::DefaultDescribed)
    }
    pub(crate) fn described(self) -> bool {
        matches!(self, Self::Described | Self::DefaultDescribed)
    }
    pub(crate) fn from_operator(operator: &Operator<'_>) -> Option<(u32, Self)> {
        Some(match *operator {
            Operator::StructNew { struct_type_index } => (struct_type_index, Self::New),
            Operator::StructNewDefault { struct_type_index } => (struct_type_index, Self::Default),
            Operator::StructNewDesc { struct_type_index } => (struct_type_index, Self::Described),
            Operator::StructNewDefaultDesc { struct_type_index } => {
                (struct_type_index, Self::DefaultDescribed)
            }
            _ => return None,
        })
    }
}

use super::*;

/// The access and array type of an array element operator.
fn array_element_access(operator: &Operator<'_>) -> Option<(GcFieldAccess, u32)> {
    match *operator {
        Operator::ArrayGet { array_type_index } => Some((GcFieldAccess::Read, array_type_index)),
        Operator::ArrayGetS { array_type_index } => {
            Some((GcFieldAccess::ReadSigned, array_type_index))
        }
        Operator::ArrayGetU { array_type_index } => {
            Some((GcFieldAccess::ReadUnsigned, array_type_index))
        }
        Operator::ArraySet { array_type_index } => Some((GcFieldAccess::Write, array_type_index)),
        _ => None,
    }
}

/// The access, struct type and field of a struct field operator.
fn struct_field_access(operator: &Operator<'_>) -> Option<(GcFieldAccess, u32, u32)> {
    match *operator {
        Operator::StructGet {
            struct_type_index,
            field_index,
        } => Some((GcFieldAccess::Read, struct_type_index, field_index)),
        Operator::StructGetS {
            struct_type_index,
            field_index,
        } => Some((GcFieldAccess::ReadSigned, struct_type_index, field_index)),
        Operator::StructGetU {
            struct_type_index,
            field_index,
        } => Some((GcFieldAccess::ReadUnsigned, struct_type_index, field_index)),
        Operator::StructSet {
            struct_type_index,
            field_index,
        } => Some((GcFieldAccess::Write, struct_type_index, field_index)),
        _ => None,
    }
}

impl Lowering<'_> {
    pub(super) fn gc_operator(&mut self, operator: &Operator<'_>) -> Result<bool, Diagnostic> {
        if let Some((access, index)) = array_element_access(operator) {
            self.array_element(access, index)?;
            return Ok(true);
        }
        if self.array_operator(operator)? {
            return Ok(true);
        }
        if let Some((access, index, field)) = struct_field_access(operator) {
            return self.struct_field(access, index, field).map(|()| true);
        }
        if let Operator::RefGetDesc { type_index } = *operator {
            self.get_descriptor(type_index)?;
            return Ok(true);
        }
        let Some((index, mode)) = StructConstruction::from_operator(operator) else {
            return Ok(false);
        };
        self.struct_constructor(index, mode)?;
        Ok(true)
    }

    fn get_descriptor(&mut self, type_index: u32) -> Result<(), Diagnostic> {
        if self
            .signatures
            .declarations
            .descriptor_type(type_index)
            .is_none()
        {
            return Err(Diagnostic::unsupported(
                self.name,
                WasmUnsupported::TypeHasNoDescriptor,
            ));
        }
        if self.path == Reachability::Live {
            let source = self.pop()?;
            let result = self.push()?;
            self.emit_emission(wasm_emit::two_registers(GcStep::GetDescriptor.op(), result, source, type_index))?;
        }
        Ok(())
    }

    /// The descriptor and declared fields of a struct constructor, checked against its form.
    /// Returns the declared field count.
    fn check_struct_constructor(
        &self,
        index: u32,
        mode: StructConstruction,
    ) -> Result<usize, Diagnostic> {
        if mode.described()
            != self
                .signatures
                .declarations
                .descriptor_type(index)
                .is_some()
        {
            return Err(Diagnostic::unsupported(
                self.name,
                WasmUnsupported::StructConstructorDescriptorMismatch,
            ));
        }
        let fields = self
            .signatures
            .declarations
            .struct_fields(index)
            .ok_or_else(|| {
                Diagnostic::unsupported(self.name, WasmUnsupported::UnsupportedStructDeclaration)
            })?;
        for field in fields {
            self.check_constructed_value(
                field.element_type,
                mode.defaulted(),
                WasmUnsupported::UnsupportedStructField,
            )?;
        }
        Ok(fields.len())
    }

    /// A value a constructor stores must have a type the lowering can hold, and a defaulted
    /// constructor needs a defaultable one.
    fn check_constructed_value(
        &self,
        element: StorageType,
        defaulted: bool,
        unsupported: WasmUnsupported,
    ) -> Result<(), Diagnostic> {
        if let StorageType::Val(ty) = element
            && (self
                .signatures
                .declarations
                .callable_value_type(ty)
                .is_none()
                || defaulted && !ty.is_defaultable())
        {
            return Err(Diagnostic::unsupported(self.name, unsupported));
        }
        Ok(())
    }

    /// Takes the top `count` registers as an operand window and returns its base, which must lie
    /// above the control base; the stack then ends at the base.
    fn take_operand_window(
        &mut self,
        count: u16,
        missing: WasmUnsupported,
    ) -> Result<Register, Diagnostic> {
        let base = self
            .depth
            .checked_sub(count)
            .filter(|&base| base >= self.control_base().raw())
            .map(Register::from_raw)
            .ok_or_else(|| Diagnostic::unsupported(self.name, missing))?;
        self.depth = base.raw();
        Ok(base)
    }

    fn struct_constructor(
        &mut self,
        index: u32,
        mode: StructConstruction,
    ) -> Result<(), Diagnostic> {
        let field_count = self.check_struct_constructor(index, mode)?;
        if self.path == Reachability::Live {
            self.emit_struct_new(index, mode, field_count)?;
        }
        Ok(())
    }

    /// The operand count of a live `struct.new`: its fields unless defaulted, plus the descriptor.
    fn struct_inputs(
        &self,
        mode: StructConstruction,
        field_count: usize,
    ) -> Result<u16, Diagnostic> {
        let fields = if mode.defaulted() {
            0
        } else {
            u16::try_from(field_count).map_err(|_| {
                Diagnostic::unsupported(
                    self.name,
                    WasmUnsupported::StructInputWindowOverflow,
                )
            })?
        };
        fields
            .checked_add(u16::from(mode.described()))
            .ok_or_else(|| {
                Diagnostic::unsupported(
                    self.name,
                    WasmUnsupported::StructInputWindowOverflow,
                )
            })
    }

    /// Emits a live `struct.new` whose operands are the top `inputs` registers.
    fn emit_struct_new(
        &mut self,
        index: u32,
        mode: StructConstruction,
        field_count: usize,
    ) -> Result<(), Diagnostic> {
        let inputs = self.struct_inputs(mode, field_count)?;
        let base = self.take_operand_window(inputs, WasmUnsupported::MissingStructFields)?;
        let result = self.push()?;
        self.emit_emission(WideInstruction::new(
            GcStep::StructNew {
                default: mode.defaulted(),
                descriptor: mode.described(),
            }
            .op(),
            result.raw(),
            if mode == StructConstruction::Default { 0 } else { base.raw() },
            inputs,
            index,
        ))
    }

    /// The `c` operand of a struct read of field `field` of the struct type `index`: the field's
    /// payload offset in the declared layout, or `NO_STATIC_OFFSET` where it does not fit the operand.
    fn static_field_offset(&self, index: u32, field: u32) -> u16 {
        self.signatures
            .declarations
            .layout(index)
            .and_then(|layout| layout.offset(field as usize))
            .and_then(|offset| u16::try_from(offset).ok())
            .filter(|&offset| offset != NO_STATIC_OFFSET)
            .unwrap_or(NO_STATIC_OFFSET)
    }

    fn struct_field(
        &mut self,
        access: GcFieldAccess,
        index: u32,
        field: u32,
    ) -> Result<(), Diagnostic> {
        let declaration = self
            .signatures
            .declarations
            .struct_fields(index)
            .and_then(|fields| fields.get(field as usize))
            .copied()
            .filter(|field| access.supports(*field))
            .ok_or_else(|| {
                Diagnostic::unsupported(self.name, WasmUnsupported::InvalidStructFieldAccess)
            })?;
        if let StorageType::Val(ty) = declaration.element_type
            && self
                .signatures
                .declarations
                .callable_value_type(ty)
                .is_none()
        {
            return Err(Diagnostic::unsupported(
                self.name,
                WasmUnsupported::UnsupportedStructField,
            ));
        }
        if self.path == Reachability::Live {
            self.emit_struct_field(access, index, field, declaration.element_type)?;
        }
        Ok(())
    }

    /// Emits a live struct field access of `element_type` (`struct_field`'s rows).
    fn emit_struct_field(
        &mut self,
        access: GcFieldAccess,
        index: u32,
        field: u32,
        element_type: StorageType,
    ) -> Result<(), Diagnostic> {
        let value = if access == GcFieldAccess::Write {
            Some(self.pop()?)
        } else {
            None
        };
        let reference = self.pop()?;
        let (a, b) = match value {
            Some(value) => (reference, value),
            None => (self.push()?, reference),
        };
        // Subtype prefixes keep packed types, and keep each prefix field's offset, so the storage
        // holds for every live object. A read and a write carry the field's static offset in `c`.
        let offset = self.static_field_offset(index, field);
        let field = GcField::new(field, element_type)
            .ok_or_else(|| Diagnostic::unsupported(self.name, WasmUnsupported::InvalidStructField))?;
        self.emit_emission(WideInstruction::new(
            GcStep::field_step(Aggregate::Struct, access).op(),
            a.raw(),
            b.raw(),
            offset,
            field.tag(),
        ))?;
        Ok(())
    }
}
