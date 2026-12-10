//! The serial mark's visit of the rarer record kinds, and the mark-bit helpers.

use super::*;

/// The bookkeeping that ends the serial visit of a value newly marked: its ephemerons are
/// told (`EphemeronWork::newly_marked`), with `$cell` its legacy cell when it has one. Only
/// the mark fields are borrowed (`mark_bits!`), so `$cell` may borrow from `slots`.
macro_rules! ephemeron_tail {
    ($heap:expr, $ctx:ident, $value:expr, $cell:expr) => {{
        let mark_bits = mark_bits!($heap);
        $ctx.ephemerons.newly_marked(
            $value,
            $cell,
            |target| mark_bits.is_marked(target),
            $ctx.work,
        );
    }};
}

impl Heap {
    /// Marks a direct environment, or counts it whole where its readers see it (`mark_rare_value`).
    pub(super) fn mark_environment<R>(
        &mut self,
        value: Value,
        record_id: RecordId,
        ctx: &mut MarkCtx<'_, '_, R>,
    ) where
        R: FnMut(GcTraceKind, Value, u32, bool, &mut Vec<Value>),
    {
        // A full collection traces environments by what their readers read.
        // SAFETY: a direct environment Value names an initialized record while it is live.
        let function = unsafe { self.environment_records.get_live(record_id) }.function;
        if ctx.environments.whole(value, record_id, function) {
            return;
        }
        if !self.environment_records.mark(record_id) {
            return;
        }
        #[cfg(feature = "profile-aggregate")]
        {
            self.gc_profile.aggregate.marked += 1;
            self.gc_profile.aggregate.marked_kinds[CellKind::Environment as usize] += 1;
        }
        // SAFETY: as above.
        Self::environment_children(
            unsafe { self.environment_records.get_live(record_id) },
            ctx.work,
            &mut ctx.last_proto,
        );
    }

    /// Marks a Wasm GC object and traces the references its payload holds.
    pub(super) fn mark_wasm_gc<R>(
        &mut self,
        value: Value,
        record_id: RecordId,
        ctx: &mut MarkCtx<'_, '_, R>,
    ) where
        R: FnMut(GcTraceKind, Value, u32, bool, &mut Vec<Value>),
    {
        // The payload holds the references the object keeps: marking it pushes them.
        if self.wasm_gc_records.mark(record_id) {
            #[cfg(feature = "profile-aggregate")]
            {
                self.gc_profile.aggregate.marked += 1;
                self.gc_profile.aggregate.marked_kinds[CellKind::WasmGc as usize] += 1;
            }
            // SAFETY: just marked, so occupied.
            unsafe { self.wasm_gc_records.get_live(record_id) }.trace_children(ctx.work);
            // A Wasm GC object may key a weak map (a JS cache of its wrapper): the value that
            // waits on it is told that it is marked.
            self.notify_ephemerons_marked(value, None, ctx.ephemerons, ctx.work);
        }
    }

    /// Marks a symbol, which holds no edges, and tells the ephemerons it keys that it is marked.
    pub(super) fn mark_symbol<R>(
        &mut self,
        value: Value,
        record_id: RecordId,
        ctx: &mut MarkCtx<'_, '_, R>,
    ) where
        R: FnMut(GcTraceKind, Value, u32, bool, &mut Vec<Value>),
    {
        // A symbol holds no edges: marking it is the whole visit, and a weak key's ephemeron
        // is told that it is marked.
        if self.symbol_records.mark(record_id) {
            #[cfg(feature = "profile-aggregate")]
            {
                self.gc_profile.aggregate.marked += 1;
                self.gc_profile.aggregate.marked_kinds[CellKind::Symbol as usize] += 1;
            }
            self.notify_ephemerons_marked(value, None, ctx.ephemerons, ctx.work);
        }
    }

