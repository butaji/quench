use super::*;
use super::trace_walk::VisitParts;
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

impl<F: FnMut(GcTraceKind, Value, quench_edge::ShapeId, bool, &mut Vec<Value>), X: ExtrasRead, E: RunRead<HeaderView>>
    ChildVisitor for CellEdges<'_, F, X, E>
{
    fn work(&mut self) -> &mut Vec<Value> {
        self.work
    }

    fn object(&mut self, object: &Object) {
        let mut parts = VisitParts {
            work: &mut *self.work,
            object_roots: &mut *self.object_roots,
            trace_kind: self.trace_kind,
            last_proto: &mut *self.last_proto,
            shape_roots: None,
        };
        Heap::object_children(
            self.owner,
            object,
            self.properties,
            self.extras,
            self.elements,
            &mut parts,
            |_, _| false,
        );
    }

    fn work_and_promises(&mut self) -> (&mut Vec<Value>, &PromiseRareTable) {
        (&mut *self.work, self.promises)
    }
}

/// The child walk of every cell kind: each cell's edges, pushed through `v`. The dispatch names
/// every `Cell` variant, so a new variant fails to compile until its edges are named here.
pub(crate) fn cell_children<V: ChildVisitor>(cell: &Cell, v: &mut V) {
    match cell {
        Cell::ArrayBuffer { object, .. }
        | Cell::WeakMap { object, .. }
        | Cell::WeakSet { object, .. }
        | Cell::WeakRef { object, .. }
        | Cell::Date { object, .. }
        | Cell::TemporalDuration { object, .. }
        | Cell::TemporalPlainDate { object, .. }
        | Cell::TemporalPlainDateTime { object, .. }
        | Cell::TemporalPlainMonthDay { object, .. }
        | Cell::TemporalPlainYearMonth { object, .. }
        | Cell::TemporalZonedDateTime { object, .. }
        | Cell::TemporalInstant { object, .. }
        | Cell::WasmTag { object, .. } => v.object(object),
        Cell::TypedArray { .. }
        | Cell::DataView { .. }
        | Cell::RegExp { .. }
        | Cell::ShadowRealm { .. }
        | Cell::FinalizationRegistry { .. }
        | Cell::Proxy { .. } => object_reference_children(cell, v),
        Cell::Promise(_)
        | Cell::WasmObject { .. }
        | Cell::WasmMemory { .. }
        | Cell::WasmGlobal { .. }
        | Cell::WasmTable { .. } => object_slot_children(cell, v),
        Cell::AwaitState(_)
        | Cell::Coroutine(_)
        | Cell::ArrayFromAsyncState(_)
        | Cell::BindingReference { .. }
        | Cell::PromiseResolvingState { .. }
        | Cell::WasmElements(_)
        | Cell::WasmExtern(_)
        | Cell::AccessorPair { .. }
        | Cell::WasmException { .. }
        | Cell::WasmHostFunction { .. }
        | Cell::BigInt(_)
        | Cell::ExactInt64(_)
        | Cell::Error(_)
        | Cell::WasmBits64(_)
        | Cell::WasmInstance(_)
        | Cell::WasmV128(_) => state_and_value_children(cell, v),
    }
}

/// The edges of a cell with no object of its own: a suspended computation's state, and the values a cell names.
/// Each cell that owns no edge at all is named here too.
fn state_and_value_children<V: ChildVisitor>(cell: &Cell, v: &mut V) {
    match cell {
        Cell::AwaitState(state) => state.extend_roots(v.work()),
        Cell::Coroutine(state) => state.extend_roots(v.work()),
        Cell::ArrayFromAsyncState(state) => {
            let work = v.work();
            work.extend([state.output, state.result, state.this_arg]);
            work.extend(state.iterator);
            work.extend(state.mapper);
            work.extend(state.array_like.map(|(source, _)| source));
        }
        Cell::BindingReference { .. }
        | Cell::PromiseResolvingState { .. }
        | Cell::WasmElements(_)
        | Cell::WasmExtern(_)
        | Cell::AccessorPair { .. }
        | Cell::WasmException { .. }
        | Cell::WasmHostFunction { .. } => value_children(cell, v),
        Cell::BigInt(_)
        | Cell::ExactInt64(_)
        | Cell::Error(_)
        | Cell::WasmBits64(_)
        | Cell::WasmInstance(_)
        | Cell::WasmV128(_) => {}
        _ => unreachable!("cell_children routes only state and value cells here"),
    }
}

