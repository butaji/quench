//! Object allocation: environments, header and planned-shape objects, claimed prototypes.

use super::*;
use quench_edge::class_of;

impl Heap {
    /// An environment record over `slots`, its run in the environment arena (`EnvironmentRuns`), which
    /// the record names by id. An environment's weight is one allocation: it has no prototype, payload
    /// or external bytes. Returns the record's value and its run.
    pub fn alloc_environment(
        &mut self,
        parent: Value,
        function: u32,
        slots: EnvironmentRun,
        scope: EnvironmentScopeRef,
    ) -> (Value, EnvironmentRun) {
        let Some(record_id) = self.environment_records.bump_id(&mut self.allocated) else {
            panic!("environment records exhausted");
        };
        // SAFETY: the id is claimed uninitialized and written whole here, before any safepoint.
        unsafe {
            self.environment_records
                .record_ptr(record_id)
                .write(EnvironmentRecord {
                    parent,
                    function,
                    slots,
                    scope,
                })
        };
        (Value::direct_environment(record_id), slots)
    }

    /// `alloc_environment` over a new run of `values`, owned (`EnvironmentRuns::copy_from_values`).
    pub fn alloc_environment_values(
        &mut self,
        parent: Value,
        function: u32,
        values: impl ExactSizeIterator<Item = Value>,
        scope: EnvironmentScopeRef,
    ) -> (Value, EnvironmentRun) {
        let slots = self.environment_runs.copy_from_values(values);
        self.alloc_environment(parent, function, slots, scope)
    }