    /// Marks an await state and its roots.
    pub(super) fn mark_await<R>(&mut self, record_id: RecordId, ctx: &mut MarkCtx<'_, '_, R>)
    where
        R: FnMut(GcTraceKind, Value, u32, bool, &mut Vec<Value>),
    {
        if !self.await_records.mark(record_id) {
            return;
        }
        #[cfg(feature = "profile-aggregate")]
        {
            self.gc_profile.aggregate.marked += 1;
            self.gc_profile.aggregate.marked_kinds[CellKind::AwaitState as usize] += 1;
        }
        // SAFETY: a direct await Value names an initialized record.
        unsafe { self.await_records.get_live(record_id) }.extend_roots(ctx.work);
    }

    /// Marks a promise with its object children and roots.
    pub(super) fn mark_promise<R>(
        &mut self,
        value: Value,
        record_id: RecordId,
        ctx: &mut MarkCtx<'_, '_, R>,
    ) where
        R: FnMut(GcTraceKind, Value, u32, bool, &mut Vec<Value>),
    {
        if !self.promise_records.mark(record_id) {
            return;
        }
        #[cfg(feature = "profile-aggregate")]
        {
            self.gc_profile.aggregate.marked += 1;
            self.gc_profile.aggregate.marked_kinds[CellKind::Object as usize] += 1;
        }
        // SAFETY: a direct promise Value names an initialized record.
        let promise = unsafe { self.promise_records.get_live(record_id) };
        Self::object_children(
            value,
            &promise.object,
            &self.properties,
            ctx.work,
            ctx.object_roots,
            ctx.trace_kind,
            &mut ctx.last_proto,
        );
        promise.record.append_roots(ctx.work);
        self.notify_ephemerons_marked(value, None, ctx.ephemerons, ctx.work);
    }

    /// Marks a legacy heap cell (`mark_rare_value`), the last kind a value can be.  // AUDIT(TOD-2541 #67) open work order (do it, then delete this comment; never delete it unfixed): Remove mark_legacy_cell: ordinary objects have one representation, record space, so this legacy cell arm is deleted.
    pub(super) fn mark_legacy_cell<R>(&mut self, value: Value, ctx: &mut MarkCtx<'_, '_, R>)
    where
        R: FnMut(GcTraceKind, Value, u32, bool, &mut Vec<Value>),
    {
        let Some(index) = value.legacy_heap_index().map(|value| value as usize) else {
            return;
        };
        let Some(slot) = self.slots.get_mut(index) else {
            return;
        };
        if slot.cell.is_none() {
            return;
        }
        if !Self::mark_serial(&self.marks, index) {
            return;
        }
        let cell = slot.cell.as_ref().unwrap();
        #[cfg(feature = "profile-aggregate")]
        {
            self.gc_profile.aggregate.marked += 1;
            self.gc_profile.aggregate.marked_kinds[Self::cell_kind(cell) as usize] += 1;
        }
        Self::children(
            value,
            cell,
            &self.properties,
            ctx.work,
            ctx.object_roots,
            ctx.trace_kind,
            &mut ctx.last_proto,
        );
        ephemeron_tail!(self, ctx, value, Some(cell));
    }

    /// Traces the parts of a small string and counts them when the string survives.
    #[inline(never)]
    pub(super) fn mark_small_string(&mut self, local: RecordId, work: &mut Vec<Value>) {
        if self.small_strings.mark(local) {
            small_strings::trace_small(&self.small_strings, &mut self.string_records, local, work);
            if self.rc_marking && self.small_strings.is_aged(local) {
                // A survivor counts its parts as it marks them (`Heap::rc_epoch`).
                // SAFETY: just marked, so occupied.
                unsafe { self.small_strings.get_live(local) }
                    .for_each_text(|part| self.rc_increment(Value::direct_string(part)));
                self.rc_counted += 1;
            }
            #[cfg(feature = "profile-aggregate")]
            {
                self.gc_profile.aggregate.marked += 1;
                self.gc_profile.aggregate.marked_kinds[CellKind::String as usize] += 1;
            }
        }
    }

