//! Objects with their initial properties, the property shapes they register, and the narrowing of their runs.

use super::*;
use quench_edge::ShapeId;

impl Heap {
    /// `alloc_object` of `Object::with_property_storage`, with the object's extras taken from the arena.
    pub(crate) fn alloc_object_with_storage(
        &mut self,
        proto: Value,
        properties: ValueVec,
        inline: [Value; INLINE_PROPERTY_COUNT],
    ) -> Value {
        let object = self.object_with_storage(proto, properties, inline);
        self.alloc_object(object)
    }

    /// `Object::with_property_storage`, with the extras arena this heap owns.
    pub(crate) fn object_with_storage(
        &mut self,
        proto: Value,
        properties: ValueVec,
        inline: [Value; INLINE_PROPERTY_COUNT],
    ) -> Object {
        Object::with_property_storage(proto, properties, inline, &mut self.extras_arena, &mut self.element_arena)
    }

    /// Inline into the literal-pair paths (`Vm::object_pair`): as a call, its frame cost ~21
    /// Ir of the ~120 an allocation took.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn alloc_object_pair(
        &mut self,
        proto: Value,
        shape: ShapeId,
        first: Value,
        second: Value,
    ) -> Value {
        if let Some(object) = Object::with_inline_values(proto, shape, &[first, second]) {
            return self.alloc_object(object);
        }
        // Values the inline slots cannot hold take a run of the smallest class, as a planned
        // receiver's do (`alloc_object_from_run_header`).
        let padded = [first, second, Value::UNDEFINED, Value::UNDEFINED];
        let header = InlineObjectHeader::of_run(proto, shape);
        self.alloc_object_from_run_header(
            header,
            proto,
            &padded,
            INLINE_PROPERTY_COUNT,
        )
    }
    pub fn alloc_object_with_properties(
        &mut self,
        proto: Value,
        shape: ShapeId,
        values: &[Value],
    ) -> Value {
        self.properties.assert_shape_length(shape, values.len());
        if values.len() <= INLINE_PROPERTY_COUNT
            && let Some(object) = Object::with_inline_values(proto, shape, values)
        {
            return self.alloc_object(object);
        }
        let properties = self.properties.with_values(shape, values);
        self.alloc_object_with_storage(
            proto,
            properties,
            [Value::UNDEFINED; INLINE_PROPERTY_COUNT],
        )
    }
    /// A retained record has the same arena lifetime as a record grown by
    /// ordinary property adds. Its fields are already bound to the final
    /// header. Only dictionary storage carries its own layout bit.
    pub(crate) fn alloc_retained_record(
        &mut self,
        header: InlineObjectHeader,
        prototype: Value,
        values: &[Value],
    ) -> Value {
        debug_assert!(values.len() > INLINE_PROPERTY_COUNT);
        let storage = self.properties.with_values(header.shape(), values);
        if storage.is_dictionary() {
            return self.alloc_object_with_storage(
                prototype,
                storage,
                [Value::UNDEFINED; INLINE_PROPERTY_COUNT],
            );
        }
        let (start, _) = storage.into_parts();
        self.alloc_object_of(Object::from_run_header(header, start), prototype)
    }

    /// A literal's object of `header` (its prototype `proto` and shape) holding `values`: inline where they fit, else
    /// over a young run (`young_literal_run`) of `slots` values, so the adds its shape predicts
    /// append in place (`reserved_room`) rather than move it. Where the nursery lacks the room it
    /// takes `alloc_object_with_properties`.
    #[inline]
    pub(crate) fn alloc_literal_object(
        &mut self,
        header: InlineObjectHeader,
        proto: Value,
        values: &[Value],
        slots: usize,
    ) -> Value {
        let shape = header.shape();
        if values.len() <= INLINE_PROPERTY_COUNT {
            return self.alloc_object_with_properties(proto, shape, values);
        }
        self.properties.assert_shape_length(shape, values.len());
        match self.properties.young_literal_run(values, slots) {
            Some(start) => self.alloc_object_of(Object::from_run_header(header, start), proto),
            None => self.alloc_object_with_properties(proto, shape, values),
        }
    }
    /// `alloc_array` of a fresh array, given its first named
    /// properties `values` under `shape` first: the storage steps
    /// `initialize_object_properties` takes on the published cell (arena storage, as an
    /// array keeps its element backing in the payload; the replaced storage's integrity
    /// carried over and its arena words released), taken before the array is published. No
    /// collection runs in between, so the arena holds the values for their owner exactly as
    /// after the two-step path.
    pub(crate) fn alloc_array_with_properties(
        &mut self,
        mut array: ArrayObject,
        shape: ShapeId,
        values: &[Value],
    ) -> Value {
        let (properties, inline_properties) = self.initial_object_storage(shape, values, false);
        let previous = array.replace_property_storage(
            properties,
            inline_properties,
            &mut self.properties,
            &mut self.extras_arena,
            &mut self.element_arena,
        );
        self.properties.release(previous);
        self.alloc_array(array)
    }

    pub(crate) fn initialize_object_properties(
        &mut self,
        owner: Value,
        shape: ShapeId,
        values: &[Value],
    ) {
        // An array's payload holds its element backing, so its properties live in the arena.
        let inline = !self
            .object(owner)
            .expect("property owner is an object")
            .is_array();
        let referents = self.stored_referents(shape, values);
        self.properties.note_shape_values(shape, values, &referents);
        let (properties, inline_properties) = self.initial_object_storage(shape, values, inline);
        let previous = {
            let (object, arena, extras, elements) = self
                .object_arenas_mut(owner)
                .expect("property owner is an object");
            object.replace_property_storage(properties, inline_properties, arena, extras, elements)
        };
        self.properties.release(previous);
    }

    #[quench_macros::test_visible]
    /// Storage for an object's first property `values`: inline where they fit and `inline`
    /// allows it, else the arena.
    pub(crate) fn initial_object_storage(
        &mut self,
        shape: ShapeId,
        values: &[Value],
        inline: bool,
    ) -> (ValueVec, [Value; INLINE_PROPERTY_COUNT]) {
        self.properties.assert_shape_length(shape, values.len());
        if inline && values.len() <= INLINE_PROPERTY_COUNT && Object::inline_values_narrow(values) {
            // At most `INLINE_PROPERTY_COUNT` values: a loop over the fixed bound unrolls to
            // element moves, where one over `values` becomes a `memcpy` call.
            let inline =
                std::array::from_fn(|slot| values.get(slot).copied().unwrap_or(Value::UNDEFINED));
            (ValueVec::inline_property_storage(shape), inline)
        } else {
            (
                self.properties.with_values(shape, values),
                [Value::UNDEFINED; INLINE_PROPERTY_COUNT],
            )
        }
    }
    #[quench_macros::test_visible]
    /// Registers `shape`, of `length` slots, made from `parent` and its length, whose slot
    /// owners it extends (`ValueArena::register_derived_shape`).
    pub(crate) fn register_property_shape(
        &mut self,
        shape: ShapeId,
        length: usize,
        parent: Option<(ShapeId, usize)>,
    ) {
        self.properties
            .register_derived_shape(shape, length, parent);
    }

    #[quench_macros::test_visible]
    /// Keeps slot representations from now on (`ValueArena::track`), over the shape table
    /// `layouts` (`register_shape_layouts`), from what live objects hold.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn track_slot_representations(&mut self, layouts: &[(usize, Option<(ShapeId, usize)>)]) {
        self.properties.track();
        self.refresh_store_watch();
        self.register_shape_layouts(layouts);
    }

    /// Visits every live object-bearing record and legacy cell with the property arena and the
    /// object records, which name the referents of the values they hold.
    pub(super) fn visit_live_objects(
        &mut self,
        mut visit: impl FnMut(&Object, &mut ValueArena, &ObjectRecordSpace, &ExtrasArena),
    ) {
        let properties = &mut self.properties;
        let records = &self.object_records;
        let extras = &self.extras_arena;
        records.for_each_live(|_, object| visit(object, properties, records, extras));
        self.array_records
            .for_each_live(|_, array| visit(array, properties, records, extras));
        self.function_records
            .for_each_live(|_, function| visit(&function.object, properties, records, extras));
        self.promise_records
            .for_each_live(|_, promise| visit(&promise.object, properties, records, extras));
        self.iterator_records
            .for_each_live(|_, iterator| visit(&iterator.object, properties, records, extras));
        self.collection_records
            .for_each_live(|_, collection| visit(&collection.object, properties, records, extras));
        for slot in self.slots.iter() {
            if let Some(object) = slot.cell.as_ref().and_then(Cell::object) {
                visit(object, properties, records, extras);
            }
        }
    }

    /// Joins named properties across every live object-bearing record and legacy cell.
    #[inline]
    pub(super) fn join_live_slot_values(&mut self) {
        if !self.properties.tracks() {
            return;
        }
        let stage = crate::staged::Concrete::reading(self);
        self.visit_live_objects(|object, properties, records, _| {
            join_object_slot_values(object, properties, records, stage)
        });
    }

    /// The property arena words from which a full collection that does not compact narrows
    /// live runs (`narrow_live_runs`).
    pub(super) const NARROW_PASS_MIN_ARENA_WORDS: usize = 1 << 20;

    /// The property-arena owners of the live objects, as the sweep lists them for a compacting
    /// full collection (`sweep_serial`, `sweep_disposing` closures): the packed legacy slot
    /// owners and the direct owners with their range offsets. After a full sweep every occupied
    /// slot holds a surviving cell and every record a surviving record, so the walk lists exactly
    /// what the sweep would have listed had it known.
    #[inline]
    pub(super) fn list_property_owners(&self) -> (Vec<u64>, Vec<(usize, Value)>) {
        (self.slot_property_owners(), self.direct_property_owners())
    }

    /// Whether the vector of `object`, the property owner `owner`, takes a narrow run when compacted:
    /// a plain object's (`compact_property_arena`).
    #[inline]
    pub(super) fn compacts_narrow(owner: Value, object: &Object) -> bool {
        owner.direct_object_index().is_some()
            && !object.has_extras()
            && !object.is_array()
    }
}
