use super::box_slab::BoxSlab;
use super::*;
use crate::vm::activation::GeneratorRecord;

/// What a cell's child walk writes to: the work list, the object walk of a cell's object, and the
/// promise table its reactions name. The trace and every other walk over a cell implement it.
pub(crate) trait ChildVisitor {
    fn work(&mut self) -> &mut Vec<Value>;
    /// The edges of an object the cell owns (`Heap::object_children` in the trace).
    fn object(&mut self, object: &Object);
    fn work_and_promises(&mut self) -> (&mut Vec<Value>, &PromiseRareTable);
}

/// The edges one cell contributes to a trace walk: its object's edges go through
/// `Heap::object_children`, every other edge onto the work list.
struct CellEdges<'a, F, X, E> {
    owner: Value,
    properties: &'a ValueArena,
    extras: &'a X,
    elements: &'a E,
    promises: &'a PromiseRareTable,
    work: &'a mut Vec<Value>,
    object_roots: &'a mut F,
    trace_kind: GcTraceKind,
    last_proto: &'a mut PushedProtos,
}

impl<F: FnMut(GcTraceKind, Value, quench_edge::ShapeId, bool, &mut Vec<Value>), X: ExtrasRead, E: ElementRead>
    ChildVisitor for CellEdges<'_, F, X, E>
{
    fn work(&mut self) -> &mut Vec<Value> {
        self.work
    }

    fn object(&mut self, object: &Object) {
        Heap::object_children(
            self.owner,
            object,
            self.properties,
            self.extras,
            self.elements,
            self.work,
            self.object_roots,
            self.trace_kind,
            self.last_proto,
        );
    }

    fn work_and_promises(&mut self) -> (&mut Vec<Value>, &PromiseRareTable) {
        (&mut *self.work, self.promises)
    }
}

/// The child walk of every cell kind: each cell's edges, pushed through `v`. Exhaustive over
/// `Cell`, so a new variant fails to compile until its edges are named here.
#[rustfmt::skip]
pub(crate) fn cell_children<V: ChildVisitor>(cell: &Cell, v: &mut V) {
    match cell {
        Cell::ArrayBuffer { object, .. } | Cell::WeakMap { object, .. } | Cell::WeakSet { object, .. } | Cell::WeakRef { object, .. } | Cell::Date { object, .. } | Cell::TemporalDuration { object, .. } | Cell::TemporalPlainDate { object, .. } | Cell::TemporalPlainDateTime { object, .. } | Cell::TemporalPlainMonthDay { object, .. } | Cell::TemporalPlainYearMonth { object, .. } | Cell::TemporalZonedDateTime { object, .. } | Cell::TemporalInstant { object, .. } | Cell::WasmTag { object, .. } => v.object(object),
        Cell::TypedArray { object, buffer, .. } | Cell::DataView { object, buffer, .. } => { v.object(object); v.work().push(*buffer); }
        Cell::RegExp { object, meta, .. } => { v.object(object); v.work().push(meta.legacy_constructor.constructor()); }
        Cell::ShadowRealm { object, caller_global, realm_global } => { v.object(object); v.work().extend([*caller_global, *realm_global]); }
        Cell::FinalizationRegistry { object, callback, entries } => { v.object(object); v.work().push(*callback); v.work().extend(entries.iter().map(|entry| entry.held)); }
        Cell::Proxy { object, target, handler, .. } => { v.object(object); v.work().extend([*target, *handler]); }
        Cell::Promise(promise) => { v.object(&promise.object); let (work, promises) = v.work_and_promises(); promise.record.append_roots(promises, work); }
        Cell::WasmObject { object, slot } => { v.object(object); if let crate::heap::WasmObjectSlot::Instance { exports } = slot { v.work().push(*exports); } }
        Cell::WasmMemory { header, buffer, .. } => { v.object(&header.object); v.work().push(*buffer); }
        Cell::WasmGlobal { header, bits, ty, .. } => { v.object(&header.object); v.work().extend((WasmStorage::of(*ty) == WasmStorage::Handle).then(|| Value::from_bits(*bits))); }
        Cell::WasmTable { object, elements, .. } => { v.object(object); v.work().extend(elements.iter().copied()); }
        Cell::AwaitState(state) => state.extend_roots(v.work()),
        Cell::Coroutine(state) => state.extend_roots(v.work()),
        Cell::ArrayFromAsyncState(state) => { let work = v.work(); work.extend([state.output, state.result, state.this_arg]); work.extend(state.iterator); work.extend(state.mapper); work.extend(state.array_like.map(|(source, _)| source)); }
        Cell::BindingReference { environment, .. } => v.work().push(*environment),
        Cell::PromiseResolvingState { promise, .. } => v.work().push(*promise),
        Cell::WasmElements(elements) => v.work().extend(elements.iter().copied()),
        Cell::WasmExtern(value) => v.work().push(*value),
        Cell::AccessorPair { getter, setter } => { v.work().push(*getter); v.work().push(*setter); }
        Cell::WasmException { tag, payload } => { v.work().push(*tag); v.work().extend(payload.iter().copied()); }
        Cell::WasmHostFunction { target: crate::heap::WasmHostTarget::Js(target), .. } => v.work().push(*target),
        Cell::WasmHostFunction { target: crate::heap::WasmHostTarget::JsEmscriptenMemcpy(target), .. } => { v.work().push(target.function); v.work().push(target.view_environment); }
        Cell::WasmHostFunction { target: crate::heap::WasmHostTarget::Host(_), .. } => {}
        Cell::BigInt(_) | Cell::ExactInt64(_) | Cell::Error(_) | Cell::WasmBits64(_) | Cell::WasmInstance(_) | Cell::WasmV128(_) => {}
    }
}

