use crate::heap::EnvironmentRead;
use super::*;
use crate::heap::{TableTarget, WasmTableElements};
use crate::staged::wasm_machine::{ConcreteTableBulk, TableSource};
use crate::staged::wasm_table_bulk as bulk;

/// The index type of a table, from its `table64` flag.
pub(super) fn table_index_type(table64: bool) -> crate::WasmType {
    if table64 {
        crate::WasmType::I64
    } else {
        crate::WasmType::I32
    }
}

/// The trap of a table access outside its elements.
fn out_of_bounds_table() -> JsError {
    JsError::wasm_trap_error(crate::WasmTrap::OutOfBoundsTable)
}

impl Vm {
    pub(super) fn wasm_reference_valid(&self, value: Value, ty: wasmparser::RefType) -> bool {
        if value.is_null() {
            return ty.is_nullable();
        }
        // Externrefs can carry any live host value, including an opaque GC object.
        if ty.heap_type() == wasmparser::HeapType::EXTERN {
            return !value.is_heap() || self.heap.is_live(value);
        }
        if matches!(self.heap.get(value), Some(Cell::WasmExtern(_))) {
            return matches!(
                ty.heap_type(),
                wasmparser::HeapType::Abstract {
                    shared: false,
                    ty: wasmparser::AbstractHeapType::Any
                }
            );
        }
        if let Some(record) = self.heap.wasm_gc(value) {
            return record.declarations().reference_subtype(
                wasmparser::RefType::new(
                    false,
                    wasmparser::HeapType::Exact(wasmparser::UnpackedIndex::Module(record.ty())),
                )
                .unwrap(),
                record.declarations(),
                ty,
            );
        }
        self.wasm_builtin_reference_valid(value, ty)
    }

    /// Whether `value` is a reference of one of the built-in heap types: an i31, an `eq`, an
    /// `any`, an exception or a function.
    fn wasm_builtin_reference_valid(&self, value: Value, ty: wasmparser::RefType) -> bool {
        match ty.heap_type() {
            wasmparser::HeapType::Abstract {
                shared: false,
                ty:
                    wasmparser::AbstractHeapType::I31
                    | wasmparser::AbstractHeapType::Eq
                    | wasmparser::AbstractHeapType::Any,
            } => crate::wasm::i31::bits(value).is_some(),
            wasmparser::HeapType::Abstract {
                shared: false,
                ty: wasmparser::AbstractHeapType::Exn,
            } => matches!(self.heap.get(value), Some(Cell::WasmException { .. })),
            wasmparser::HeapType::FUNC => self.wasm_callable_signature(value).is_some(),
            _ => false,
        }
    }

    fn wasm_table_accepts(&self, table: Value, value: Value) -> bool {
        let Some(Cell::WasmTable {
            element_type,
            declarations,
            ..
        }) = self.heap.get(table)
        else {
            return false;
        };
        declarations
            .callable_value_type(wasmparser::ValType::Ref(*element_type))
            .is_some_and(|ty| {
                self.decode_wasm_value_in(value, ty, Some(declarations))
                    .is_ok()
            })
    }

    pub fn wasm_function_reference(
        &mut self,
        p: &ResidualProgram,
        function: u32,
        env: Value,
    ) -> Result<Value, JsError> {
        let signatures = self
            .programs
            .wasm_signatures(self.active.program)
            .ok_or_else(|| JsError::validation("missing Wasm function facts".into()))?;
        signatures
            .get(function as usize)
            .ok_or_else(|| JsError::validation("Wasm function index out of bounds".into()))?;
        let Some(function) = signatures.defined_index(function) else {
            let Some(crate::heap::EnvironmentRecord { slots, .. }) = self.heap.environment(env)
            else {
                return Err(JsError::validation(
                    "invalid Wasm import environment".into(),
                ));
            };
            let slot = self
                .heap
                .environment_runs
                .len(*slots)
                .checked_sub(signatures.imports().len())
                .and_then(|base| base.checked_add(function as usize))
                .ok_or_else(|| JsError::validation("invalid Wasm function import slot".into()))?;
            return self
                .heap
                .environment_slot(env, slot)
                .ok_or_else(|| JsError::validation("invalid Wasm function import binding".into()));
        };
        let cached = self
            .cached_functions_in_environment(self.active.program, function, env)
            .next();
        match cached {
            Some(value) => Ok(value),
            None => self.closure(p, function, env),
        }
    }

