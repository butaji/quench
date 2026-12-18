//! Heap access: iterator promise function.

use super::*;

impl Heap {
    /// Moves the positions of `collection`'s running iterators by `move_slot`, keeping only
    /// the registrations that still name one.
    pub(crate) fn move_collection_iterators(
        &mut self,
        collection: Value,
        move_slot: impl Fn(usize) -> usize,
    ) {
        let Some(mut registered) = self.take_collection_iterators(collection) else {
            return;
        };
        // A fresh iterator may reuse a collected one's record while the old registration
        // remains: its position moves once.
        registered.sort_unstable_by_key(|iterator| iterator.to_bits());
        registered.dedup();
        let mut running = Vec::with_capacity(registered.len());
        for iterator in registered {
            if self.move_running_iterator(iterator, collection, &move_slot) {
                running.push(iterator);
            }
        }
        for iterator in running {
            self.register_collection_iterator(collection, iterator);
        }
    }

    /// Moves one registered iterator of `collection` when it is still live and running over
    /// it; false for a collected identity or one that no longer names this collection.
    fn move_running_iterator(
        &mut self,
        iterator: Value,
        collection: Value,
        move_slot: &impl Fn(usize) -> usize,
    ) -> bool {
        // The registry does not keep its iterators alive: a collected one's identity
        // may name a free record now.
        if !self.is_live(iterator) {
            return false;
        }
        let Some(record) = self.iterator_mut(iterator) else {
            return false;
        };
        if record.source != collection
            || record.is_done()
            || !record.kind().is_collection_iterator()
        {
            return false;
        }
        let position = move_slot(record.ext.position(record.index));
        record.ext.store_position(&mut record.index, position);
        true
    }