impl Heap {
    pub(super) fn children(
        owner: Value,
        cell: &Cell,
        properties: &ValueArena,
        extras: &impl ExtrasRead,
        elements: &impl ElementRead,
        promises: &PromiseRareTable,
        work: &mut Vec<Value>,
        object_roots: &mut impl FnMut(GcTraceKind, Value, quench_edge::ShapeId, bool, &mut Vec<Value>),
        trace_kind: GcTraceKind,
        last_proto: &mut PushedProtos,
    ) {
        let mut edges = CellEdges {
            owner,
            properties,
            extras,
            elements,
            promises,
            work,
            object_roots,
            trace_kind,
            last_proto,
        };
        cell_children(cell, &mut edges);
    }

    /// An iterator's edges besides its object: its source, cached next method, helper
    /// state and suspended generator.
    pub(super) fn iterator_edges(
        iterator: &IteratorRecord,
        helpers: &BoxSlab<IteratorHelper>,
        generators: &BoxSlab<GeneratorRecord>,
        work: &mut Vec<Value>,
    ) {
        let ext = &iterator.ext;
        work.push(iterator.source);
        work.extend(ext.next_method());
        if let Some(helper) = helpers.get(ext.helper) {
            Self::iterator_helper_edges(helper, work);
        }
        if let Some(record) = generators.get(ext.generator) {
            record.extend_roots(work);
        }
    }

    fn iterator_helper_edges(helper: &IteratorHelper, work: &mut Vec<Value>) {
        match helper {
            IteratorHelper::Map { callback, .. }
            | IteratorHelper::Filter { callback, .. }
            | IteratorHelper::FlatMap { callback, .. } => work.push(*callback),
            IteratorHelper::RegExpStringMatchAll { input, .. } => work.push(*input),
            IteratorHelper::Take { .. } | IteratorHelper::Drop { .. } => {}
            IteratorHelper::Concat {
                items,
                methods,
                opened,
                active,
                ..
            } => {
                work.extend(items.iter().copied());
                work.extend(methods.iter().copied());
                work.extend(opened.iter().flatten().copied());
                work.extend(*active);
            }
            IteratorHelper::Zip {
                iterators,
                padding,
                keys,
                ..
            } => {
                work.extend(iterators.iter().copied());
                work.extend(padding.iter().copied());
                work.extend(keys.iter().flatten().copied());
            }
        }
        if let IteratorHelper::FlatMap {
            inner: Some(inner), ..
        } = helper
        {
            work.push(*inner);
        }
    }

