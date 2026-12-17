//! Discharge a private funcref table only when every use is a proven direct call.
//! Keep the proof with the immutable bytes so lifetime refinement reads the same calls.
use super::*;
use inline::SourceTable;

#[derive(Default)]
pub(super) struct PrivateCalls(Vec<(usize, u32)>);

impl WasmLazyCode {
    /// The validated module has no function imports, so function indices name bodies.
    pub fn with_private_calls(
        mut self,
        tables: &[WasmTable],
        elements: &[WasmElement],
        exports: &[WasmExport],
    ) -> Option<Self> {
        if tables.is_empty() && elements.is_empty() {
            return Some(self);
        }
        let [table] = tables else { return None };
        if table.ty.table64
            || table.ty.shared
            || table.ty.element_type != wasmparser::RefType::FUNCREF
            || !matches!(
                table.initializer,
                WasmTableInitializer::Reference(WasmReferenceInitializer::Null)
            )
            || exports
                .iter()
                .any(|e| e.kind == wasmparser::ExternalKind::Table)
        {
            return None;
        }

        // Sparse segments in declaration order. Check even unused segments because
        // an out-of-bounds initializer traps before any function executes.
        let mut segments = Vec::new();
        for element in elements {
            let WasmElementMode::Active { table: 0, offset } = &element.mode else {
                return None;
            };
            let WasmElementItems::Functions(items) = &element.items else {
                return None;
            };
            let start = offset.known_offset()?;
            if u64::from(start).checked_add(items.len() as u64)? > table.ty.initial {
                return None;
            }
            segments.push((start, items));
        }

        let mut calls = PrivateCalls::default();
        for index in 0..(&self).count() {
            let mut previous = None;
            for pair in (&self).operators(index).ok()?.into_iter_with_offsets() {
                let (op, position) = pair.ok()?;
                previous = match op {
                    Operator::I32Const { value } => Some((position, value as u32)),
                    Operator::CallIndirect {
                        type_index,
                        table_index: 0,
                    } => {
                        let (site, slot) = previous?;
                        let target = *segments.iter().rev().find_map(|(start, items)| {
                            items.get(slot.checked_sub(*start)? as usize)
                        })?;
                        if self.bodies.get(target as usize)?.ty != type_index {
                            return None;
                        }
                        calls.0.push((site, target));
                        None
                    }
                    Operator::CallIndirect { .. }
                    | Operator::ReturnCallIndirect { .. }
                    | Operator::TableGet { .. }
                    | Operator::TableSet { .. }
                    | Operator::TableFill { .. }
                    | Operator::TableCopy { .. }
                    | Operator::TableInit { .. }
                    | Operator::ElemDrop { .. }
                    | Operator::TableGrow { .. }
                    | Operator::TableSize { .. }
                    | Operator::TableAtomicGet { .. }
                    | Operator::TableAtomicSet { .. }
                    | Operator::TableAtomicRmwXchg { .. }
                    | Operator::TableAtomicRmwCmpxchg { .. } => return None,
                    _ => None,
                };
            }
        }
        self.calls = calls;
        Some(self)
    }

    // Each pass clones a reader and a slice cursor, never a decoded body.
    pub(in crate::wasm) fn direct_sources<'a>(
        &'a self,
    ) -> Result<Option<Vec<inline::Source<impl inline::Operators<'a> + 'a>>>, Diagnostic> {
        if self.calls.0.is_empty() {
            return Ok(None);
        }
        let mut sources = Vec::with_capacity(self.count());
        for index in 0..self.count() {
            let mut reader = self.operators(index)?;
            let sites = &self.calls.0;
            let mut pending =
                &sites[sites.partition_point(|&(at, _)| at < reader.original_position())..];
            let operators = std::iter::from_fn(move || {
                if reader.eof() {
                    return None;
                }
                let site = reader.original_position();
                let op = reader.read();
                if let Some((&(at, function_index), rest)) = pending.split_first() {
                    if at == site {
                        // The proof covers both adjacent operators in these same bytes.
                        pending = rest;
                        return Some(
                            op.and_then(|_| reader.read())
                                .map(|_| Operator::Call { function_index }),
                        );
                    }
                }
                Some(op)
            });
            sources.push(inline::Source {
                locals: self.locals(index)?,
                operators,
            });
        }
        Ok(Some(sources))
    }
}