/// The edges of a cell that owns an object and points at other values by name.
fn object_reference_children<V: ChildVisitor>(cell: &Cell, v: &mut V) {
    match cell {
        Cell::TypedArray { object, buffer, .. } | Cell::DataView { object, buffer, .. } => { v.object(object); v.work().push(*buffer); }
        Cell::RegExp { object, meta, .. } => { v.object(object); v.work().push(meta.legacy_constructor.constructor()); }
        Cell::ShadowRealm { object, caller_global, realm_global } => { v.object(object); v.work().extend([*caller_global, *realm_global]); }
        Cell::FinalizationRegistry { object, callback, entries } => { v.object(object); v.work().push(*callback); v.work().extend(entries.iter().map(|entry| entry.held)); }
        Cell::Proxy { object, target, handler, .. } => { v.object(object); v.work().extend([*target, *handler]); }
        _ => unreachable!("cell_children routes only object-reference cells here"),
    }
}

/// The edges of a cell that owns an object and a slot: a promise's reactions, a wasm object's
/// exports, a wasm memory, global or table.
fn object_slot_children<V: ChildVisitor>(cell: &Cell, v: &mut V) {
    match cell {
        Cell::Promise(promise) => { v.object(&promise.object); let (work, promises) = v.work_and_promises(); promise.record.append_roots(promises, work); }
        Cell::WasmObject { object, slot } => { v.object(object); if let crate::heap::WasmObjectSlot::Instance { exports } = slot { v.work().push(*exports); } }
        Cell::WasmMemory { header, buffer, .. } => { v.object(&header.object); v.work().push(*buffer); }
        Cell::WasmGlobal { header, bits, ty, .. } => { v.object(&header.object); v.work().extend((WasmStorage::of(*ty) == WasmStorage::Handle).then(|| Value::from_bits(*bits))); }
        Cell::WasmTable { object, elements, .. } => { v.object(object); v.work().extend(elements.iter().copied()); }
        _ => unreachable!("cell_children routes only object-slot cells here"),
    }
}

/// The edges of a cell with no object of its own, beyond the values it names.
fn value_children<V: ChildVisitor>(cell: &Cell, v: &mut V) {
    match cell {
        Cell::BindingReference { environment, .. } => v.work().push(*environment),
        Cell::PromiseResolvingState { promise, .. } => v.work().push(*promise),
        Cell::WasmElements(elements) => v.work().extend(elements.iter().copied()),
        Cell::WasmExtern(value) => v.work().push(*value),
        Cell::AccessorPair { getter, setter } => { v.work().push(*getter); v.work().push(*setter); }
        Cell::WasmException { tag, payload } => { v.work().push(*tag); v.work().extend(payload.iter().copied()); }
        Cell::WasmHostFunction { target, .. } => host_target_children(target, v),
        _ => unreachable!("cell_children routes only value cells here"),
    }
}

/// The edges a wasm host function's target holds.
fn host_target_children<V: ChildVisitor>(target: &crate::heap::WasmHostTarget, v: &mut V) {
    match target {
        crate::heap::WasmHostTarget::Js(target) => v.work().push(*target),
        crate::heap::WasmHostTarget::JsEmscriptenMemcpy(target) => { v.work().push(target.function); v.work().push(target.view_environment); }
        crate::heap::WasmHostTarget::Host(_) => {}
    }
}

