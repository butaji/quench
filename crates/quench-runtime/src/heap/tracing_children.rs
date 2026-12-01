use super::*;

impl Heap {
    pub(super) fn children(
        owner: Value,
        cell: &Cell,
        properties: &ValueArena,
        work: &mut Vec<Value>,
        object_roots: &mut impl FnMut(GcTraceKind, Value, u32, bool, &mut Vec<Value>),
        trace_kind: GcTraceKind,
        last_proto: &mut PushedProtos,
    ) {
        let mut object = |object: &Object| {
            Self::object_children(
                owner,
                object,
                properties,
                work,
                object_roots,
                trace_kind,
                last_proto,
            );
        };
        if let Some((value, buffer)) = cell.typed_array_backing() {
            object(value);
            work.push(buffer);
            return;
        }
        match cell {
            Cell::ArrayBuffer { object: value, .. } => object(value),
            Cell::RegExp {
                object: value,
                meta,
                ..
            } => {
                object(value);
                work.push(meta.legacy_constructor.constructor());
            }
            Cell::DataView {
                object: value,
                buffer,
                ..
            } => {
                object(value);
                work.push(*buffer);
            }
            Cell::ShadowRealm {
                object: value,
                caller_global,
                realm_global,
            } => {
                object(value);
                work.extend([*caller_global, *realm_global]);
            }
            Cell::WeakMap { object: value, .. } | Cell::WeakSet { object: value, .. } => {
                object(value);
            }
            Cell::WeakRef { object: value, .. } => object(value),
            Cell::FinalizationRegistry {
                object: value,
                callback,
                entries,
            } => {
                object(value);
                work.push(*callback);
                work.extend(entries.iter().map(|entry| entry.held));
            }
            Cell::AwaitState(state) => state.extend_roots(work),
            Cell::ArrayFromAsyncState(state) => {
                work.extend([state.output, state.result, state.this_arg]);
                work.extend(state.iterator);
                work.extend(state.mapper);
                work.extend(state.array_like.map(|(source, _)| source));
            }
            Cell::Proxy {
                object: value,
                target,
                handler,
                ..
            } => {
                object(value);
                work.extend([*target, *handler]);
            }
            Cell::WasmGlobal {
                header, bits, ty, ..
            } => {
                object(&header.object);
                work.extend(
                    (WasmStorage::of(*ty) == WasmStorage::Handle).then(|| Value::from_bits(*bits)),
                );
            }
            Cell::BindingReference { environment, .. } => work.push(*environment),
            Cell::WasmElements(elements) => work.extend(elements.iter().copied()),
            Cell::WasmTable {
                object: value,
                elements,
                ..
            } => {
                object(value);
                work.extend(elements.iter().copied());
            }
            Cell::WasmExtern(value) => work.push(*value),
            Cell::AccessorPair { getter, setter } => {
                work.push(*getter);
                work.push(*setter);
            }
            Cell::WasmException { tag, payload } => {
                work.push(*tag);
                work.extend(payload.iter().copied());
            }
            Cell::PromiseResolvingState { promise, .. } => work.push(*promise),
            Cell::Promise(promise) => {
                object(&promise.object);
                promise.record.append_roots(work);
            }
            Cell::Date { object: value, .. }
            | Cell::TemporalDuration { object: value, .. }
            | Cell::TemporalPlainDate { object: value, .. }
            | Cell::TemporalPlainDateTime { object: value, .. }
            | Cell::TemporalPlainMonthDay { object: value, .. }
            | Cell::TemporalPlainYearMonth { object: value, .. }
            | Cell::TemporalZonedDateTime { object: value, .. }
            | Cell::TemporalInstant { object: value, .. }
            | Cell::WasmTag { object: value, .. } => object(value),
            Cell::BigInt(_)
            | Cell::Error(_)
            | Cell::WasmHostFunction {
                target: crate::heap::WasmHostTarget::Host(_),
                ..
            }
            | Cell::WasmBits64(_)
            | Cell::WasmInstance(_)
            | Cell::WasmV128(_) => {}
            Cell::WasmHostFunction {
                target: crate::heap::WasmHostTarget::Js(target),
                ..
            } => work.push(*target),
            Cell::WasmHostFunction {
                target: crate::heap::WasmHostTarget::JsEmscriptenMemcpy(target),
                ..
            } => {
                work.push(target.function);
                work.push(target.view_environment);
            }
            Cell::WasmObject {
                object: value,
                slot,
            } => {
                object(value);
                if let crate::heap::WasmObjectSlot::Instance { exports } = slot {
                    work.push(*exports);
                }
            }
            Cell::WasmMemory { header, buffer, .. } => {
                object(&header.object);
                work.push(*buffer);
            }
            _ => unreachable!("typed array backing handled above"),
        }
    }
    /// An iterator's edges besides its object: its source, cached next method, helper
    /// state and suspended generator.
    pub(super) fn iterator_edges(iterator: &IteratorRecord, work: &mut Vec<Value>) {
        let IteratorExt {
            next_method,
            helper,
            generator,
            ..
        } = &iterator.ext;
        work.push(iterator.source);
        work.extend(*next_method);
        if let Some(helper) = helper {
            match helper.as_ref() {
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
            match helper.as_ref() {
                IteratorHelper::FlatMap {
                    inner: Some(inner), ..
                } => work.push(*inner),
                IteratorHelper::FlatMap { inner: None, .. } => {}
                IteratorHelper::Zip { .. }
                | IteratorHelper::Map { .. }
                | IteratorHelper::Filter { .. }
                | IteratorHelper::Take { .. }
                | IteratorHelper::Drop { .. }
                | IteratorHelper::Concat { .. }
                | IteratorHelper::RegExpStringMatchAll { .. } => {}
            }
        }
        if let Some(record) = generator {
            record.extend_roots(work);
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
            Cell::TemporalDuration { .. } => CellKind::TemporalDuration,
            Cell::TemporalPlainDate { .. } => CellKind::TemporalPlainDate,
            Cell::TemporalPlainDateTime { .. } => CellKind::TemporalPlainDateTime,
            Cell::TemporalPlainMonthDay { .. } => CellKind::TemporalPlainMonthDay,
            Cell::TemporalPlainYearMonth { .. } => CellKind::TemporalPlainYearMonth,
            Cell::TemporalZonedDateTime { .. } => CellKind::TemporalZonedDateTime,
            Cell::TemporalInstant { .. } => CellKind::TemporalInstant,
        }
    }
    pub(super) fn cell_payload_bytes(cell: &Cell) -> usize {
        let object_extra_bytes = cell
            .object()
            .map_or(0, |object| object.allocated_extra_bytes());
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
                | Cell::WasmTag { .. } => 0,
                Cell::Promise(promise) => {
                    size_of::<PromiseCell>() + promise.record.reaction_heap_bytes()
                }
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
            }
    }
}
