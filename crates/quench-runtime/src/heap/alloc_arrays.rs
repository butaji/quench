//! Array allocation: literal, hole and filled arrays, young runs, payload charges.

use super::*;

impl Heap {
    /// Retires the proofs that read `array`'s elements, when it is a watched prototype.
    #[inline]
    pub(super) fn note_prototype_elements(&self, array: Value) {
        if let Some(object) = self.object(array) {
            object.note_prototype_elements_change();
        }
    }

    /// Allocates `cell`. A cell is never an array: an array takes its record (`alloc_array`).
    #[inline(always)]
    pub fn alloc(&mut self, cell: Cell) -> Value {
        self.alloc_cell(cell)
    }

    /// A new array record of `object`, admitted and charged as any allocation (its element
    /// storage through `charge_payload_allocation`). The array space holds
    /// `ARRAY_RECORD_CAPACITY` (2^30) records, so a full space is a panic.
    #[inline(always)]
    pub fn alloc_array(&mut self, object: ArrayObject) -> Value {
        let prototype = object.proto();
        self.admit_object_contents(&object);
        self.alloc_admitted_array(object, prototype)
    }

    /// `alloc_array` of a fresh array (`ArrayObject::fresh`) of `prototype` and `elements`,
    /// with the prototype as given rather than decoded back from the header.
    #[inline(always)]
    pub(crate) fn alloc_fresh_array(&mut self, prototype: Value, elements: ArrayElements) -> Value {
        let object = ArrayObject::fresh(prototype, elements);
        self.alloc_admitted_array(object, prototype)
    }

    #[inline]
    pub(crate) fn alloc_fresh_inline_array(
        &mut self,
        prototype: Value,
        elements: [Value; crate::staged::object_encoding::INLINE_PROPERTY_COUNT],
        one_based: bool,
    ) -> Option<Value> {
        let object = ArrayObject::fresh_inline(prototype, elements, one_based)?;
        Some(self.alloc_admitted_array(object, prototype))
    }

    /// Places `object` in the array space once its slots are in the slot-type ledger: a fresh
    /// array (`ArrayObject::fresh`) has none to note, and `alloc_array` admitted the named
    /// properties of any other (an arguments object's) first.
    #[inline(always)]
    pub(super) fn alloc_admitted_array(&mut self, object: ArrayObject, prototype: Value) -> Value {
        self.mark_prototype(prototype);
        self.charge_array_payload(array_payload_bytes(&object));
        #[cfg(feature = "profile-aggregate")]
        let bytes = object.allocated_extra_bytes()
            + object
                .elements_if_backed()
                .map_or(0, |elements| elements.capacity() * size_of::<Value>());
        let Some(record_id) = self.array_records.bump_id(&mut self.allocated) else {
            panic!("array records exhausted: the array space holds 2^30 records");
        };
        // SAFETY: the id is claimed uninitialized and written whole here, before any safepoint.
        unsafe { self.array_records.record_ptr(record_id).write(object) };
        let value = Value::direct_array(record_id);
        #[cfg(feature = "profile-aggregate")]
        self.profile_record_allocation(CellKind::Array, "array", bytes);
        #[cfg(feature = "profile-memory")]
        self.profile_allocation(value);
        value
    }

    /// A young run for the `len` elements of an array record the caller makes before any
    /// collection (`ValueArena::young_elements`, `ArrayElements::young`).
    #[inline(always)]
    pub(crate) fn young_elements(&mut self, len: usize) -> Option<std::ptr::NonNull<Value>> {
        self.properties.young_elements(len)
    }

    /// A new array of `prototype`, with no properties, of the `len` elements `element` gives
    /// for each index, which a young run holds where it can (`ValueArena::young_elements`).
    #[inline(always)]
    pub(crate) fn alloc_literal_array(
        &mut self,
        prototype: Value,
        len: usize,
        element: impl FnMut(usize) -> Value,
    ) -> Value {
        let elements = match self.properties.young_elements(len) {
            // SAFETY: the run is the nursery's and nothing else's; the record follows at once.
            Some(run) => unsafe { ArrayElements::young(run, len, element) },
            None => ArrayElements::from_fn(len, element),
        };
        let object = ArrayObject::fresh(prototype, elements);
        self.alloc_admitted_array(object, prototype)
    }

    /// A new array of `prototype` holding `len` holes as a double backing
    /// (`ArrayElements::double_holes`): `new Array(len)`, whose Numbers then store and load as
    /// their own bits. A hole reads `undefined` still, and a value that is no Number widens
    /// the backing once (`ArrayElements::make_mut`).
    #[inline(always)]
    pub(crate) fn alloc_holes_array(&mut self, prototype: Value, len: usize) -> Value {
        let elements = ArrayElements::double_holes(len);
        let object = ArrayObject::fresh(prototype, elements);
        self.alloc_admitted_array(object, prototype)
    }

    /// `alloc_literal_array` of `len` copies of `value`, whose fallback is one slice-filled
    /// allocation (`ArrayElements::filled`) rather than a per-element closure.
    #[inline(always)]
    pub(crate) fn alloc_filled_array(
        &mut self,
        prototype: Value,
        len: usize,
        value: Value,
    ) -> Value {
        let elements = match self.properties.young_elements(len) {
            // SAFETY: the run is the nursery's and nothing else's; the record follows at once.
            Some(run) => unsafe { ArrayElements::young(run, len, |_| value) },
            None => ArrayElements::filled(len, value),
        };
        let object = ArrayObject::fresh(prototype, elements);
        self.alloc_admitted_array(object, prototype)
    }

