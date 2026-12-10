//! Allocation of record-space cells: RegExp, functions, await state, Wasm vectors, iterators.
//! Also promises and the slot fallback.

use super::*;

impl Heap {
    /// `alloc(Cell::RegExp { object, meta })` of a fresh RegExp, which owns no payload: the
    /// cell is built in the slot it takes rather than moved through `alloc_cell`'s match.
    #[inline(always)]
    pub(crate) fn alloc_regexp(&mut self, object: Object, meta: std::rc::Rc<RegExpMeta>) -> Value {
        if cfg!(feature = "profile-aggregate") {
            return self.alloc(Cell::RegExp { object, meta });
        }
        self.admit_object_contents(&object);
        self.mark_prototype(object.proto());
        self.charge_payload_allocation(0);
        self.alloc_in_slot_with(self.tracks_young_cells(), false, || Cell::RegExp {
            object,
            meta,
        })
    }

    /// A new function record of `function`, with no payload or external bytes. The function
    /// space holds `FUNCTION_RECORD_CAPACITY` (2^30) records, so a full space is a panic.
    /// Stores `realm` as `function`'s creation realm override. A narrow property run is widened
    /// first: an object with extras may not keep one (`Object::extras_mut`).
    #[inline]
    pub(crate) fn set_function_realm_override(
        &mut self,
        function: &mut FunctionRecord,
        realm: Value,
    ) {
        access::widen_narrow_run(&mut function.object, &mut self.properties);
        function.object.set_function_realm_override(realm);
    }

    #[quench_macros::test_visible]
    pub(crate) fn alloc_function(&mut self, function: FunctionRecord) -> Value {
        self.mark_prototype(function.object.proto());
        self.insert_function_record(function)
    }

    /// `alloc_function` of `function` whose prototype is already flagged as one, as
    /// `alloc_unfilled_object_under_flagged_prototype` allocates an object.
    #[inline]
    pub(crate) fn alloc_function_under_flagged_prototype(
        &mut self,
        function: FunctionRecord,
    ) -> Value {
        debug_assert!(self.prototype_flagged(function.object.proto()));
        self.insert_function_record(function)
    }

    /// A function record of `function`: one allocation, admitted and charged as an object
    /// record is (`alloc_object_record`).
    #[inline(always)]
    pub(super) fn insert_function_record(&mut self, function: FunctionRecord) -> Value {
        #[cfg(feature = "profile-aggregate")]
        let bytes = function.object.allocated_extra_bytes() + size_of::<FunctionRecord>();
        self.admit_object_contents(&function.object);
        let Some(record_id) = self.function_records.bump_id(&mut self.allocated) else {
            panic!("function records exhausted: the function space holds 2^30 records");
        };
        // SAFETY: the id is claimed uninitialized and written whole here, before any safepoint.
        unsafe { self.function_records.record_ptr(record_id).write(function) };
        let value = Value::direct_function(record_id);
        #[cfg(feature = "profile-aggregate")]
        self.profile_record_allocation(CellKind::Function, "function", bytes);
        #[cfg(feature = "profile-memory")]
        self.profile_allocation(value);
        value
    }

    /// `alloc(Cell::Promise(..))` without boxing the promise first: a promise record while
    /// one is free.
    /// `alloc(Cell::AwaitState(..))` without boxing the state first: an await record while
    /// one is free. An await state is internal: no prototype, payload or external bytes.
    pub(crate) fn alloc_await_state(&mut self, state: AwaitState) -> Value {
        if cfg!(feature = "profile-aggregate") {
            return self.alloc(Cell::AwaitState(Box::new(state)));
        }
        self.allocated += 1;
        match self.await_records.try_insert(state) {
            Ok(record_id) => Value::direct_await(record_id),
            Err(state) => {
                self.alloc_in_slot(Cell::AwaitState(Box::new(state)), self.tracks_young_cells())
            }
        }
    }

    /// A Wasm vector of `bytes`: a vector record while one is free, else a slot. A vector is
    /// an immutable leaf with no prototype, payload or external bytes.
    #[inline]
    pub fn alloc_v128(&mut self, bytes: [u8; crate::wasm::V128_BYTES]) -> Value {
        if cfg!(feature = "profile-aggregate") {
            return self.alloc(Cell::WasmV128(bytes));
        }
        self.allocated += 1;
        match self.v128_records.try_insert(bytes) {
            Ok(record_id) => Value::direct_v128(record_id),
            Err(bytes) => self.alloc_in_slot(Cell::WasmV128(bytes), self.tracks_young_cells()),
        }
    }