    /// An ordinary object's allocation: its prototype marked, its values admitted, and its record
    /// inserted by `insert_object_record`, with no dispatch on a cell's kind (there is no object cell).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn alloc_object(&mut self, object: Object) -> Value {
        let prototype = object.proto();
        self.alloc_object_of(object, prototype)
    }

    /// `alloc_object_with_properties` of a planned object: `header`, derived once for
    /// `prototype` and an inline shape (`InlineObjectHeader::of`), and its `inline` values.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn alloc_object_from_header(
        &mut self,
        header: InlineObjectHeader,
        prototype: Value,
        inline: [Value; INLINE_PROPERTY_COUNT],
    ) -> Value {
        let Some(object) = Object::from_inline_header(header, inline) else {
            return self.alloc_object_with_properties_of_header(header, prototype, inline);
        };
        debug_assert!(object.proto() == prototype);
        self.alloc_object_of(object, prototype)
    }

    /// `alloc_object_with_properties` of an object whose values outgrow its inline slots, or
    /// that they cannot hold: `header`, derived for `prototype` and an arena shape
    /// (`InlineObjectHeader::of_run`), over a new run of the first `len` of `values`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn alloc_object_from_run_header<const N: usize>(
        &mut self,
        header: InlineObjectHeader,
        prototype: Value,
        values: &[Value; N],
        len: usize,
    ) -> Value {
        self.properties.assert_shape_length(header.shape(), len);
        match self.properties.young_run_padded(values, len) {
            Some(start) => self.alloc_object_of(Object::from_run_header(header, start), prototype),
            None => self.alloc_object_with_properties(prototype, header.shape(), &values[..len]),
        }
    }

    /// `alloc_object_from_header` of values the payload word cannot hold: arena storage.
    #[cold]
    pub(super) fn alloc_object_with_properties_of_header(
        &mut self,
        header: InlineObjectHeader,
        prototype: Value,
        inline: [Value; INLINE_PROPERTY_COUNT],
    ) -> Value {
        let shape = header.shape();
        let length = self
            .properties
            .len(ValueVec::inline_property_storage(shape));
        self.alloc_object_with_properties(prototype, shape, &inline[..length])
    }

    /// `alloc_object` of `object`, whose prototype is `prototype`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn alloc_object_of(&mut self, object: Object, prototype: Value) -> Value {
        self.mark_prototype(prototype);
        self.admit_object_contents(&object);
        self.insert_object_record(object)
    }

    /// `alloc_object` of an object of `header` (inline storage), whose prototype is already
    /// flagged as one (`Object::was_used_as_prototype`), as a recorded closure's are
    /// (`Vm::closure_of_template`), so it needs no marking, and whose slots hold `undefined` until stores fill them (`fill_new_object_slot`), which
    /// record their values' representations: the placeholders record none.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn alloc_unfilled_object_under_flagged_prototype(
        &mut self,
        header: InlineObjectHeader,
    ) -> Value {
        let object = Object::from_inline_header(header, [Value::UNDEFINED; INLINE_PROPERTY_COUNT])
            .expect("undefined is narrow");
        debug_assert!(self.prototype_flagged(object.proto()));
        self.insert_object_record(object)
    }

    /// `alloc_unfilled_object_under_flagged_prototype` of an object whose first slot holds
    /// `first` from the start, admitted; `None` where the header cannot hold it inline.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn alloc_object_under_flagged_prototype_with_first(
        &mut self,
        header: InlineObjectHeader,
        first: Value,
    ) -> Option<Value> {
        let mut inline = [Value::UNDEFINED; INLINE_PROPERTY_COUNT];
        inline[0] = first;
        let object = Object::from_inline_header(header, inline)?;
        debug_assert!(self.prototype_flagged(object.proto()));
        self.admit_object_contents(&object);
        Some(self.insert_object_record(object))
    }

    /// A function record claimed before its function exists, as the value that names it, for
    /// a closure whose `.prototype` names the closure from its creation: written by
    /// `fill_claimed_function_record` before any collection. `None` where the claim would
    /// take the record space's slow path.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn claim_function_record(&mut self) -> Option<Value> {
        if let Some(id) = self.function_records.cursor_take() {
            return Some(Value::direct_function(id));
        }
        let id = self.function_records.claim_uninit_quick()?;
        self.allocated += 1;
        Some(Value::direct_function(id))
    }

    /// `alloc_function_under_flagged_prototype` of `function` into the record `claimed`
    /// (`claim_function_record`) names.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn fill_claimed_function_record(
        &mut self,
        claimed: Value,
        function: FunctionRecord,
    ) {
        debug_assert!(self.prototype_flagged(function.object.proto()));
        let id = claimed
            .direct_function_index()
            .expect("a claimed function record");
        self.admit_object_contents(&function.object);
        // SAFETY: the claim made the id occupied with its record uninitialized, written once here.
        unsafe { self.function_records.record_ptr(id).write(function) };
    }

    /// An object of the run header `header` (`InlineObjectHeader::of_run`) over a new young
    /// run of the first `len` of `values` (the rest `undefined`), for a function record
    /// (`YoungOwner::Function`), not yet allocated; `None` when the nursery has no run for it.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn finished_run_object<const N: usize>(
        &mut self,
        header: InlineObjectHeader,
        values: &[Value; N],
        len: usize,
    ) -> Option<Object> {
        self.properties.assert_shape_length(header.shape(), len);
        let start = self.properties.young_run_padded(values, len)?;
        self.flags.set(HeapFlags::YOUNG_FUNCTION_RUNS, true);
        Some(Object::from_run_header(header, start))
    }

    /// `property_set` of slot `slot` of `object`, an object record allocated with inline
    /// storage since the last allocation that could collect, whose slot holds `undefined`:
    /// the barrier and the slot's recorded representation as for any store, and the narrow
    /// store into the payload word without the general path's tests.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn fill_new_object_slot(&mut self, object: Value, slot: usize, value: Value) {
        let Some(record_id) = object.direct_object_index() else {
            return self.property_set(object, slot, value);
        };
        let referent = self.record_stored_referent(record_id, slot, value);
        let Self {
            object_records,
            properties,
            extras_arena,
            element_arena,
            ..
        } = &mut *self;
        // SAFETY: direct-object Values name live records; `&mut self` is exclusive.
        let data = unsafe { object_records.get_live_mut_storing(record_id, value) };
        let class = class_of(value.to_bits());
        if !data.properties(extras_arena).has_inline_property_storage()
            || !data.store_inline_narrow(extras_arena, element_arena, slot, &class)
        {
            return self.property_set(object, slot, value);
        }
        if properties.tracks() {
            let shape = data.exact_shape();
            if shape == data.shape() {
                properties.note_slot_class(shape, slot, &class, referent);
            }
        }
    }

    /// Whether `prototype` names no object or one flagged as a prototype, as
    /// `mark_new_prototype` leaves it.
    #[inline]
    pub(super) fn prototype_flagged(&self, prototype: Value) -> bool {
        self.object(prototype)
            .is_none_or(|object| object.was_used_as_prototype(&self.extras_arena))
    }

    /// The record of `object`, an ordinary object's only allocation, charged as one allocation
    /// with no payload or external bytes (`allocated += 1` only). The caller admits the
    /// object's initial values (`admit_object_contents`) and marks its prototype, or leaves them
    /// as they are where placeholders must record nothing. The object record space holds
    /// `OBJECT_RECORD_CAPACITY` (2^30) records, so a full space is a panic; no legacy slot takes
    /// an object.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn insert_object_record(&mut self, object: Object) -> Value {
        // An object owns no payload or external bytes: its record is the whole charge, made
        // with its cursor run (`RecordSpace::bump_id`), with no `charge_allocation` on the hot path.
        let Some(record_id) = self.object_records.bump_id(&mut self.allocated) else {
            panic!("object records exhausted: the object space holds 2^30 records");
        };
        // SAFETY: the id is claimed uninitialized and written whole here, before any safepoint.
        unsafe { self.object_records.record_ptr(record_id).write(object) };
        Value::direct_object(record_id)
    }

    /// Admit initial named properties before any object-bearing cell or record
    /// becomes visible. Generic and dedicated publishers share the live-slot reader.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn admit_object_contents(&mut self, object: &Object) {
        if self.properties.tracks() {
            let stage = crate::staged::Concrete::reading(self);
            join_object_slot_values(object, &mut self.properties, &self.object_records, stage);
        }
    }
}

impl Heap {

    /// Frees the object record `id` now, as the sweep frees a dead one: its storage released, its id reusable.
    /// `false` where `id` is not an occupied object record.
    pub(crate) fn release_object_record(&mut self, id: u32) -> bool {
        debug_assert!(!self.static_records.contains(id as usize));
        // A carried owner is the object's own value: it names the record it frees, so it leaves the carried set.
        self.carried_owners.retain(|owner| owner.direct_object_index() != Some(id));
        let Self {
            object_records,
            properties,
            extras_arena,
            element_arena,
            ..
        } = self;
        object_records.release_occupied(id, |_, object| {
            object.release_storage(properties, extras_arena, element_arena);
            true
        })
    }
}