    /// A new array of `prototype`, with no properties, whose elements are the values of `parts`
    /// in order, copied once into a young run where one is free (`alloc_literal_array`), else
    /// into one allocation of the total length.
    #[inline(always)]
    pub(crate) fn alloc_literal_array_from_parts(
        &mut self,
        prototype: Value,
        parts: &[&[Value]],
    ) -> Value {
        let len: usize = parts.iter().map(|part| part.len()).sum();
        let elements = match self.properties.young_elements(len) {
            // SAFETY: the run is the nursery's and nothing else's; the record follows at once.
            Some(run) => unsafe { ArrayElements::young_from_parts(run, parts) },
            None => ArrayElements::from_parts(parts),
        };
        let object = ArrayObject::fresh(prototype, elements);
        self.alloc_admitted_array(object, prototype)
    }

    /// The allocation ledger's charge for one cell owning `payload` bytes beyond its slot, of
    /// which `external` are external buffers.
    #[inline(always)]
    pub(super) fn charge_allocation(&mut self, payload: usize, external: usize) {
        self.charge_payload_allocation(payload);
        self.charge_external_growth(external);
    }

    /// `charge_allocation` of a cell that owns no external buffer, as an array.
    #[inline(always)]
    pub(super) fn charge_payload_allocation(&mut self, payload: usize) {
        self.charge_materialized_text();
        let weight = 1 + payload / payload_unit();
        self.payload_bytes = self.payload_bytes.saturating_add(payload);
        self.allocated += weight;
    }

    /// The payload charge of an array record: its record's own unit is charged with its run
    /// (`RecordSpace::bump_id`), so only the payload weight moves per allocation.
    #[inline(always)]
    pub(super) fn charge_array_payload(&mut self, payload: usize) {
        self.charge_materialized_text();
        self.payload_bytes = self.payload_bytes.saturating_add(payload);
        self.allocated += payload / payload_unit();
    }

    pub(super) fn alloc_cell(&mut self, cell: Cell) -> Value {
        if let Some(object) = cell.object() {
            self.admit_object_contents(object);
            self.mark_prototype(object.proto());
        }
        #[cfg(feature = "profile-aggregate")]
        {
            let kind = Self::cell_kind(&cell) as usize;
            let bytes = Self::cell_payload_bytes(&cell);
            self.gc_profile.allocated_kinds[kind] += 1;
            *self
                .allocated_variants
                .entry(cell.profile_variant_name())
                .or_default() += 1;
            self.gc_profile.allocated_payload_bytes[kind] += bytes as u64;
            self.gc_profile.allocated_size_buckets[kind][crate::profile::size_bucket(bytes)] += 1;
        }
        self.charge_allocation(cell.payload_bytes(), cell.external_bytes());
        let track_young = self.tracks_young_cells();
        let cell = match cell {
            Cell::Promise(promise) => match self.promise_records.try_insert(*promise) {
                Ok(record_id) => {
                    let value = Value::direct_promise(record_id);
                    #[cfg(feature = "profile-memory")]
                    self.profile_allocation(value);
                    return value;
                }
                Err(promise) => Cell::Promise(Box::new(promise)),
            },
            Cell::AwaitState(state) => match self.await_records.try_insert(*state) {
                Ok(record_id) => return Value::direct_await(record_id),
                Err(state) => Cell::AwaitState(Box::new(state)),
            },
            cell => cell,
        };
        self.alloc_slotted(cell, track_young)
    }

    /// `cell` in a legacy slot; a typed array or a DataView also joins the table native code reads its views from.
    #[inline]
    pub(super) fn alloc_slotted(&mut self, cell: Cell, track_young: bool) -> Value {
        let typed = cell.is_buffer_view();
        let value = self.alloc_in_slot(cell, track_young);
        if typed {
            self.register_typed_view(value);
        }
        value
    }

    /// Names the record of the typed array or DataView just allocated at `value` in the table native code reads.
    pub(super) fn register_typed_view(&mut self, value: Value) {
        let Some(index) = value.legacy_heap_index() else {
            return;
        };
        match self
            .slots
            .get_mut(index as usize)
            .and_then(|slot| slot.cell.as_mut())
        {
            Some(Cell::TypedArray { object, .. } | Cell::DataView { object, .. }) => {
                self.typed_views.register(index, &mut object.native)
            }
            _ => {}
        }
    }

    /// The directory of the typed array view record pages by legacy slot and its page count
    /// (`NATIVE_TYPED_ARRAY_LAYOUT`): read an entry from a current live typed array's slot
    /// index, finish before any VM safepoint, which an allocation may move the directory at.
    #[inline]
    pub fn typed_view_directory(&self) -> (*const usize, usize) {
        self.typed_views.directory()
    }

    /// `alloc(Cell::BigInt(value))` without the dispatch on the cell's kind: a BigInt has no
    /// prototype, payload or external bytes, so its weight is one allocation.
    #[inline(always)]
    pub(crate) fn alloc_bigint(&mut self, value: crate::bigint::JsBigInt) -> Value {
        if cfg!(feature = "profile-aggregate") {
            return self.alloc(Cell::BigInt(value));
        }
        self.allocated += 1;
        // A BigInt holds no weak entries.
        self.alloc_in_slot_with(self.tracks_young_cells(), false, || Cell::BigInt(value))
    }

    /// `alloc(Cell::ExactInt64(value))` without dispatch on cell kind.
    #[inline]
    pub(crate) fn alloc_exact_int64(&mut self, value: i64) -> Value {
        if cfg!(feature = "profile-aggregate") {
            return self.alloc(Cell::ExactInt64(value));
        }
        self.allocated += 1;
        self.alloc_in_slot_with(self.tracks_young_cells(), false, || {
            Cell::ExactInt64(value)
        })
    }
}
