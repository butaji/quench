use super::*;
use super::box_slab::BoxSlab;
use crate::vm::activation::GeneratorRecord;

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

impl<F: FnMut(GcTraceKind, Value, u32, bool, &mut Vec<Value>), X: ExtrasRead, E: ElementRead>
    CellEdges<'_, F, X, E>
{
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

    /// Cells whose object and edges are both traced, in the order the walk pushes them.
    fn object_with_edges(&mut self, cell: &Cell) {
        match cell {
            Cell::RegExp {
                object: value,
                meta,
                ..
            } => {
                self.object(value);
                self.work.push(meta.legacy_constructor.constructor());
            }
            Cell::DataView {
                object: value,
                buffer,
                ..
            } => {
                self.object(value);
                self.work.push(*buffer);
            }
            Cell::ShadowRealm {
                object: value,
                caller_global,
                realm_global,
            } => {
                self.object(value);
                self.work.extend([*caller_global, *realm_global]);
            }
            Cell::FinalizationRegistry {
                object: value,
                callback,
                entries,
            } => {
                self.object(value);
                self.work.push(*callback);
                self.work.extend(entries.iter().map(|entry| entry.held));
            }
            _ => self.object_with_handles(cell),
        }
    }

    /// Objects whose slots name other values: a proxy's target and handler, a promise's
    /// record, a Wasm object's exports and handles.
    fn object_with_handles(&mut self, cell: &Cell) {
        match cell {
            Cell::Proxy {
                object: value,
                target,
                handler,
                ..
            } => {
                self.object(value);
                self.work.extend([*target, *handler]);
            }
            Cell::Promise(promise) => {
                self.object(&promise.object);
                promise.record.append_roots(self.promises, self.work);
            }
            _ => self.wasm_object_edges(cell),
        }
    }

    /// A Wasm object, memory or global: its object, and the handles its slot names.
    fn wasm_object_edges(&mut self, cell: &Cell) {
        match cell {
            Cell::WasmObject {
                object: value,
                slot,
            } => {
                self.object(value);
                if let crate::heap::WasmObjectSlot::Instance { exports } = slot {
                    self.work.push(*exports);
                }
            }
            Cell::WasmMemory { header, buffer, .. } => {
                self.object(&header.object);
                self.work.push(*buffer);
            }
            Cell::WasmGlobal {
                header, bits, ty, ..
            } => {
                self.object(&header.object);
                self.work.extend(
                    (WasmStorage::of(*ty) == WasmStorage::Handle).then(|| Value::from_bits(*bits)),
                );
            }
            _ => self.other_edges(cell),
        }
    }

    /// Cells whose edges are values and nested records, with no object of their own.
    fn other_edges(&mut self, cell: &Cell) {
        match cell {
            Cell::WasmTable {
                object: value,
                elements,
                ..
            } => {
                self.object(value);
                self.work.extend(elements.iter().copied());
            }
            Cell::AwaitState(state) => state.extend_roots(self.work),
            Cell::ArrayFromAsyncState(state) => {
                self.work
                    .extend([state.output, state.result, state.this_arg]);
                self.work.extend(state.iterator);
                self.work.extend(state.mapper);
                self.work.extend(state.array_like.map(|(source, _)| source));
            }
            Cell::BindingReference { environment, .. } => self.work.push(*environment),
            Cell::WasmElements(elements) => self.work.extend(elements.iter().copied()),
            Cell::WasmExtern(value) => self.work.push(*value),
            Cell::AccessorPair { getter, setter } => {
                self.work.push(*getter);
                self.work.push(*setter);
            }
            Cell::WasmException { tag, payload } => {
                self.work.push(*tag);
                self.work.extend(payload.iter().copied());
            }
            Cell::PromiseResolvingState { promise, .. } => self.work.push(*promise),
            _ => self.leaf_or_host_edges(cell),
        }
    }

    /// Host functions' JS targets, and the cells that hold no traced edge; the last route
    /// of `children`.
    fn leaf_or_host_edges(&mut self, cell: &Cell) {
        match cell {
            Cell::Coroutine(state) => state.extend_roots(self.work),
            Cell::WasmHostFunction {
                target: crate::heap::WasmHostTarget::Js(target),
                ..
            } => self.work.push(*target),
            Cell::WasmHostFunction {
                target: crate::heap::WasmHostTarget::JsEmscriptenMemcpy(target),
                ..
            } => {
                self.work.push(target.function);
                self.work.push(target.view_environment);
            }
            Cell::BigInt(_)
            | Cell::ExactInt64(_)
            | Cell::Error(_)
            | Cell::WasmHostFunction {
                target: crate::heap::WasmHostTarget::Host(_),
                ..
            }
            | Cell::WasmBits64(_)
            | Cell::WasmInstance(_)
            | Cell::WasmV128(_) => {}
            _ => unreachable!("typed array backing handled above"),
        }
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
        object_roots: &mut impl FnMut(GcTraceKind, Value, u32, bool, &mut Vec<Value>),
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
        if let Some((value, buffer)) = cell.typed_array_backing() {
            edges.object(value);
            edges.work.push(buffer);
            return;
        }
        match cell {
            Cell::ArrayBuffer { object: value, .. }
            | Cell::WeakMap { object: value, .. }
            | Cell::WeakSet { object: value, .. }
            | Cell::WeakRef { object: value, .. }
            | Cell::Date { object: value, .. }
            | Cell::TemporalDuration { object: value, .. }
            | Cell::TemporalPlainDate { object: value, .. }
            | Cell::TemporalPlainDateTime { object: value, .. }
            | Cell::TemporalPlainMonthDay { object: value, .. }
            | Cell::TemporalPlainYearMonth { object: value, .. }
            | Cell::TemporalZonedDateTime { object: value, .. }
            | Cell::TemporalInstant { object: value, .. }
            | Cell::WasmTag { object: value, .. } => edges.object(value),
            _ => edges.object_with_edges(cell),
        }
    }

    /// An iterator's edges besides its object: its source, cached next method, helper
    /// state and suspended generator.
    pub(super) fn iterator_edges(
        iterator: &IteratorRecord,
        helpers: &BoxSlab<IteratorHelper>,
        generators: &BoxSlab<GeneratorRecord>,
        work: &mut Vec<Value>,
    ) {
        let IteratorExt {
            next_method,
            helper,
            generator,
            ..
        } = &iterator.ext;
        work.push(iterator.source);
        work.extend(*next_method);
        if let Some(helper) = helpers.get(*helper) {
            Self::iterator_helper_edges(helper, work);
        }
        if let Some(record) = generators.get(*generator) {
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

    pub(super) fn cell_kind(cell: &Cell) -> CellKind {
        match cell {
            Cell::WasmObject { .. }
            | Cell::ArrayBuffer { .. }
            | Cell::TypedArray { .. }
            | Cell::DataView { .. }
            | Cell::ShadowRealm { .. }
            | Cell::Proxy { .. }
            | Cell::PromiseResolvingState { .. }
            | Cell::Promise(_) => CellKind::Object,
            Cell::WeakMap { .. } => CellKind::WeakMap,
            Cell::WeakSet { .. } => CellKind::WeakSet,
            Cell::WeakRef { .. } | Cell::FinalizationRegistry { .. } => CellKind::WeakRef,
            Cell::BindingReference { .. } => CellKind::Environment,
            Cell::BigInt(_) => CellKind::BigInt,
            Cell::WasmElements(_) | Cell::WasmInstance(_) => CellKind::WasmElements,
            Cell::WasmGlobal { .. } => CellKind::WasmGlobal,
            Cell::WasmMemory { .. } => CellKind::WasmMemory,
            _ => Self::wasm_or_function_cell_kind(cell),
        }
    }

    fn wasm_or_function_cell_kind(cell: &Cell) -> CellKind {
        match cell {
            Cell::ExactInt64(_) => CellKind::ExactInt64,
            Cell::WasmTable { .. } => CellKind::WasmTable,
            Cell::WasmBits64(_) => CellKind::WasmBits64,
            Cell::WasmV128(_) => CellKind::WasmV128,
            Cell::WasmExtern(_) => CellKind::WasmExtern,
            Cell::AccessorPair { .. } => CellKind::Function,
            Cell::WasmTag { .. } => CellKind::WasmTag,
            Cell::WasmException { .. } => CellKind::WasmException,
            Cell::WasmHostFunction { .. } => CellKind::WasmHostFunction,
            _ => Self::other_cell_kind(cell),
        }
    }

    fn other_cell_kind(cell: &Cell) -> CellKind {
        match cell {
            Cell::Date { .. } => CellKind::Date,
            Cell::Error(_) => CellKind::Error,
            Cell::RegExp { .. } => CellKind::RegExp,
            Cell::ArrayFromAsyncState(_) => CellKind::ArrayFromAsync,
            Cell::AwaitState(_) => CellKind::AwaitState,
            Cell::Coroutine(_) => CellKind::Coroutine,
            _ => Self::temporal_cell_kind(cell),
        }
    }

    fn temporal_cell_kind(cell: &Cell) -> CellKind {
        match cell {
            Cell::TemporalDuration { .. } => CellKind::TemporalDuration,
            Cell::TemporalPlainDate { .. } => CellKind::TemporalPlainDate,
            Cell::TemporalPlainDateTime { .. } => CellKind::TemporalPlainDateTime,
            Cell::TemporalPlainMonthDay { .. } => CellKind::TemporalPlainMonthDay,
            Cell::TemporalPlainYearMonth { .. } => CellKind::TemporalPlainYearMonth,
            Cell::TemporalZonedDateTime { .. } => CellKind::TemporalZonedDateTime,
            Cell::TemporalInstant { .. } => CellKind::TemporalInstant,
            _ => unreachable!("every other cell kind is named above"),
        }
    }

    pub(super) fn cell_payload_bytes(
        cell: &Cell,
        extras: &impl ExtrasRead,
        promises: &PromiseRareTable,
    ) -> usize {
        let object_extra_bytes = cell
            .object()
            .map_or(0, |object| object.allocated_extra_bytes(extras));
        object_extra_bytes
            + match cell {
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
                _ => Self::external_payload_bytes(cell, promises),
            }
    }

    /// The bytes a cell owns outside its object, for the cells whose payload is a Wasm
    /// collection, a promise or a host target.
    fn external_payload_bytes(cell: &Cell, promises: &PromiseRareTable) -> usize {
        match cell {
            Cell::Promise(promise) => {
                size_of::<PromiseCell>() + promise.record.reaction_heap_bytes(promises)
            }
            Cell::Coroutine(state) => state.payload_bytes(),
            Cell::WasmException { payload, .. } => payload.capacity() * size_of::<Value>(),
            Cell::WasmHostFunction { target, signature } => {
                size_of::<crate::WasmSignature>()
                    + (signature.params.capacity() + signature.results.capacity())
                        * size_of::<crate::WasmType>()
                    + if matches!(target, crate::heap::WasmHostTarget::JsEmscriptenMemcpy(_)) {
                        size_of::<crate::heap::WasmHostMemcpyTarget>()
                    } else {
                        0
                    }
            }
            Cell::WasmElements(elements) => elements.capacity() * size_of::<Value>(),
            Cell::WasmTable { elements, .. } => elements.external_bytes(),
            _ => Self::buffer_payload_bytes(cell),
        }
    }

    /// The bytes of a cell's owned text, buffer, entry or digit storage.
    fn buffer_payload_bytes(cell: &Cell) -> usize {
        match cell {
            Cell::TemporalPlainDate { calendar, .. }
            | Cell::TemporalPlainDateTime { calendar, .. }
            | Cell::TemporalPlainMonthDay { calendar, .. }
            | Cell::TemporalPlainYearMonth { calendar, .. } => calendar.capacity(),
            Cell::TemporalZonedDateTime {
                instant, calendar, ..
            } => instant.time_zone.capacity() + calendar.capacity(),
            Cell::RegExp { meta, .. } => meta.source.capacity(),
            Cell::ArrayBuffer { bytes, .. } => bytes.capacity(),
            Cell::WasmMemory { bytes, .. } => bytes.capacity(),
            Cell::WeakMap { entries, .. } => entries.allocated_bytes(),
            Cell::WeakSet { entries, .. } => entries.allocated_bytes(),
            Cell::BigInt(value) => value.spilled_bytes(),
            Cell::Error(value) => value.capacity(),
            _ => unreachable!("every other cell payload is named above"),
        }
    }
}
