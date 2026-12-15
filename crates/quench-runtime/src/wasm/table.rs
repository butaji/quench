//! Table operators use ordinary VM references and captured instance bindings.

use crate::wasm::unsupported::WasmUnsupported;
use super::{Lowering, Reachability, WasmImportName, WasmReferenceInitializer};
use crate::{Diagnostic, bytecode::Register, staged::wasm_emit};
use wasmparser::{Operator, RefType, TableType};

/// Operands a `table.set` pops beyond its index: the value.
const TABLE_SET_OPERANDS: u16 = 2;
/// Operands a `table.get` pops beyond its index: none.
const TABLE_GET_OPERANDS: u16 = 1;

/// A table's limits/type and its single evaluated-per-instance initializer.
#[derive(Clone)]
pub struct WasmTable {
    pub ty: TableType,
    pub initializer: WasmTableInitializer,
}

/// Allocation/initialization and import binding are distinct instance transitions.
#[derive(Clone)]
pub enum WasmTableInitializer {
    Reference(WasmReferenceInitializer),
    Import(WasmImportName),
}

impl From<WasmReferenceInitializer> for WasmTableInitializer {
    fn from(value: WasmReferenceInitializer) -> Self {
        Self::Reference(value)
    }
}

impl From<TableType> for WasmTable {
    fn from(ty: TableType) -> Self {
        Self {
            ty,
            initializer: WasmReferenceInitializer::Null.into(),
        }
    }
}

pub(crate) const TABLE32_MAX_ELEMENTS: u64 = u32::MAX as u64;

pub(crate) fn table_index_limit(table64: bool) -> u64 {
    if table64 {
        u64::MAX
    } else {
        TABLE32_MAX_ELEMENTS
    }
}

pub(crate) fn supported_table(table: &TableType, types: &super::WasmTypes) -> bool {
    !table.shared
        && types
            .callable_value_type(wasmparser::ValType::Ref(table.element_type))
            .is_some()
        && table.initial <= table_index_limit(table.table64)
        && table.maximum.is_none_or(|maximum| {
            maximum >= table.initial && maximum <= table_index_limit(table.table64)
        })
}