    /// The kind each cell is counted as, exhaustive over `Cell`.
    #[rustfmt::skip]
    pub(super) fn cell_kind(cell: &Cell) -> CellKind {
        match cell {
            Cell::WasmObject { .. } | Cell::ArrayBuffer { .. } | Cell::TypedArray { .. } | Cell::DataView { .. } | Cell::ShadowRealm { .. } | Cell::Proxy { .. } | Cell::PromiseResolvingState { .. } | Cell::Promise(_) => CellKind::Object,
            Cell::WeakMap { .. } => CellKind::WeakMap,
            Cell::WeakSet { .. } => CellKind::WeakSet,
            Cell::WeakRef { .. } | Cell::FinalizationRegistry { .. } => CellKind::WeakRef,
            Cell::BindingReference { .. } => CellKind::Environment,
            Cell::BigInt(_) => CellKind::BigInt,
            Cell::WasmElements(_) | Cell::WasmInstance(_) => CellKind::WasmElements,
            Cell::WasmGlobal { .. } => CellKind::WasmGlobal,
            Cell::WasmMemory { .. } => CellKind::WasmMemory,
            Cell::ExactInt64(_) => CellKind::ExactInt64,
            Cell::WasmTable { .. } => CellKind::WasmTable,
            Cell::WasmBits64(_) => CellKind::WasmBits64,
            Cell::WasmV128(_) => CellKind::WasmV128,
            Cell::WasmExtern(_) => CellKind::WasmExtern,
            Cell::AccessorPair { .. } => CellKind::Function,
            Cell::WasmTag { .. } => CellKind::WasmTag,
            Cell::WasmException { .. } => CellKind::WasmException,
            Cell::WasmHostFunction { .. } => CellKind::WasmHostFunction,
            Cell::Date { .. } => CellKind::Date,
            Cell::Error(_) => CellKind::Error,
            Cell::RegExp { .. } => CellKind::RegExp,
            Cell::ArrayFromAsyncState(_) => CellKind::ArrayFromAsync,
            Cell::AwaitState(_) => CellKind::AwaitState,
            Cell::Coroutine(_) => CellKind::Coroutine,
            Cell::TemporalDuration { .. } => CellKind::TemporalDuration,
            Cell::TemporalPlainDate { .. } => CellKind::TemporalPlainDate,
            Cell::TemporalPlainDateTime { .. } => CellKind::TemporalPlainDateTime,
            Cell::TemporalPlainMonthDay { .. } => CellKind::TemporalPlainMonthDay,
            Cell::TemporalPlainYearMonth { .. } => CellKind::TemporalPlainYearMonth,
            Cell::TemporalZonedDateTime { .. } => CellKind::TemporalZonedDateTime,
            Cell::TemporalInstant { .. } => CellKind::TemporalInstant,
        }
    }

    /// The bytes a cell owns beyond its inline record: its object's extras, and its payload.
    #[rustfmt::skip]
    pub(super) fn cell_payload_bytes(
        cell: &Cell,
        extras: &impl ExtrasRead,
        promises: &PromiseRareTable,
    ) -> usize {
        let object_extra_bytes = cell
            .object()
            .map_or(0, |object| object.allocated_extra_bytes(extras));
        object_extra_bytes + match cell {
            Cell::WasmObject { .. } | Cell::ShadowRealm { .. } | Cell::ArrayFromAsyncState(_) | Cell::AwaitState(_) | Cell::Proxy { .. } | Cell::Date { .. } | Cell::PromiseResolvingState { .. } | Cell::BindingReference { .. } | Cell::TemporalDuration { .. } | Cell::TemporalInstant { .. } | Cell::TypedArray { .. } | Cell::DataView { .. } | Cell::WeakRef { .. } | Cell::FinalizationRegistry { .. } | Cell::WasmGlobal { .. } | Cell::WasmInstance(_) | Cell::WasmBits64(_) | Cell::WasmV128(_) | Cell::WasmExtern(_) | Cell::AccessorPair { .. } | Cell::ExactInt64(_) | Cell::WasmTag { .. } => 0,
            Cell::Promise(promise) => size_of::<PromiseCell>() + promise.record.reaction_heap_bytes(promises),
            Cell::Coroutine(state) => state.payload_bytes(),
            Cell::WasmException { payload, .. } => payload.capacity() * size_of::<Value>(),
            Cell::WasmHostFunction { target, signature } => size_of::<crate::WasmSignature>() + (signature.params.capacity() + signature.results.capacity()) * size_of::<crate::WasmType>() + if matches!(target, crate::heap::WasmHostTarget::JsEmscriptenMemcpy(_)) { size_of::<crate::heap::WasmHostMemcpyTarget>() } else { 0 },
            Cell::WasmElements(elements) => elements.capacity() * size_of::<Value>(),
            Cell::WasmTable { elements, .. } => elements.external_bytes(),
            // CalendarId is inline. Only the zone name owns external storage.
            Cell::TemporalPlainDate { .. } | Cell::TemporalPlainDateTime { .. }
            | Cell::TemporalPlainMonthDay { .. } | Cell::TemporalPlainYearMonth { .. } => 0,
            Cell::TemporalZonedDateTime { instant, .. } => instant.time_zone.capacity(),
            Cell::RegExp { meta, .. } => meta.source.capacity(),
            Cell::ArrayBuffer { bytes, .. } => bytes.capacity(),
            Cell::WasmMemory { bytes, .. } => bytes.capacity(),
            Cell::WeakMap { entries, .. } => entries.allocated_bytes(),
            Cell::WeakSet { entries, .. } => entries.allocated_bytes(),
            Cell::BigInt(value) => value.spilled_bytes(),
            Cell::Error(value) => value.capacity(),
        }
    }
}