    /// An iterator's record (`IteratorRecord`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn iterator(&self, value: Value) -> Option<&IteratorRecord> {
        let record_id = value.direct_iterator_index()?;
        // SAFETY: a direct-iterator Value names an initialized iterator record.
        Some(unsafe { self.iterator_records.get_live(record_id) })
    }

    /// The first iterator record, which compiled code and the staged array values step index by a
    /// direct iterator's handle (`NATIVE_ITERATOR_LAYOUT`); `None` before the first exists.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn iterator_record_base(&self) -> Option<*const IteratorRecord> {
        self.iterator_records.base_ptr()
    }

    /// `iterator`, mutably, past the write barrier.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn iterator_mut(&mut self, value: Value) -> Option<&mut IteratorRecord> {
        let record_id = value.direct_iterator_index()?;
        // SAFETY: direct-iterator Values name live records; `&mut self` is exclusive.
        Some(unsafe { self.iterator_records.get_live_mut(record_id) })
    }

    /// Stores `position` as iterator `value`'s position (`IteratorExt::store_position`) past
    /// the write barrier: a position is no reference, so the store adds no edge and removes
    /// none, as `get_mut_unbarriered` writes (a built-in iterator's step, one store a step).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn store_iterator_position(&mut self, value: Value, position: usize) {
        let record: &mut IteratorRecord = if let Some(record_id) = value.direct_iterator_index() {
            // SAFETY: direct-iterator Values name live records; `&mut self` is exclusive; the
            // store writes no reference.
            unsafe { self.iterator_records.get_live_mut_unbarriered(record_id) }
        } else {
            return;
        };
        let IteratorRecord { index, ext, .. } = record;
        ext.store_position(index, position);
    }

    /// A promise, in its record or in a slot (`PromiseCell`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn promise(&self, value: Value) -> Option<&PromiseCell> {
        if let Some(record_id) = value.direct_promise_index() {
            // SAFETY: a direct-promise Value names an initialized promise record.
            return Some(unsafe { self.promise_records.get_live(record_id) });
        }
        match self.get(value)? {
            Cell::Promise(promise) => Some(promise),
            _ => None,
        }
    }

    /// The string `value` names, if it is one: a copy of its text (`string_record_by_id`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn string(&self, value: Value) -> Option<crate::vm::wtf16::JsString> {
        let record_id = value.direct_string_index()?;
        // SAFETY: string Values come only from `alloc_string` and stay live while reachable.
        Some(unsafe { self.string_record_by_id(record_id) })
    }

    /// The units of the string `value` names, if it is one, read in place from its arena: no
    /// copy, so a reader of one unit pays O(1) however long the string is (`string` copies).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn string_units(&self, value: Value) -> Option<crate::vm::wtf16::Units<'_>> {
        let record_id = value.direct_string_index()?;
        // SAFETY: string Values come only from `alloc_string` and stay live while reachable.
        Some(unsafe { self.record_units(record_id) })
    }

    /// The text of a string whose record identity was already resolved, copied out of its
    /// arena run (`record_units` reads it in place where a reader needs only the units).
    ///
    /// # Safety
    /// `record_id` names a live string, retained by a reachable Value.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub unsafe fn string_record_by_id(&self, record_id: u32) -> crate::vm::wtf16::JsString {
        if !super::super::is_small_string(record_id) {
            // SAFETY: caller contract guarantees `record_id` names a live string record.
            let record = *unsafe { self.string_records.get_live(record_id) };
            if record.text().len >= super::super::host_texts::HOST_TEXT_MIN_UNITS {
                // SAFETY: as above.
                return self.host_texts.of(record_id, || unsafe { self.made_string_text(record_id) });
            }
        }
        crate::vm::wtf16::JsString::from_unit_run(unsafe { self.record_units(record_id) })
    }

    /// The host text of the string record `record_id`, made now: a long flat ASCII run shared as
    /// one leaf, any other text copied out of its arena.
    ///
    /// # Safety
    /// As `string_record_by_id`.
    unsafe fn made_string_text(&self, record_id: u32) -> crate::vm::wtf16::JsString {
        // SAFETY: the caller's contract.
        let record = *unsafe { self.string_records.get_live(record_id) };
        let text = record.text();
        if record.is_pieces() {
            // SAFETY: as above.
            return unsafe { self.pieces_string(record_id) };
        }
        if record.is_flat()
            && record.ascii()
            && (text.len as usize) >= super::super::string_arena::ROPE_SHARED_LEAF_MIN_BYTES
        {
            let shared = self.string_arenas.ascii_leaf(text);
            return crate::vm::wtf16::JsString::from_shared_text(&shared);
        }
        crate::vm::wtf16::JsString::from_unit_run(unsafe { self.record_units(record_id) })
    }

    /// Whether `value` is a string.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn is_string(&self, value: Value) -> bool {
        value.direct_string_index().is_some()
    }

    #[quench_macros::test_visible]
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn await_state_mut(&mut self, value: Value) -> Option<&mut AwaitState> {
        if let Some(record_id) = value.direct_await_index() {
            // SAFETY: direct-await Values name live records; `&mut self` is exclusive.
            return Some(unsafe { self.await_records.get_live_mut(record_id) });
        }
        match self.get_mut(value)? {
            Cell::AwaitState(state) => Some(state),
            _ => None,
        }
    }

    #[inline]
    pub(crate) fn coroutine(&self, value: Value) -> Option<&crate::vm::coroutine::CoroutineState> {
        match self.get(value)? {
            Cell::Coroutine(state) => Some(state),
            _ => None,
        }
    }

    #[inline]
    pub(crate) fn coroutine_mut(
        &mut self,
        value: Value,
    ) -> Option<&mut crate::vm::coroutine::CoroutineState> {
        match self.get_mut(value)? {
            Cell::Coroutine(state) => Some(state),
            _ => None,
        }
    }

    /// `promise`, mutably, with the rare table its reactions and host context live in. A legacy
    /// slot's barrier is applied first, then the slot is borrowed beside the table.
    pub(crate) fn promise_and_rare_mut(
        &mut self,
        value: Value,
    ) -> Option<(&mut PromiseCell, &mut crate::heap::PromiseRareTable)> {
        if let Some(record_id) = value.direct_promise_index() {
            // SAFETY: direct-promise Values name live records; `&mut self` is exclusive.
            let cell = unsafe { self.promise_records.get_live_mut(record_id) };
            return Some((cell, &mut self.promise_rare));
        }
        self.get_mut(value)?;
        let crate::value::HeapReference::LegacySlot(index) = value.heap_reference()? else {
            return None;
        };
        let Cell::Promise(promise) = self.slots.get_mut(index as usize)?.cell.as_mut()? else {
            return None;
        };
        Some((&mut **promise, &mut self.promise_rare))
    }

    /// `promise`, mutably, past the write barrier.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn promise_mut(&mut self, value: Value) -> Option<&mut PromiseCell> {
        if let Some(record_id) = value.direct_promise_index() {
            // SAFETY: direct-promise Values name live records; `&mut self` is exclusive.
            return Some(unsafe { self.promise_records.get_live_mut(record_id) });
        }
        match self.get_mut(value)? {
            Cell::Promise(promise) => Some(promise),
            _ => None,
        }
    }

    /// A function, in its function record (`FunctionRecord`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn function(&self, value: Value) -> Option<&FunctionRecord> {
        let record_id = value.direct_function_index()?;
        // SAFETY: a direct-function Value names an initialized function record.
        Some(unsafe { self.function_records.get_live(record_id) })
    }

    /// `function`, mutably, past the write barrier.
    pub(crate) fn function_mut(&mut self, value: Value) -> Option<&mut FunctionRecord> {
        let record_id = value.direct_function_index()?;
        // SAFETY: direct-function Values name live records; `&mut self` is exclusive.
        Some(unsafe { self.function_records.get_live_mut(record_id) })
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn is_function_value(&self, value: Value) -> bool {
        self.function(value).is_some()
    }

    /// The ArrayBuffer `value`, mutably, for a write of its bytes: bytes hold no heap
    /// reference, so the write passes no write barrier. `None` for any other value.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn buffer_bytes_mut(&mut self, value: Value) -> Option<&mut Cell> {
        self.get_mut_unbarriered(value)
            .filter(|cell| matches!(cell, Cell::ArrayBuffer { .. }))
    }

    /// The object part of an array, function or ordinary builtin, whose own layout a held
    /// read guards (`IcOp::Held`): an array's and a Map's or Set's inline (the receivers of
    /// their methods' reads), the rest out of line.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn held_other_receiver(&self, value: Value) -> Option<&Object> {
        if let Some(array) = self.record_array(value) {
            return Some(array);
        }
        if let Some(record_id) = value.direct_collection_index() {
            // SAFETY: a direct-collection Value names an initialized collection record.
            return Some(&unsafe { self.collection_records.get_live(record_id) }.object);
        }
        self.held_cell_receiver(value)
    }

    /// The object part of a function, inline: the receiver an own read of a function's static
    /// field guards (`CELL_OWN_SITE`); `None` for any other value.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn function_receiver(&self, value: Value) -> Option<&Object> {
        value
            .direct_function_index()
            .and_then(|_| self.function(value))
            .map(|function| &function.object)
    }

    /// `held_other_receiver` of a function, ordinary builtin or typed array. A typed array is held
    /// here though `ordinary_builtin_object` leaves it out: a held read is of its site's one atom,
    /// recorded where the read reached a prototype, which a typed array's numeric key never does
    /// (an integer-indexed object answers it itself), so its hint names a method or accessor.
    #[cold]
    #[inline(never)]
    pub(super) fn held_cell_receiver(&self, value: Value) -> Option<&Object> {
        let function = value
            .direct_function_index()
            .and_then(|_| self.function(value));
        function
            .map(|function| &function.object)
            .or_else(|| self.ordinary_builtin_object(value))
            .or_else(|| match self.get(value)? {
                cell @ Cell::TypedArray { .. } => cell.object(),
                _ => None,
            })
    }

    /// The base of the function record reservation (`NATIVE_FUNCTION_LAYOUT`).
    #[inline]
    pub fn function_record_base(&self) -> Option<*const FunctionRecord> {
        self.function_records.base_ptr()
    }
}
