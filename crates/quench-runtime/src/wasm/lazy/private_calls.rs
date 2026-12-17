//! Discharge a private funcref table only when every use is a proven direct call.
//! Keep the proof with the immutable bytes so lifetime refinement reads the same calls.
use super::*;
use inline::SourceTable;
use std::borrow::Cow;

enum Key {
    Literal(u32),
    Parameter(u32),
}

type Sites = Vec<(usize, u32)>;

#[derive(Default)]
pub(super) enum PrivateCalls {
    #[default]
    None,
    Direct(Sites),
    // Reusable instances can enter a helper by index, bypassing its callers.
    // Preserve the declarations until a single entry owns the activation.
    Deferred(Box<(WasmTable, Vec<WasmElement>)>),
}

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

        let segments = segments(elements)?;
        // Even unused initializers trap when they exceed the initial table.
        for &(start, items) in &segments {
            if u64::from(start).checked_add(items.len() as u64)? > table.ty.initial {
                return None;
            }
        }
        let mut deferred = false;
        self.calls = match self.resolve_calls(&segments, |_, _| {
            deferred = true;
            None
        }) {
            Some(sites) => PrivateCalls::Direct(sites),
            None if deferred => {
                PrivateCalls::Deferred(Box::new((table.clone(), elements.to_vec())))
            }
            None => return None,
        };
        Some(self)
    }

    fn resolve_calls(
        &self,
        segments: &[(u32, &[u32])],
        mut parameter: impl FnMut(usize, u32) -> Option<u32>,
    ) -> Option<Sites> {
        let mut calls = Vec::new();
        for index in 0..self.count() {
            let mut previous = None;
            for pair in (&self).operators(index).ok()?.into_iter_with_offsets() {
                let (op, position) = pair.ok()?;
                previous = match op {
                    Operator::I32Const { value } => Some((position, Key::Literal(value as u32))),
                    Operator::LocalGet { local_index } => {
                        Some((position, Key::Parameter(local_index)))
                    }
                    Operator::CallIndirect {
                        type_index,
                        table_index: 0,
                    } => {
                        let (site, key) = previous?;
                        let slot = match key {
                            Key::Literal(slot) => slot,
                            Key::Parameter(local) => parameter(index, local)?,
                        };
                        let target = *segments.iter().rev().find_map(|(start, items)| {
                            items.get(slot.checked_sub(*start)? as usize)
                        })?;
                        if self.bodies.get(target as usize)?.ty != type_index {
                            return None;
                        }
                        calls.push((site, target));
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
        Some(calls)
    }

    pub(in crate::wasm) fn private_table(&self) -> Option<(&WasmTable, &[WasmElement])> {
        let PrivateCalls::Deferred(table) = &self.calls else {
            return None;
        };
        Some((&table.0, &table.1))
    }

    pub(in crate::wasm) fn call_sites(
        &self,
        types: &WasmTypes,
        isolated: Option<usize>,
    ) -> Option<Cow<'_, [(usize, u32)]>> {
        match &self.calls {
            PrivateCalls::None => Some(Cow::Borrowed(&[])),
            PrivateCalls::Direct(sites) => Some(Cow::Borrowed(sites)),
            PrivateCalls::Deferred(_) if isolated.is_none() => Some(Cow::Borrowed(&[])),
            PrivateCalls::Deferred(_) => {
                let (_, elements) = self.private_table()?;
                let segments = segments(elements)?;
                let sites = self.resolve_calls(&segments, |index, local| {
                    if index == isolated?
                        || segments
                            .iter()
                            .any(|(_, items)| items.contains(&(index as u32)))
                    {
                        return None;
                    }
                    self.constant_argument(types, index, local)
                })?;
                Some(Cow::Owned(sites))
            }
        }
    }

    /// Join the direct callers of a private function. Only the uninterrupted
    /// stack suffix is known. A control edge or unknown operation discards it.
    fn constant_argument(&self, types: &WasmTypes, target: usize, local: u32) -> Option<u32> {
        let ty = self.bodies.get(target)?.ty;
        let params = types.function("wasm", ty as usize).ok()?.params();
        let depth = params
            .len()
            .checked_sub(local as usize)
            .filter(|&n| n != 0)?;
        let mut known = None;
        let mut stack = Vec::new();
        for index in 0..self.count() {
            stack.clear();
            for op in self.operators(index).ok()? {
                match op.ok()? {
                    Operator::LocalSet { local_index } | Operator::LocalTee { local_index }
                        if index == target && local_index == local =>
                    {
                        return None;
                    }
                    Operator::RefFunc { function_index } if function_index as usize == target => {
                        return None;
                    }
                    Operator::I32Const { value } => stack.push(Some(value as u32)),
                    Operator::LocalGet { .. } => stack.push(None),
                    Operator::Select => {
                        stack.truncate(stack.len().saturating_sub(3));
                        stack.push(None);
                    }
                    Operator::Call { function_index } | Operator::ReturnCall { function_index }
                        if function_index as usize == target =>
                    {
                        let key = stack[stack.len().checked_sub(depth)?]?;
                        if known.replace(key).is_some_and(|old| old != key) {
                            return None;
                        }
                        stack.clear();
                    }
                    _ => stack.clear(),
                }
            }
        }
        known
    }

    // Each pass clones a reader and a slice cursor, never a decoded body.
    pub(in crate::wasm) fn direct_sources<'a>(
        &'a self,
        sites: &'a [(usize, u32)],
    ) -> Result<Option<Vec<inline::Source<impl inline::Operators<'a> + 'a>>>, Diagnostic> {
        if sites.is_empty() {
            return Ok(None);
        }
        let mut sources = Vec::with_capacity(self.count());
        for index in 0..self.count() {
            let mut reader = self.operators(index)?;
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

fn segments(elements: &[WasmElement]) -> Option<Vec<(u32, &[u32])>> {
    elements
        .iter()
        .map(|element| {
            let WasmElementMode::Active { table: 0, offset } = &element.mode else {
                return None;
            };
            let WasmElementItems::Functions(items) = &element.items else {
                return None;
            };
            Some((offset.known_offset()?, items.as_ref()))
        })
        .collect()
}