    /// A Wasm vector's bytes, in its record or in a slot.
    #[inline]
    pub fn v128(&self, value: Value) -> Option<[u8; crate::wasm::V128_BYTES]> {
        if let Some(record_id) = value.direct_v128_index() {
            // SAFETY: a direct-v128 Value names an initialized record.
            return Some(*unsafe { self.v128_records.get_live(record_id) });
        }
        match self.get(value)? {
            Cell::WasmV128(bytes) => Some(*bytes),
            _ => None,
        }
    }

    /// A new iterator record, admitted and charged as an object record is (`alloc_object_record`).
    /// The iterator space holds `ITERATOR_RECORD_CAPACITY` (2^28) records, so a full space is a
    /// panic.
    pub fn alloc_iterator(&mut self, iterator: IteratorRecord) -> Value {
        #[cfg(feature = "profile-aggregate")]
        let bytes = iterator.object.allocated_extra_bytes();
        self.admit_object_contents(&iterator.object);
        self.mark_prototype(iterator.object.proto());
        self.allocated += 1;
        let Ok(record_id) = self.iterator_records.try_insert(iterator) else {
            panic!("iterator records exhausted: the iterator space holds 2^28 records");
        };
        let value = Value::direct_iterator(record_id);
        #[cfg(feature = "profile-aggregate")]
        self.profile_record_allocation(CellKind::Iterator, "iterator", bytes);
        #[cfg(feature = "profile-memory")]
        self.profile_allocation(value);
        value
    }

    /// The aggregate profile's counts for a record allocated without a cell, as `alloc_cell`
    /// counts a cell: its kind, its variant name, and the bytes it owns beyond its slot.
    #[cfg(feature = "profile-aggregate")]
    pub(super) fn profile_record_allocation(
        &mut self,
        kind: CellKind,
        variant: &'static str,
        bytes: usize,
    ) {
        self.gc_profile.aggregate.allocated_kinds[kind as usize] += 1;
        *self.allocated_variants.entry(variant).or_default() += 1;
        self.gc_profile.aggregate.allocated_payload_bytes[kind as usize] += bytes as u64;
        self.gc_profile.aggregate.allocated_size_buckets[kind as usize]
            [crate::profile::size_bucket(bytes)] += 1;
    }

    /// Allocates `record`, an object kind with its own record space: admitted and charged as one
    /// allocation with no payload or external bytes, inserted by `insert` (its handle `direct`),
    /// or as the legacy `cell` where the space is full or allocations are being profiled.
    #[inline(always)]
    pub(super) fn alloc_object_record<T>(
        &mut self,
        record: T,
        object: impl Fn(&T) -> &Object,
        insert: impl FnOnce(&mut Self, T) -> Result<u32, T>,
        direct: impl FnOnce(u32) -> Value,
        cell: impl FnOnce(T) -> Cell,
    ) -> Value {
        if cfg!(feature = "profile-aggregate") {
            return self.alloc(cell(record));
        }
        self.admit_object_contents(object(&record));
        self.mark_prototype(object(&record).proto());
        self.allocated += 1;
        match insert(self, record) {
            Ok(record_id) => {
                let value = direct(record_id);
                #[cfg(feature = "profile-memory")]
                self.profile_allocation(value);
                value
            }
            Err(record) => self.alloc_in_slot(cell(record), self.tracks_young_cells()),
        }
    }