    pub fn wasm_table_index_type(&self, table: Value) -> Result<crate::WasmType, JsError> {
        match self.heap.get(table) {
            Some(Cell::WasmTable { table64, .. }) => Ok(table_index_type(*table64)),
            _ => Err(JsError::validation("invalid Wasm table binding".into())),
        }
    }

    pub fn wasm_table_index(&self, table: Value, value: Value) -> Result<u64, JsError> {
        let ty = self.wasm_table_index_type(table)?;
        self.wasm_index_operand(value, ty)
    }

    #[inline(always)]
    pub fn wasm_index_operand(&self, value: Value, ty: crate::WasmType) -> Result<u64, JsError> {
        match (ty, value.as_int(), value.bits64()) {
            (crate::WasmType::I32, Some(bits), _) => return Ok(u64::from(bits as u32)),
            (crate::WasmType::I64, _, Some(bits)) => return Ok(bits),
            _ => {}
        }
        match self.decode_wasm_value_slow(value, ty, None)? {
            crate::WasmValue::I32(value) => Ok(u64::from(value as u32)),
            crate::WasmValue::I64(value) => Ok(value as u64),
            _ => Err(JsError::validation("invalid Wasm index type".into())),
        }
    }

    pub fn encode_wasm_table_size(
        &mut self,
        table: Value,
        size: Option<u64>,
    ) -> Result<Value, JsError> {
        let ty = self.wasm_table_index_type(table)?;
        Ok(self.encode_wasm_index_size(ty, size))
    }

    pub fn wasm_table_elements(&self, table: Value) -> Result<&[Value], JsError> {
        match self.heap.get(table) {
            Some(Cell::WasmTable { elements, .. }) => Ok(elements),
            _ => Err(JsError::validation("invalid Wasm table binding".into())),
        }
    }

    pub fn wasm_table_get(&self, table: Value, index: u64) -> Result<Value, JsError> {
        self.wasm_table_elements(table)?
            .get(usize::try_from(index).map_err(|_| out_of_bounds_table())?)
            .copied()
            .ok_or_else(out_of_bounds_table)
    }

    /// The elements of `table` for a write, and its index limit (`WasmTableBulk`'s `index_limit`).
    fn table_cell_mut(&mut self, table: Value) -> Result<(&mut WasmTableElements, u64), JsError> {
        match self.heap.get_mut(table) {
            Some(Cell::WasmTable {
                elements, table64, ..
            }) => Ok((elements, crate::wasm::table::table_index_limit(*table64))),
            _ => Err(JsError::validation("invalid Wasm table binding".into())),
        }
    }

    /// The elements of `table` for a write, the elements of `source` (another table) for a read, and
    /// the index limit of `table`.
    fn table_pair_mut(
        &mut self,
        table: Value,
        source: Value,
    ) -> Result<(&mut WasmTableElements, &WasmTableElements, u64), JsError> {
        match self.heap.get_mut_and_ref(table, source) {
            Some((
                Cell::WasmTable {
                    elements, table64, ..
                },
                Cell::WasmTable { elements: read, .. },
            )) => Ok((
                elements,
                read,
                crate::wasm::table::table_index_limit(*table64),
            )),
            _ => Err(JsError::validation("invalid Wasm table binding".into())),
        }
    }

    /// The values of element segment `source` (none where it is dropped) and the row each presents.
    fn element_segment_rows(
        &self,
        source: Value,
    ) -> Result<(Vec<Value>, Vec<TableTarget>), JsError> {
        let values = if source == Value::UNDEFINED {
            Vec::new()
        } else {
            match self.heap.get(source) {
                Some(Cell::WasmElements(values)) => values.clone(),
                _ => return Err(JsError::validation("invalid Wasm element binding".into())),
            }
        };
        let rows = values
            .iter()
            .map(|value| self.wasm_element_target(*value))
            .collect();
        Ok((values, rows))
    }