impl Heap {
    pub(super) fn children(
        owner: Value,
        cell: &Cell,
        properties: &ValueArena,
        extras: &impl ExtrasRead,
        elements: &impl RunRead<HeaderView>,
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
        helpers: &Slab<Box<IteratorHelper>>,
        generators: &Slab<Box<GeneratorRecord>>,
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

    /// The bytes a cell owns beyond its inline record: its object's extras, and its payload.
    pub(super) fn cell_payload_bytes(
        cell: &Cell,
        extras: &impl ExtrasRead,
        promises: &PromiseRareTable,
    ) -> usize {
        let object_extra_bytes = cell
            .object()
            .map_or(0, |object| object.allocated_extra_bytes(extras));
        object_extra_bytes + owned_payload_bytes(cell, promises)
    }
}

/// The payload bytes of a cell beyond its object's extras: a promise's reactions, a coroutine's frame, a host
/// function's signature, and the stores of raw bytes or values.
fn owned_payload_bytes(cell: &Cell, promises: &PromiseRareTable) -> usize {
    match cell {
        Cell::Promise(promise) => {
            size_of::<PromiseCell>() + promise.record.reaction_heap_bytes(promises)
        }
        Cell::Coroutine(state) => state.payload_bytes(),
        Cell::WasmHostFunction { target, signature } => host_function_bytes(target, signature),
        Cell::ArrayBuffer { .. }
        | Cell::WasmMemory { .. }
        | Cell::RegExp { .. }
        | Cell::TemporalZonedDateTime { .. }
        | Cell::BigInt(_)
        | Cell::Error(_) => byte_store_bytes(cell),
        Cell::WasmElements(_)
        | Cell::WasmTable { .. }
        | Cell::WasmException { .. }
        | Cell::WeakMap { .. }
        | Cell::WeakSet { .. } => value_store_bytes(cell),
        _ => inline_payload_bytes(cell),
    }
}

/// The payload bytes of a cell whose record holds everything it owns: a wasm or temporal record, or a
/// date, reference or proxy cell.
fn inline_payload_bytes(cell: &Cell) -> usize {
    match cell {
        Cell::WasmObject { .. }
        | Cell::ShadowRealm { .. }
        | Cell::ArrayFromAsyncState(_)
        | Cell::AwaitState(_)
        | Cell::Proxy { .. }
        | Cell::Date { .. }
        | Cell::PromiseResolvingState { .. }
        | Cell::BindingReference { .. }
        | Cell::TemporalDuration { .. }
        | Cell::TemporalInstant { .. }
        | Cell::TypedArray { .. }
        | Cell::DataView { .. }
        | Cell::WeakRef { .. }
        | Cell::FinalizationRegistry { .. }
        | Cell::WasmGlobal { .. }
        | Cell::WasmInstance(_)
        | Cell::WasmBits64(_)
        | Cell::WasmV128(_)
        | Cell::WasmExtern(_)
        | Cell::AccessorPair { .. }
        | Cell::ExactInt64(_)
        | Cell::WasmTag { .. } => 0,
        // CalendarId is inline. Only the zone name owns external storage.
        Cell::TemporalPlainDate { .. }
        | Cell::TemporalPlainDateTime { .. }
        | Cell::TemporalPlainMonthDay { .. }
        | Cell::TemporalPlainYearMonth { .. } => 0,
        _ => unreachable!("owned_payload_bytes routes only inline cells here"),
    }
}

/// The heap bytes of a wasm host function: its signature's type lists, and the memcpy target when it has one.
fn host_function_bytes(target: &crate::heap::WasmHostTarget, signature: &crate::WasmSignature) -> usize {
    size_of::<crate::WasmSignature>()
        + (signature.params.capacity() + signature.results.capacity()) * size_of::<crate::WasmType>()
        + if matches!(target, crate::heap::WasmHostTarget::JsEmscriptenMemcpy(_)) {
            size_of::<crate::heap::WasmHostMemcpyTarget>()
        } else {
            0
        }
}

/// The heap bytes of a cell that stores raw bytes or text: its buffer, source, zone name or
/// spilled integer.
fn byte_store_bytes(cell: &Cell) -> usize {
    match cell {
        Cell::ArrayBuffer { bytes, .. } => bytes.capacity(),
        Cell::WasmMemory { bytes, .. } => bytes.capacity(),
        Cell::RegExp { meta, .. } => meta.source.capacity(),
        Cell::TemporalZonedDateTime { instant, .. } => instant.time_zone.capacity(),
        Cell::BigInt(value) => value.spilled_bytes(),
        Cell::Error(value) => value.capacity(),
        _ => unreachable!("cell_payload_bytes routes only byte-storing cells here"),
    }
}

/// The heap bytes of a cell that stores values or entries: its elements, payload or table.
fn value_store_bytes(cell: &Cell) -> usize {
    match cell {
        Cell::WasmElements(elements) => elements.capacity() * size_of::<Value>(),
        Cell::WasmTable { elements, .. } => elements.external_bytes(),
        Cell::WasmException { payload, .. } => payload.capacity() * size_of::<Value>(),
        Cell::WeakMap { entries, .. } => entries.allocated_bytes(),
        Cell::WeakSet { entries, .. } => entries.allocated_bytes(),
        _ => unreachable!("cell_payload_bytes routes only value-storing cells here"),
    }
}
