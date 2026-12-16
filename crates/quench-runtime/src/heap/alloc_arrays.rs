//! Array allocation: literal, hole and filled arrays, young runs, payload charges.

use super::*;

impl Heap {
    /// Retires the proofs that read `array`'s elements, when it is a watched prototype.
    #[inline]
    pub(super) fn note_prototype_elements(&self, array: Value) {
        if let Some(object) = self.object(array) {
            object.note_prototype_elements_change(&self.extras_arena);
        }
    }

    /// Allocates `cell`. A cell is never an array: an array takes its record (`alloc_array`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn alloc(&mut self, cell: Cell) -> Value {
        self.alloc_cell(cell)
    }

    /// A new array record of `object`, admitted and charged as any allocation (its element
    /// storage through `charge_payload_allocation`). The array space holds
    /// `ARRAY_RECORD_CAPACITY` (2^30) records, so a full space is a panic.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn alloc_array(&mut self, object: ArrayObject) -> Value {
        let prototype = object.proto();
        self.admit_object_contents(&object);
        self.alloc_admitted_array(object, prototype)
    }

    /// The error object `proto` names, allocated with its extras (`Object::error`).
    pub(crate) fn alloc_error_object(&mut self, proto: Value) -> Value {
        let object = Object::error(proto, &mut self.extras_arena, &mut self.element_arena);
        self.alloc_object(object)
    }

    /// A new array of `values`, copied into a run of its own, of the object `Object::new(prototype)`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn alloc_array_of(&mut self, prototype: Value, values: &[Value]) -> Value {
        let elements = ArrayElements::from_slice(&mut self.element_arena, values);
        self.alloc_new_array(Object::new(prototype), elements)
    }

    /// `alloc_array` of `ArrayObject::new(object, elements)`, with the object's extras taken from the arena.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn alloc_new_array(&mut self, object: Object, elements: ArrayElements) -> Value {
        let array = self.new_array(object, elements);
        self.alloc_array(array)
    }

    /// `ArrayObject::new` of `object` and `elements`, with the arenas this heap owns.
    pub(crate) fn new_array(&mut self, object: Object, elements: ArrayElements) -> ArrayObject {
        ArrayObject::new(object, elements, &mut self.extras_arena, &mut self.element_arena)
    }

    /// `ArrayObject::fresh` of `prototype` and `elements`, with the arenas this heap owns.
    pub(crate) fn fresh_array(&mut self, prototype: Value, elements: ArrayElements) -> ArrayObject {
        ArrayObject::fresh(prototype, elements, &mut self.extras_arena, &mut self.element_arena)
    }

    /// `alloc_array` of a fresh array (`ArrayObject::fresh`) of `prototype` and `elements`,
    /// with the prototype as given rather than decoded back from the header.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn alloc_fresh_array(&mut self, prototype: Value, elements: ArrayElements) -> Value {
        let object = self.fresh_array(prototype, elements);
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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn alloc_admitted_array(&mut self, object: ArrayObject, prototype: Value) -> Value {
        self.mark_prototype(prototype);
        let bytes = array_payload_bytes(&object, &self.extras_arena, &self.element_arena);
        self.charge_array_payload(bytes);
        let Some(record_id) = self.array_records.bump_id(&mut self.allocated) else {
            panic!("array records exhausted: the array space holds 2^30 records");
        };
        // SAFETY: the id is claimed uninitialized and written whole here, before any safepoint.
        unsafe { self.array_records.record_ptr(record_id).write(object) };
        Value::direct_array(record_id)
    }

    /// A new array of `prototype`, with no properties, of the `len` elements `element` gives
    /// for each index, as a young run (`ArrayElements::young`) until a write or a collection
    /// makes it the array's own.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn alloc_literal_array(
        &mut self,
        prototype: Value,
        len: usize,
        element: impl FnMut(usize) -> Value,
    ) -> Value {
        // A young run is the element arena's; the array record follows before any collection.
        let elements = if len == 0 {
            ArrayElements::from_fn(&mut self.element_arena, 0, element)
        } else {
            ArrayElements::young(&mut self.element_arena, len, element)
        };
        let object = self.fresh_array(prototype, elements);
        self.alloc_admitted_array(object, prototype)
    }

    /// A new array of `prototype` holding `len` holes as a double backing
    /// (`ArrayElements::double_holes`): `new Array(len)`, whose Numbers then store and load as
    /// their own bits. A hole reads `undefined` still, and a value that is no Number widens
    /// the backing once (`ArrayElements::make_mut`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn alloc_holes_array(&mut self, prototype: Value, len: usize) -> Value {
        let elements = ArrayElements::double_holes(&mut self.element_arena, len);
        let object = self.fresh_array(prototype, elements);
        self.alloc_admitted_array(object, prototype)
    }

    /// A new array of `prototype`, with no properties, whose elements are the values of `parts`
    /// in order, copied once into a young run (`ArrayElements::young_from_parts`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn alloc_literal_array_from_parts(
        &mut self,
        prototype: Value,
        parts: &[&[Value]],
    ) -> Value {
        let len: usize = parts.iter().map(|part| part.len()).sum();
        let elements = if len == 0 {
            ArrayElements::from_parts(&mut self.element_arena, parts)
        } else {
            ArrayElements::young_from_parts(&mut self.element_arena, parts)
        };
        let object = self.fresh_array(prototype, elements);
        self.alloc_admitted_array(object, prototype)
    }

    /// The allocation ledger's charge for one cell owning `payload` bytes beyond its slot, of
    /// which `external` are external buffers.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn charge_allocation(&mut self, payload: usize, external: usize) {
        self.charge_payload_allocation(payload);
        self.charge_external_growth(external);
    }

    /// `charge_allocation` of a cell that owns no external buffer, as an array.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn charge_payload_allocation(&mut self, payload: usize) {
        self.charge_materialized_text();
        let weight = 1 + payload / payload_unit();
        self.payload_bytes = self.payload_bytes.saturating_add(payload);
        self.allocated += weight;
    }

    /// The payload charge of an array record: its record's own unit is charged with its run
    /// (`RecordSpace::bump_id`), so only the payload weight moves per allocation.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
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
        self.charge_allocation(cell.payload_bytes(), cell.external_bytes());
        let track_young = self.tracks_young_cells();
        let cell = match cell {
            Cell::Promise(promise) => match self.promise_records.try_insert(*promise) {
                Ok(record_id) => {
                    return Value::direct_promise(record_id);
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
        if let Some(Cell::TypedArray { object, .. } | Cell::DataView { object, .. }) = self
            .slots
            .get_mut(index as usize)
            .and_then(|slot| slot.cell.as_mut())
        {
            self.typed_views.register(index, &mut object.native)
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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn alloc_bigint(&mut self, value: crate::bigint::JsBigInt) -> Value {
        self.allocated += 1;
        // A BigInt holds no weak entries.
        self.alloc_in_slot_with(self.tracks_young_cells(), false, || Cell::BigInt(value))
    }

    /// `alloc(Cell::ExactInt64(value))` without dispatch on cell kind.
    #[inline]
    pub(crate) fn alloc_exact_int64(&mut self, value: i64) -> Value {
        self.allocated += 1;
        self.alloc_in_slot_with(self.tracks_young_cells(), false, || Cell::ExactInt64(value))
    }
}