impl Lowering<'_> {
    pub(super) fn table_binding(&mut self, index: u32) -> Result<Register, Diagnostic> {
        self.table_type(index)?;
        self.instance_binding(self.layout.slot(super::WasmBinding::Table(index as usize)))
    }

    pub(super) fn table_type(&self, index: u32) -> Result<RefType, Diagnostic> {
        self.tables
            .get(index as usize)
            .map(|table| table.ty.element_type)
            .ok_or_else(|| Diagnostic::unsupported(self.name, WasmUnsupported::TableIndexOutOfBounds))
    }

    pub(super) fn table_operator(&mut self, operator: &Operator<'_>) -> Result<bool, Diagnostic> {
        match *operator {
            Operator::CallIndirect { type_index, .. }
            | Operator::ReturnCallIndirect { type_index, .. }
            | Operator::CallRef { type_index }
            | Operator::ReturnCallRef { type_index } => {
                self.reference_call(operator, type_index)?
            }
            Operator::RefNull { .. } => self.ref_null()?,
            Operator::RefFunc { function_index } => self.ref_func(function_index)?,
            Operator::RefIsNull | Operator::RefAsNonNull => self.ref_test(operator)?,
            Operator::TableGet { table } | Operator::TableSet { table } => {
                self.table_access(operator, table)?
            }
            Operator::TableSize { table } | Operator::TableGrow { table } => {
                self.table_size_or_grow(operator, table)?
            }
            Operator::TableFill { table }
            | Operator::TableCopy {
                dst_table: table, ..
            } => self.table_fill_or_copy(operator, table)?,
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn reference_call(
        &mut self,
        operator: &Operator<'_>,
        type_index: u32,
    ) -> Result<(), Diagnostic> {
        let table = self.indirect_call_table(operator)?;
        let signature = self
            .signatures
            .intern(self.name, super::WasmCallableType::Declared(type_index))?;
        let shape = self.signatures.type_signature(signature).unwrap();
        let params = u16::try_from(shape.params.len()).map_err(|_| {
            Diagnostic::unsupported(self.name, WasmUnsupported::TooManyReferenceCallParameters)
        })?;
        let results = u16::try_from(shape.results.len())
            .map_err(|_| Diagnostic::unsupported(self.name, WasmUnsupported::TooManyReferenceCallResults))?;
        if self.path == Reachability::Live {
            let target = self.pop()?;
            self.emit_call_target(table, target, signature)?;
            let tail = matches!(
                operator,
                Operator::ReturnCallIndirect { .. } | Operator::ReturnCallRef { .. }
            );
            self.emit_wasm_call(
                params,
                results,
                super::WasmCallTarget::Reference(target),
                tail,
            )?;
        }
        Ok(())
    }

    /// The table of an indirect call, which must hold callable function references.
    fn indirect_call_table(&self, operator: &Operator<'_>) -> Result<Option<u32>, Diagnostic> {
        let table_index = match *operator {
            Operator::CallIndirect { table_index, .. }
            | Operator::ReturnCallIndirect { table_index, .. } => table_index,
            _ => return Ok(None),
        };
        let callable = self
            .signatures
            .declarations
            .callable_value_type(wasmparser::ValType::Ref(self.table_type(table_index)?));
        if callable.is_none_or(|ty| {
            matches!(
                ty,
                super::WasmType::Reference {
                    kind: super::WasmReferenceKind::External,
                    ..
                }
            )
        }) {
            return Err(Diagnostic::unsupported(
                self.name,
                WasmUnsupported::UnsupportedIndirectCallTable,
            ));
        }
        Ok(Some(table_index))
    }

    /// Resolves the callee: an indirect call's table entry, or the reference's own function.
    fn emit_call_target(
        &mut self,
        table: Option<u32>,
        target: Register,
        signature: u32,
    ) -> Result<(), Diagnostic> {
        let Some(table_index) = table else {
            // Validation proves the callable type; preserve the original function/capture.
            return self.emit_emission(wasm_emit::ref_as_non_null(
                target,
                target,
                super::reference::NonNullCheck::Function as u32,
            ));
        };
        let depth = self.depth;
        self.depth = target.raw() + 1;
        let table = self.table_binding(table_index)?;
        self.emit_emission(wasm_emit::indirect_target(target, table, signature))?;
        self.depth = depth;
        Ok(())
    }

    fn ref_null(&mut self) -> Result<(), Diagnostic> {
        if self.path == Reachability::Live {
            let result = self.push()?;
            // Heap type is a validation fact; the runtime null value is uniform.
            let constant = self.append_constant(crate::bytecode::Constant::Null)?;
            self.emit_emission(wasm_emit::load_constant(result, constant))?;
        }
        Ok(())
    }

    fn ref_func(&mut self, function_index: u32) -> Result<(), Diagnostic> {
        self.signatures
            .get(function_index as usize)
            .ok_or_else(|| {
                Diagnostic::unsupported(self.name, WasmUnsupported::FunctionReferenceOutOfBounds)
            })?;
        if self.path == Reachability::Live {
            let result = self.push()?;
            self.emit_emission(wasm_emit::ref_func(result, function_index))?;
        }
        Ok(())
    }

    fn ref_test(&mut self, operator: &Operator<'_>) -> Result<(), Diagnostic> {
        if self.path == Reachability::Live {
            let input = self.pop()?;
            let result = self.push()?;
            let instruction = match operator {
                Operator::RefIsNull => wasm_emit::ref_is_null(result, input),
                _ => wasm_emit::ref_as_non_null(
                    result,
                    input,
                    super::reference::NonNullCheck::Reference as u32,
                ),
            };
            self.emit_emission(instruction)?;
        }
        Ok(())
    }

    fn table_access(&mut self, operator: &Operator<'_>, table: u32) -> Result<(), Diagnostic> {
        self.table_type(table)?;
        if self.path == Reachability::Live {
            let write = matches!(operator, Operator::TableSet { .. });
            let value = if write { Some(self.pop()?) } else { None };
            let index = self.pop()?;
            let depth = self.depth;
            self.depth = index.raw()
                + if write {
                    TABLE_SET_OPERANDS
                } else {
                    TABLE_GET_OPERANDS
                };
            let table = self.table_binding(table)?;
            let instruction = match value {
                Some(value) => wasm_emit::table_set(value, table, index),
                None => wasm_emit::table_get(index, table, index),
            };
            self.emit_emission(instruction)?;
            self.depth = depth;
            if !write {
                self.push()?;
            }
        }
        Ok(())
    }

    fn table_size_or_grow(
        &mut self,
        operator: &Operator<'_>,
        table: u32,
    ) -> Result<(), Diagnostic> {
        self.table_type(table)?;
        if self.path == Reachability::Live {
            let grow = matches!(operator, Operator::TableGrow { .. });
            let operands = if grow {
                Some((self.pop()?, self.pop()?))
            } else {
                None
            };
            let result = self.push()?;
            let depth = self.depth;
            if let Some((delta, _)) = operands {
                self.depth = delta.raw() + 1;
            }
            let table = self.table_binding(table)?;
            let instruction = match operands {
                Some((delta, initial)) => wasm_emit::table_grow(result, table, initial, delta),
                None => wasm_emit::table_size(result, table),
            };
            self.emit_emission(instruction)?;
            self.depth = depth;
        }
        Ok(())
    }

    fn table_fill_or_copy(
        &mut self,
        operator: &Operator<'_>,
        table: u32,
    ) -> Result<(), Diagnostic> {
        let ty = self.table_type(table)?;
        let source = self.copy_source_table(operator, ty)?;
        if self.path == Reachability::Live {
            let length = self.pop()?;
            let input = self.pop()?;
            let output = self.pop()?;
            let depth = self.depth;
            self.depth = length.raw() + 1;
            let table = self.table_binding(table)?;
            let source = match source {
                Some(index) => self.table_binding(index)?,
                None => input,
            };
            let instruction = if matches!(operator, Operator::TableCopy { .. }) {
                wasm_emit::table_copy(table, source, length, output, input)
            } else {
                wasm_emit::table_fill(table, source, length, output)
            };
            self.emit_emission(instruction)?;
            self.depth = depth;
        }
        Ok(())
    }

    /// The source table of a table copy, whose element type must be a subtype of the destination's.
    fn copy_source_table(
        &self,
        operator: &Operator<'_>,
        ty: RefType,
    ) -> Result<Option<u32>, Diagnostic> {
        let Operator::TableCopy { src_table, .. } = *operator else {
            return Ok(None);
        };
        let source_type = self.table_type(src_table)?;
        if !self.signatures.declarations.reference_subtype(
            source_type,
            &self.signatures.declarations,
            ty,
        ) {
            return Err(Diagnostic::unsupported(
                self.name,
                WasmUnsupported::IncompatibleTableCopyTypes,
            ));
        }
        Ok(Some(src_table))
    }
}
