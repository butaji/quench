//! The serial mark's visit of each value kind: the inline kinds in mark_value, the rarer ones in mark_rare_value.

use super::*;

impl Heap {
    /// Marks `value` when it is a heap value not marked yet, pushing the values it keeps
    /// alive onto `work`: the serial mark's visit of one value. Objects, arrays, functions and
    /// strings are visited here; the rarer kinds are visited by `mark_rare_value`.
    #[inline]
    pub(super) fn mark_value<R>(&mut self, value: Value, ctx: &mut MarkCtx<'_, '_, R>)
    where
        R: FnMut(GcTraceKind, Value, u32, bool, &mut Vec<Value>),
    {
        if let Some(record_id) = value.direct_object_index() {
            self.mark_direct_object(value, record_id, ctx);
        } else if let Some(record_id) = value.direct_array_index() {
            self.mark_direct_array(value, record_id, ctx);
        } else if let Some(record_id) = value.direct_function_index() {
            self.mark_direct_function(value, record_id, ctx);
        } else if let Some(record_id) = value.direct_string_index() {
            self.mark_direct_string(record_id, ctx.work);
        } else {
            self.mark_rare_value(value, ctx);
        }
    }

    /// The visit of a direct object (`mark_value`): a newly marked object pushes its children,
    /// or, under the reference-counting mark, its aged ones; then its ephemerons are notified.
    #[inline]
    pub(super) fn mark_direct_object<R>(
        &mut self,
        value: Value,
        record_id: u32,
        ctx: &mut MarkCtx<'_, '_, R>,
    ) where
        R: FnMut(GcTraceKind, Value, u32, bool, &mut Vec<Value>),
    {
        if !self.object_records.mark(record_id) {
            return;
        }
        #[cfg(feature = "profile-aggregate")]
        {
            self.gc_profile.aggregate.marked += 1;
            self.gc_profile.aggregate.marked_kinds[CellKind::Object as usize] += 1;
        }
        if self.rc_marking && self.object_records.is_aged(record_id) {
            self.push_aged_object_children(value, record_id, ctx.work, ctx.trace_kind);
        } else {
            // SAFETY: the direct handle is live and its mark bit was newly set.
            let object = unsafe { self.object_records.get_live(record_id) };
            Self::object_children(
                value,
                object,
                &self.properties,
                ctx.work,
                ctx.object_roots,
                ctx.trace_kind,
                &mut ctx.last_proto,
            );
        }
        self.notify_ephemerons_marked(value, None, ctx.ephemerons, ctx.work);
    }

    /// The visit of a direct array (`mark_value`): its children (or its aged ones), its sparse
    /// entries, then its ephemerons.
    #[inline]
    fn mark_direct_array<R>(&mut self, value: Value, record_id: u32, ctx: &mut MarkCtx<'_, '_, R>)
    where
        R: FnMut(GcTraceKind, Value, u32, bool, &mut Vec<Value>),
    {
        if !self.array_records.mark(record_id) {
            return;
        }
        #[cfg(feature = "profile-aggregate")]
        {
            self.gc_profile.aggregate.marked += 1;
            self.gc_profile.aggregate.marked_kinds[CellKind::Array as usize] += 1;
        }
        if self.rc_marking && self.array_records.is_aged(record_id) {
            self.push_aged_array_children(value, record_id, ctx.work, ctx.trace_kind);
        } else {
            // SAFETY: a direct Array Value names an initialized record.
            let array = unsafe { self.array_records.get_live(record_id) };
            let string_records = &mut self.string_records;
            Self::array_children(
                value,
                array,
                &self.properties,
                |string| string_parts::mark_flat(string_records, string),
                ctx.work,
                ctx.object_roots,
                ctx.trace_kind,
                &mut ctx.last_proto,
            );
        }
        if let Some(arrays) = self.sparse_arrays.as_ref()
            && let Some(elements) = arrays.get(&value)
        {
            ctx.work.extend(elements.values.values().copied());
        }
        self.notify_ephemerons_marked(value, None, ctx.ephemerons, ctx.work);
    }

    /// The visit of a direct function (`mark_value`): its children, its closure environment,
    /// then its ephemerons.
    #[inline]
    pub(super) fn mark_direct_function<R>(
        &mut self,
        value: Value,
        record_id: u32,
        ctx: &mut MarkCtx<'_, '_, R>,
    ) where
        R: FnMut(GcTraceKind, Value, u32, bool, &mut Vec<Value>),
    {
        if !self.function_records.mark(record_id) {
            return;
        }
        #[cfg(feature = "profile-aggregate")]
        {
            self.gc_profile.aggregate.marked += 1;
            self.gc_profile.aggregate.marked_kinds[CellKind::Function as usize] += 1;
        }
        // SAFETY: a direct function Value names an initialized record.
        let function = unsafe { self.function_records.get_live(record_id) };
        Self::function_children(
            value,
            function,
            &self.properties,
            ctx.work,
            ctx.object_roots,
            ctx.trace_kind,
            &mut ctx.last_proto,
        );
        ctx.environments
            .closure(function.env, &function.kind, ctx.work);
        self.notify_ephemerons_marked(value, None, ctx.ephemerons, ctx.work);
    }

