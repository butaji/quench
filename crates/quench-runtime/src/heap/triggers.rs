//! Allocation charges, collection triggers, and the root API.

use super::*;

/// Allocation watermark immediately after materializing the program constants.
/// Consumed before host initialization, only on a successful builtin install.
pub(crate) struct BuiltinStart(usize);

impl Heap {
    /// Counts collections; a slot index names the same cell for as long as this is unchanged.
    #[inline]
    pub fn collection_epoch(&self) -> u64 {
        self.collections
    }
    /// Charges payload a live cell grew outside `alloc` (array elements) toward the next
    /// collection, at the weight `alloc` gives a cell's own payload.
    #[inline]
    pub fn charge_payload_growth(&mut self, bytes: usize) {
        self.payload_bytes = self.payload_bytes.saturating_add(bytes);
        let pending = self.uncharged_payload_bytes.saturating_add(bytes);
        let weight = pending / payload_unit();
        self.uncharged_payload_bytes = pending % payload_unit();
        self.allocated += weight;
    }
    /// Accounts new backing-store bytes; past the external budget a collection is due.
    #[inline]
    pub(crate) fn charge_external_growth(&mut self, bytes: usize) {
        self.external_bytes += bytes;
        self.external_since_collection = self.external_since_collection.saturating_add(bytes);
        if self.external_since_collection >= self.external_collection_budget {
            self.request_collection();
        }
    }
    /// Charges text made on demand (`wtf16::take_materialized_text`) as payload allocation.
    /// The string operations that make it allocate or return through the places that call
    /// this (generic allocation, native and host calls, each collection); safepoints, which
    /// run far more often, never pay for it.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn charge_materialized_text(&mut self) {
        let text = crate::vm::wtf16::take_materialized_text();
        if text != crate::vm::wtf16::MaterializedText::default() {
            self.charge_text(text);
        }
    }

    #[cold]
    #[inline(never)]
    pub(super) fn charge_text(&mut self, text: crate::vm::wtf16::MaterializedText) {
        // A flattened string's units join the payload ledger (`payload_bytes`), which its
        // sweep releases them from (`JsString::flat_unit_bytes`); text beside them is
        // allocation weight only, as no sweep releases it from the ledger.
        self.charge_payload_growth(text.units);
        self.allocated += text.beside / payload_unit();
    }

    /// Makes a collection due at the next safepoint, through a shared heap.
    #[inline]
    pub(crate) fn request_collection(&self) {
        // Zero stays due even if the initial allocation budget is still being
        // planned. A request made after crossing the floor must survive too.
        self.collect_at.set(0);
    }
    pub(crate) fn begin_builtins(&self) -> BuiltinStart {
        BuiltinStart(self.allocated)
    }

    /// The first young interval starts with a realm's resident builtins. Give
    /// them at most one policy floor of headroom, leaving constants and host
    /// allocations charged. Keep the actual allocation and survival ledgers
    /// intact. An explicit request or an intervening collection owns its trigger.
    pub(crate) fn finish_builtins(&mut self, start: BuiltinStart) {
        let installed = self.allocated.saturating_sub(start.0);
        if installed == 0 || self.collections != 0 {
            return;
        }
        let pacing = self.pacing();
        let floor = pacing.minimum_young;
        if self.collect_at.get() == floor {
            self.set_young_budget((floor + installed.min(floor)).min(pacing.maximum_young));
        }
    }

    /// The weight charged since the heap began: unchanged across a call that allocated nothing.
    #[inline]
    pub fn allocated_weight(&self) -> usize {
        self.allocated
    }
    #[inline]
    pub fn should_collect(&self) -> bool {
        self.allocated >= self.collect_at.get()
    }
    /// The weight charged since the last collection.
    #[inline]
    pub(super) fn allocated_since_collection(&self) -> usize {
        self.allocated - self.allocated_at_collection
    }
    /// The weight charged since the last full collection.
    #[inline]
    pub(super) fn allocated_since_full(&self) -> usize {
        self.allocated - self.allocated_at_full
    }
    /// Makes the next collection due once `budget` more weight than at the last collection
    /// has been charged, and records the largest budget planned (`Heap::stats`).
    #[inline]
    pub(crate) fn set_young_budget(&mut self, budget: usize) {
        self.collect_at
            .set(self.allocated_at_collection.saturating_add(budget));
        self.max_threshold = self.max_threshold.max(budget);
    }
    /// The host contexts of promises freed since the last call.
    #[inline]
    pub(crate) fn take_abandoned_contexts(&mut self) -> AbandonedHostContexts {
        std::mem::take(&mut self.abandoned_contexts)
    }
    /// Records the footprints of the reclaimable programs that stay, after a full collection.
    #[inline]
    pub(crate) fn set_reclaimable_programs_after_full(&mut self, bytes: usize) {
        self.reclaimable_program_bytes_after_full = bytes;
    }
    /// Every collection may be minor, so the legacy young list and barrier are always kept.
    #[inline]
    pub(super) fn tracks_young_cells(&self) -> bool {
        true
    }
    #[quench_macros::test_visible]
    pub(crate) fn is_old(&self, value: Value) -> bool {
        match value.heap_reference() {
            Some(HeapReference::LegacySlot(index)) => {
                self.get(value).is_some() && Self::marked(&self.marks, index as usize)
            }
            Some(_) => mark_bits!(self).is_marked(value),
            None => false,
        }
    }
    /// Make a collection due at the next safepoint.
    #[quench_macros::test_visible]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn make_collection_due_for_test(&mut self) {
        self.collect_at.set(self.allocated);
    }
    /// Leave room until the next charged payload growth, for native recovery tests.
    #[quench_macros::test_visible]
    #[cfg(all(any(test, feature = "test-support"), not(quench_profiled)))]
    pub(crate) fn make_collection_due_after_growth_for_test(&mut self) {
        self.collect_at.set(self.allocated.saturating_add(1));
        self.uncharged_payload_bytes = 0;
    }
    #[inline]
    pub fn root(&mut self, value: Value) -> RootId {
        self.roots.insert(value)
    }
    #[inline]
    pub(crate) fn update_root(&mut self, root: RootId, value: Value) -> bool {
        self.roots.update(root, value)
    }
    #[inline]
    pub fn release_root(&mut self, root: RootId) -> bool {
        self.roots.remove(root)
    }
    /// A handle for a native scope, lasting until the scope ends: the value itself where it is
    /// an immediate, else a scoped root (`RootTable::insert_scoped`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn root_scoped_or_immediate(&mut self, value: Value) -> RootId {
        match RootTable::immediate(value) {
            Some(root) => root,
            None => self.roots.insert_scoped(value),
        }
    }
    #[inline]
    pub(crate) fn borrow_roots(&mut self, values: &[Value], into: &mut impl Extend<RootId>) -> bool {
        self.roots.borrow(values, into)
    }
    #[inline]
    pub(crate) fn end_borrowed_roots(&mut self) {
        self.roots.end_borrow();
    }
    #[inline]
    pub(crate) fn scoped_root_height(&self) -> usize {
        self.roots.scoped_height()
    }
    #[inline]
    pub(crate) fn release_root_scope(&mut self, height: usize) {
        self.roots.release_scope(height);
    }
    #[inline]
    pub(crate) fn release_root_scope_keeping(&mut self, height: usize, keep: &[RootId]) {
        self.roots.release_scope_keeping(height, keep);
    }
    #[cfg(any(test, feature = "test-support"))]
    pub fn collect(&mut self, roots: impl IntoIterator<Item = Value>) -> Vec<(Value, Value)> {
        self.collect_with_object_roots(roots, |_, _, _, _, _| {}, None, None, true)
    }

    /// Frees the unallocated rest of each hot space's cursor run and refunds its charge
    /// (`RecordSpace::retire_cursor`), before a collection reads occupancy or `allocated`.
    #[inline]
    pub(super) fn retire_record_cursors(&mut self) {
        let unspent = self.object_records.retire_cursor()
            + self.array_records.retire_cursor()
            + self.function_records.retire_cursor()
            + self.environment_records.retire_cursor();
        self.allocated = self.allocated.saturating_sub(unspent);
    }

    /// Notes a full collection's start for the old-generation sizing
    /// (`GenerationalPacing::old_sizing`).
    #[inline]
    pub(super) fn start_collection(&mut self, full: bool) -> bool {
        self.retire_record_cursors();
        self.retire_bump();
        if full {
            self.pacing_state.old_generation.start_full();
            self.resident_at_full_start = self.occupied_resident_bytes();
        }
        full
    }

    /// The emptied buffer a collection's roots go into, kept from the last collection.
    #[inline]
    pub(crate) fn take_mark_stack(&mut self) -> Vec<Value> {
        std::mem::take(&mut self.mark_stack)
    }

    /// Roots `code`'s folded identities at every collection while it is published.
    #[inline]
    pub fn hold_folded_roots(&mut self, code: &std::rc::Rc<dyn crate::folded_roots::RootedCode>) {
        self.folded.register(code);
    }

    /// Appends the identities every published code of this heap embeds to a collection's `roots`.
    #[inline]
    pub(crate) fn extend_folded_roots(&mut self, roots: &mut Vec<Value>) {
        self.folded.extend_roots(roots);
    }
}