    /// Pushes the children of an aged object (a survivor or re-marked candidate) and counts each.
    #[inline(never)]
    pub(super) fn push_aged_object_children(
        &mut self,
        value: Value,
        record_id: RecordId,
        work: &mut Vec<Value>,
        trace_kind: GcTraceKind,
    ) {
        // A survivor's snapshot names its children (`SatbSnapshot`); its shape's edges are pinned
        // or this collection's roots, and its owned roots are roots (`Vm::collect_inner`).
        // SAFETY: the direct handle is live and its mark bit was newly set.
        let object = unsafe { self.object_records.get_live(record_id) };
        let first = work.len();
        Self::object_children(
            value,
            object,
            &self.properties,
            work,
            &mut |_, _, _, _, _| {},
            trace_kind,
            &mut PushedProtos::default(),
        );
        for &child in &work[first..] {
            self.rc_increment(child);
        }
        self.rc_counted += 1;
    }

    /// Pushes the children of an aged array and counts each (as `push_aged_object_children`).
    #[inline(never)]
    pub(super) fn push_aged_array_children(
        &mut self,
        value: Value,
        record_id: RecordId,
        work: &mut Vec<Value>,
        trace_kind: GcTraceKind,
    ) {
        // SAFETY: a direct Array Value names an initialized record.
        let array = unsafe { self.array_records.get_live(record_id) };
        let first = work.len();
        Self::array_children(
            value,
            array,
            &self.properties,
            |_| false,
            work,
            &mut |_, _, _, _, _| {},
            trace_kind,
            &mut PushedProtos::default(),
        );
        for &child in &work[first..] {
            self.rc_increment(child);
        }
        self.rc_counted += 1;
    }

    /// Counts the parts of a surviving flat string (`mark_value`'s string arm).
    #[inline(never)]
    pub(super) fn count_flat_string_parts(&mut self, record_id: RecordId) {
        // SAFETY: just marked, so occupied.
        if let Some(parts) = unsafe { self.string_records.get_live(record_id) }.parts() {
            parts.for_each_text(|part| self.rc_increment(Value::direct_string(part)));
        }
        self.rc_counted += 1;
    }

    /// Tells the weak map values waiting on a newly marked `value` (`EphemeronWork::newly_marked`).
    #[inline(never)]
    pub(super) fn notify_ephemerons_marked(
        &self,
        value: Value,
        cell: Option<&Cell>,
        ephemerons: &mut weak::EphemeronWork,
        work: &mut Vec<Value>,
    ) {
        let mark_bits = mark_bits!(self);
        ephemerons.newly_marked(value, cell, |target| mark_bits.is_marked(target), work);
    }

    #[inline(always)]
    pub(super) fn marked(marks: &[AtomicU64], index: usize) -> bool {
        let (word, mask) = slot_bit(index);
        marks[word].load(Ordering::Relaxed) & mask != 0
    }
    #[inline(always)]
    pub(super) fn mark_serial(marks: &[AtomicU64], index: usize) -> bool {
        let (word, mask) = slot_bit(index);
        mark_word_if_new(&marks[word], mask)
    }
    #[cfg(debug_assertions)]
    #[inline]
    pub(super) fn marked_words(marks: &[u64], index: usize) -> bool {
        let (word, mask) = slot_bit(index);
        marks[word] & mask != 0
    }
    #[cfg(debug_assertions)]
    #[inline]
    pub(super) fn snapshot_marks(marks: &[AtomicU64]) -> Vec<u64> {
        marks
            .iter()
            .map(|word| word.load(Ordering::Relaxed))
            .collect()
    }
    #[inline]
    pub(super) fn clear_marks(marks: &[AtomicU64]) {
        for word in marks {
            word.store(0, Ordering::Relaxed);
        }
    }
    #[cfg(debug_assertions)]
    #[inline]
    pub(super) fn restore_marks(marks: &[AtomicU64], words: &[u64]) {
        debug_assert_eq!(marks.len(), words.len());
        for (mark, value) in marks.iter().zip(words) {
            mark.store(*value, Ordering::Relaxed);
        }
    }
}