    /// Checks that the elements of `source` may be copied into `destination` (their reference types
    /// are compatible).
    fn check_table_copy(&self, destination: Value, source: Value) -> Result<(), JsError> {
        let facts = |table| match self.heap.get(table) {
            Some(Cell::WasmTable {
                element_type,
                declarations,
                ..
            }) => Ok((*element_type, declarations)),
            _ => Err(JsError::validation("invalid Wasm table binding".into())),
        };
        let (source_type, source_owner) = facts(source)?;
        let (target_type, target_owner) = facts(destination)?;
        if !source_owner.reference_subtype(source_type, target_owner, target_type) {
            return Err(JsError::validation(
                "incompatible Wasm table copy types".into(),
            ));
        }
        Ok(())
    }

    /// `table.fill`: the `length` elements from `index` take `value`.
    pub fn wasm_table_fill(
        &mut self,
        table: Value,
        index: u64,
        value: Value,
        length: u64,
    ) -> Result<(), JsError> {
        if !self.wasm_table_accepts(table, value) {
            return Err(JsError::validation("invalid Wasm table reference".into()));
        }
        let row = self.wasm_element_target(value);
        let (elements, index_limit) = self.table_cell_mut(table)?;
        let mut stage = ConcreteTableBulk {
            table: elements,
            source: TableSource::Own,
            index_limit,
        };
        bulk::fill(&mut stage, index, value.to_bits(), row, length)
            .map_err(JsError::wasm_trap_error)
    }

    /// `table.grow`: the size before the growth, or `None` where the table cannot grow by `delta`.
    pub fn wasm_table_grow(
        &mut self,
        table: Value,
        initial: Value,
        delta: u64,
    ) -> Result<Option<u64>, JsError> {
        if !self.wasm_table_accepts(table, initial) {
            return Err(JsError::validation("invalid Wasm table reference".into()));
        }
        let row = self.wasm_element_target(initial);
        let (elements, index_limit) = self.table_cell_mut(table)?;
        let before = elements.external_bytes();
        let mut stage = ConcreteTableBulk {
            table: elements,
            source: TableSource::Own,
            index_limit,
        };
        let size = bulk::grow(&mut stage, delta, initial.to_bits(), row);
        let after = stage.table.external_bytes();
        self.heap.adjust_external_bytes(before, after);
        Ok((size as i64 != bulk::GROW_REFUSED).then_some(size))
    }

    /// `table.init`: `length` elements of element segment `source`, from `input`, are written to
    /// `table` from `output`.
    pub fn wasm_table_init(
        &mut self,
        table: Value,
        source: Value,
        output: u64,
        input: u64,
        length: u64,
    ) -> Result<(), JsError> {
        let (values, rows) = self.element_segment_rows(source)?;
        let (elements, index_limit) = self.table_cell_mut(table)?;
        let mut stage = ConcreteTableBulk {
            table: elements,
            source: TableSource::Segment {
                values: &values,
                rows: &rows,
            },
            index_limit,
        };
        bulk::init(&mut stage, output, input, length).map_err(JsError::wasm_trap_error)
    }

    /// `table.copy`: `length` elements of `source` from `input` are written to `destination` from
    /// `output`; within one table the copy is an overlapping move.
    pub fn wasm_table_copy(
        &mut self,
        destination: Value,
        source: Value,
        output: u64,
        input: u64,
        length: u64,
    ) -> Result<(), JsError> {
        self.check_table_copy(destination, source)?;
        if destination == source {
            let (elements, index_limit) = self.table_cell_mut(destination)?;
            let mut stage = ConcreteTableBulk {
                table: elements,
                source: TableSource::Own,
                index_limit,
            };
            bulk::copy(&mut stage, output, input, length).map_err(JsError::wasm_trap_error)
        } else {
            let (elements, read, index_limit) = self.table_pair_mut(destination, source)?;
            let mut stage = ConcreteTableBulk {
                table: elements,
                source: TableSource::Table(read),
                index_limit,
            };
            bulk::copy(&mut stage, output, input, length).map_err(JsError::wasm_trap_error)
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod reference_boundary_tests;

#[cfg(test)]
mod element_owner_tests;
