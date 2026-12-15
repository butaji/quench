//! The serial mark's visit of each value kind: the inline kinds in mark_value, the rarer ones in mark_rare_value.

use super::*;

impl Heap {
    /// Marks `value` when it is a heap value not marked yet, pushing the values it keeps
    /// alive onto `work`: the serial mark's visit of one value. Objects, arrays, functions and
    /// strings are visited here; the rarer kinds are visited by `mark_rare_value`.
    #[inline]
    pub(super) fn mark_value<R>(&mut self, value: Value, ctx: &mut MarkCtx<'_, '_, R>)
    where
        R: FnMut(GcTraceKind, Value, quench_edge::ShapeId, bool, &mut Vec<Value>),
    {
        let Some(reference) = value.heap_reference() else {
            return;
        };
        match reference {
            HeapReference::ObjectRecord(_)
            | HeapReference::ArrayRecord(_)
            | HeapReference::FunctionRecord(_)
            | HeapReference::StringRecord(_) => {
                trace_walk::trace_kind(self, value, reference, ctx)
            }
            HeapReference::SymbolRecord(_)
            | HeapReference::V128Record(_)
            | HeapReference::LegacySlot(_)
            | HeapReference::IteratorRecord(_)
            | HeapReference::CollectionRecord(_)
            | HeapReference::PromiseRecord(_)
            | HeapReference::AwaitRecord(_)
            | HeapReference::EnvironmentRecord(_)
            | HeapReference::WasmGcRecord(_) => self.mark_rare_value(value, reference, ctx),
        }
    }

    /// Marks a value of a kind `mark_value` does not visit inline (iterators, collections,
    /// vectors, environments, Wasm GC objects, symbols, awaits, promises and legacy cells),
    /// with the same visit. Out of line, so the common visit stays small.
    #[inline(never)]
    pub(super) fn mark_rare_value<R>(
        &mut self,
        value: Value,
        reference: HeapReference,
        ctx: &mut MarkCtx<'_, '_, R>,
    ) where
        R: FnMut(GcTraceKind, Value, quench_edge::ShapeId, bool, &mut Vec<Value>),
    {
        match reference {
            HeapReference::IteratorRecord(_)
            | HeapReference::V128Record(_)
            | HeapReference::SymbolRecord(_)
            | HeapReference::CollectionRecord(_)
            | HeapReference::PromiseRecord(_)
            | HeapReference::AwaitRecord(_)
            | HeapReference::EnvironmentRecord(_)
            | HeapReference::WasmGcRecord(_)
            | HeapReference::LegacySlot(_) => trace_walk::trace_kind(self, value, reference, ctx),
            HeapReference::ObjectRecord(_)
            | HeapReference::ArrayRecord(_)
            | HeapReference::FunctionRecord(_)
            | HeapReference::StringRecord(_) => {
                unreachable!("mark_value visits objects, arrays, functions and strings inline")
            }
        }
    }
}