    /// The visit of a direct string (`mark_value`): a small string marks its local record; any
    /// other string holds no edges but its parts', so marking it and tracing them is the visit.
    #[inline]
    pub(super) fn mark_direct_string(&mut self, record_id: u32, work: &mut Vec<Value>) {
        if let Some(local) = small_strings::small_string_local(record_id) {
            self.mark_small_string(local, work);
            return;
        }
        if self.string_records.mark(record_id) {
            string_parts::trace_parts(&mut self.string_records, record_id, work);
            if self.rc_marking && self.string_records.is_aged(record_id) {
                self.count_flat_string_parts(record_id);
            }
            #[cfg(feature = "profile-aggregate")]
            {
                self.gc_profile.aggregate.marked += 1;
                self.gc_profile.aggregate.marked_kinds[CellKind::String as usize] += 1;
            }
        }
    }

    /// Marks a value of a kind `mark_value` does not visit inline (iterators, collections,
    /// vectors, environments, Wasm GC objects, symbols, awaits, promises and legacy cells),
    /// with the same visit. Out of line, so the common visit stays small.
    #[inline(never)]
    pub(super) fn mark_rare_value<R>(&mut self, value: Value, ctx: &mut MarkCtx<'_, '_, R>)
    where
        R: FnMut(GcTraceKind, Value, u32, bool, &mut Vec<Value>),
    {
        if let Some(record_id) = value.direct_iterator_index() {
            self.mark_iterator(value, record_id, ctx);
        } else if let Some(record_id) = value.direct_collection_index() {
            self.mark_collection(value, record_id, ctx);
        } else if let Some(record_id) = value.direct_v128_index() {
            self.mark_vector(record_id);
        } else if let Some(record_id) = value.direct_environment_index() {
            self.mark_environment(value, record_id, ctx);
        } else if let Some(record_id) = value.direct_wasm_gc_index() {
            self.mark_wasm_gc(value, record_id, ctx);
        } else if let Some(record_id) = value.direct_symbol_index() {
            self.mark_symbol(value, record_id, ctx);
        } else if let Some(record_id) = value.direct_await_index() {
            self.mark_await(record_id, ctx);
        } else if let Some(record_id) = value.direct_promise_index() {
            self.mark_promise(value, record_id, ctx);
        } else {
            self.mark_legacy_cell(value, ctx);
        }
    }

    /// Marks a direct iterator, with its object children and edges (`mark_rare_value`).
    pub(super) fn mark_iterator<R>(
        &mut self,
        value: Value,
        record_id: RecordId,
        ctx: &mut MarkCtx<'_, '_, R>,
    ) where
        R: FnMut(GcTraceKind, Value, u32, bool, &mut Vec<Value>),
    {
        if !self.iterator_records.mark(record_id) {
            return;
        }
        #[cfg(feature = "profile-aggregate")]
        {
            self.gc_profile.aggregate.marked += 1;
            self.gc_profile.aggregate.marked_kinds[CellKind::Iterator as usize] += 1;
        }
        // SAFETY: a direct iterator Value names an initialized record.
        let iterator = unsafe { self.iterator_records.get_live(record_id) };
        Self::object_children(
            value,
            &iterator.object,
            &self.properties,
            ctx.work,
            ctx.object_roots,
            ctx.trace_kind,
            &mut ctx.last_proto,
        );
        Self::iterator_edges(iterator, ctx.work);
        self.notify_ephemerons_marked(value, None, ctx.ephemerons, ctx.work);
    }

    /// Marks a direct collection, with its object children and entries (`mark_rare_value`).
    pub(super) fn mark_collection<R>(
        &mut self,
        value: Value,
        record_id: RecordId,
        ctx: &mut MarkCtx<'_, '_, R>,
    ) where
        R: FnMut(GcTraceKind, Value, u32, bool, &mut Vec<Value>),
    {
        if !self.collection_records.mark(record_id) {
            return;
        }
        #[cfg(feature = "profile-aggregate")]
        {
            self.gc_profile.aggregate.marked += 1;
            let kind = match unsafe { self.collection_records.get_live(record_id) }.entries {
                CollectionStorage::Map(_) => CellKind::Map,
                CollectionStorage::Set(_) => CellKind::Set,
            };
            self.gc_profile.aggregate.marked_kinds[kind as usize] += 1;
        }
        // SAFETY: a direct collection Value names an initialized record.
        let collection = unsafe { self.collection_records.get_live(record_id) };
        Self::object_children(
            value,
            &collection.object,
            &self.properties,
            ctx.work,
            ctx.object_roots,
            ctx.trace_kind,
            &mut ctx.last_proto,
        );
        Self::collection_edges(&collection.entries, ctx.work);
        self.notify_ephemerons_marked(value, None, ctx.ephemerons, ctx.work);
    }

    /// Marks a direct vector: it holds no heap edges, so marking it is the whole visit.
    pub(super) fn mark_vector(&mut self, record_id: RecordId) {
        // A vector holds no heap edges: marking it is the whole visit.
        if self.v128_records.mark(record_id) {
            #[cfg(feature = "profile-aggregate")]
            {
                self.gc_profile.aggregate.marked += 1;
                self.gc_profile.aggregate.marked_kinds[CellKind::WasmV128 as usize] += 1;
            }
        }
    }
}