    /// Allocations per cell variant.
    #[cfg(feature = "profile-aggregate")]
    #[inline]
    pub(crate) fn allocated_variants(&self) -> &std::collections::BTreeMap<&'static str, u64> {
        &self.allocated_variants
    }

    #[inline]
    pub(crate) fn alloc_promise(&mut self, promise: PromiseCell) -> Value {
        self.alloc_object_record(
            promise,
            |promise| &promise.object,
            |heap, promise| heap.promise_records.try_insert(promise),
            Value::direct_promise,
            |promise| Cell::Promise(Box::new(promise)),
        )
    }

    /// The slot part of `alloc`, for a cell no record space takes.
    #[inline]
    pub(super) fn alloc_in_slot(&mut self, cell: Cell, track_young: bool) -> Value {
        let weak = cell.has_weak_entries();
        self.alloc_in_slot_with(track_young, weak, || cell)
    }

    /// `alloc_in_slot` of the cell `cell` makes, which a reused slot receives in place.
    #[inline(always)]
    pub(super) fn alloc_in_slot_with(
        &mut self,
        track_young: bool,
        weak: bool,
        cell: impl FnOnce() -> Cell,
    ) -> Value {
        let Some(slot) = self.take_free_slot() else {
            return self.alloc_in_new_slot(cell(), track_young, weak);
        };
        let index = slot as u32;
        self.slots.get_mut(slot).unwrap().cell = Some(cell());
        // A claimed slot is young already (`refill_bump`).
        if !track_young {
            self.young
                .remove_word(slot / u64::BITS as usize, 1 << (slot % u64::BITS as usize));
        }
        if weak {
            self.young_weak.push(index);
            self.weak_cells.push(index);
        }
        #[cfg(feature = "profile-memory")]
        self.profile_allocation(Value::heap(index));
        Value::heap(index)
    }

    /// A free slot's index, claimed and young: the highest of the claimed word's
    /// (`bump_bits`), else of a word newly claimed.
    #[inline(always)]
    pub(super) fn take_free_slot(&mut self) -> Option<usize> {
        let bits = self.bump_bits;
        if bits != 0 {
            let bit = (u64::BITS - 1 - bits.leading_zeros()) as usize;
            self.bump_bits = bits & !(1 << bit);
            self.free_slots -= 1;
            return Some(self.bump_base + bit);
        }
        self.refill_bump()
    }

    /// Claims the free slots of the highest word of the last slab with one, makes them young
    /// in one word operation, and takes the highest. Allocations then cost a bit scan, not a
    /// free-list pop and a young insert each (BigInt sums, closures, environments).
    #[inline(never)]
    pub(super) fn refill_bump(&mut self) -> Option<usize> {
        while let Some(slab) = self.free_slabs.last().copied() {
            let slab_index = slab as usize;
            let Some((word, bits)) = self.free_by_slab[slab_index].pop_word() else {
                self.free_slabs.pop();
                continue;
            };
            // Claimed slots stay counted free until taken.
            self.free_slots -= 1;
            if self.free_by_slab[slab_index].is_empty() {
                self.free_slabs.pop();
            }
            let base = slab_index * SLOTS_PER_SLAB + word * u64::BITS as usize;
            self.young.insert_word(base / u64::BITS as usize, bits);
            let bit = (u64::BITS - 1 - bits.leading_zeros()) as usize;
            self.bump_bits = bits & !(1 << bit);
            self.bump_base = base;
            return Some(base + bit);
        }
        None
    }

    /// Hands the claimed slots no allocation took back to the free list, not young, before a
    /// collection marks or sweeps: a sweep must not count free slots as young deaths.
    pub(crate) fn retire_bump(&mut self) {
        let bits = std::mem::take(&mut self.bump_bits);
        if bits == 0 {
            return;
        }
        self.young
            .remove_word(self.bump_base / u64::BITS as usize, bits);
        let slab = self.bump_base / SLOTS_PER_SLAB;
        if self.free_by_slab[slab].is_empty() {
            self.free_slabs.push(slab as u32);
        }
        self.free_by_slab[slab]
            .insert_word((self.bump_base % SLOTS_PER_SLAB) / u64::BITS as usize, bits);
    }

    /// `alloc_in_slot` when no slot is free: a new one past the last.
    #[inline(never)]
    pub(super) fn alloc_in_new_slot(&mut self, cell: Cell, track_young: bool, weak: bool) -> Value {
        let index = self.slots.len();
        self.slots.push(Slot { cell: Some(cell) });
        let slab = index / SLOTS_PER_SLAB;
        if self.free_by_slab.len() == slab {
            self.free_by_slab.push(FreeSlotBitmap::default());
        }
        #[cfg(feature = "profile-memory")]
        self.profile_allocation(Value::heap(index as u32));
        if slot_bit(index).0 == self.marks.len() {
            self.marks.push(AtomicU64::new(0));
        }
        if track_young {
            self.young.insert(index);
        }
        if weak {
            self.young_weak.push(index as u32);
            self.weak_cells.push(index as u32);
        }
        Value::heap(index as u32)
    }
}
