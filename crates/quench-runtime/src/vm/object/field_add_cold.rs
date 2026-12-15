//! Cold field-add and store fallbacks: prototype guards, class-field adds, keyed adds, and the through-proxy, primitive, and accessor store paths.

use quench_rows::SlotIndex;

use super::field_cache_steps::retire_field_step;
use super::*;
use crate::staged::Strictness;
use crate::vm::private_slots::refusals::PrivateAccess;
use quench_edge::{LayoutId, ShapeId};

impl Vm {
    /// The store of a private name `atom` on `object`, which no proxy mediates: a new private field needs an extensible object.
    fn set_private_field_on_object(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        value: Value,
    ) -> Result<(), JsError> {
        if self.own_property(object, atom).is_none() && self.profile.nonextensible_applies_to_private
        {
            let extensible = self.object_is_extensible(p, &[object])?;
            if !self.truthy(extensible) {
                return Err(self.expected_error(p, Expected::CannotAddPrivateFieldToANonExtensibleObject));
            }
        }
        self.set_shape_property(object, PropertyKey::string(atom), value)
    }

    /// The store of `set_field_uncached` on a proxy base, which the proxy mediates unless the name
    /// is private.
    pub(super) fn set_field_through_proxy<S: Strictness>(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        target: Value,
        handler: Value,
        atom: Atom,
        value: Value,
    ) -> Result<(), JsError> {
        if self.is_private_name(atom) {
            return self.set_private_field_on_object(p, object, atom, value);
        }
        let written = self.proxy_set_mode::<S>(
            p,
            target,
            handler,
            object,
            PropertyKey::string(atom),
            value,
        )?;
        if written || !S::STRICT {
            Ok(())
        } else {
            Err(self.expected_error(p, Expected::CannotAssignPropertyThroughProxy))
        }
    }

    /// The store of `set_field_uncached` on a primitive base, which writes through its box.
    pub(super) fn set_field_on_primitive<S: Strictness>(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        value: Value,
    ) -> Result<(), JsError> {
        if self.is_private_name(atom) {
            self.check_private_brand(p, object, atom, PrivateAccess::Write)?;
        }
        let boxed = self.box_primitive_object(object)?;
        let succeeded = self.set_property_with_receiver(p, boxed, atom, value, object)?;
        if succeeded || !S::STRICT {
            Ok(())
        } else {
            Err(self.primitive_assignment_error(p, object, atom))
        }
    }

    /// The writes `set_field_uncached` settles before the ordinary store: an accessor the object
    /// or its chain holds, and a data property the write cannot change. `true` where the write is
    /// settled.
    pub(super) fn set_accessor_or_refusal<S: Strictness>(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        value: Value,
        site: u16,
        own: bool,
    ) -> Result<bool, JsError> {
        if let Some(attributes) = self.property_accessor(object, atom) {
            return self.write_accessor::<S>(p, object, atom, value, site, attributes);
        }
        self.refuse_data_write::<S>(p, object, atom, own)
    }

    /// The data-property refusals of `set_accessor_or_refusal`: a read-only own property, an
    /// inherited property the chain blocks, and a new property of a non-extensible object. `false`
    /// where none applies and the ordinary store settles the write.
    fn refuse_data_write<S: Strictness>(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        own: bool,
    ) -> Result<bool, JsError> {
        if own
            && self
                .property_attributes(object, PropertyKey::string(atom))
                .is_some_and(|attributes| !attributes.writable)
        {
            return self.refuse_assignment(p, object, atom, S::STRICT || self.is_private_name(atom));
        }
        if !own && self.inherited_write_blocked(object, atom) {
            return self.refuse_assignment(p, object, atom, S::STRICT || self.is_private_name(atom));
        }
        if !own
            && self
                .object_data(object)
                .is_some_and(|object| !object.is_extensible(&self.heap.extras_arena))
        {
            return self.refuse_assignment(p, object, atom, S::STRICT);
        }
        Ok(false)
    }

    /// The write of `set_accessor_or_refusal` to an accessor: its setter is called, or the write is
    /// refused where it has none and must throw. Always settles.
    pub(super) fn write_accessor<S: Strictness>(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        value: Value,
        site: u16,
        attributes: PropertyAttributes,
    ) -> Result<bool, JsError> {
        if let Some(setter) = attributes.setter {
            self.call_stored_setter(p, site, setter, object, value)?;
        } else if S::STRICT || self.is_private_name(atom) {
            return Err(self.rejected_assignment_error(p, object, atom, false));
        }
        Ok(true)
    }

    /// A refused write: an error where `throws`, and otherwise a write that is settled silently.
    pub(super) fn refuse_assignment(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        throws: bool,
    ) -> Result<bool, JsError> {
        if throws {
            Err(self.rejected_assignment_error(p, object, atom, false))
        } else {
            Ok(true)
        }
    }

    /// Whether a store to `atom` on `object` is the length of an array, which `set_array_length`
    /// writes (an arguments object's length is an ordinary property).
    pub(super) fn is_array_length_store(&self, object: Value, atom: Atom) -> bool {
        atom == self.atom.length
            && self
                .heap
                .array(object)
                .is_some_and(|array| !array.is_one_based(&self.heap.extras_arena, &self.heap.element_arena) && !array.is_arguments_object(&self.heap.extras_arena))
    }

    /// The store of `set_field_uncached` to an array's length.
    pub(super) fn set_array_length_field<S: Strictness>(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        value: Value,
    ) -> Result<(), JsError> {
        let succeeded = self.set_array_length(p, object, value)?;
        if succeeded || !S::STRICT {
            Ok(())
        } else {
            Err(self.expected_error(p, Expected::CannotDeleteNonConfigurableArrayElement))
        }
    }

    /// Records the add entry of a property `atom` the write added at `slot`, which moved the object
    /// from `source` (its shape and layout) to `target_shape`, as `prototype_guard` proved.
    pub(super) fn record_added_field(
        &mut self,
        site: usize,
        atom: Atom,
        source: (ShapeId, LayoutId),
        target_shape: ShapeId,
        slot: SlotIndex,
        prototype_guard: &AddPrototypeGuard,
    ) {
        let (source_shape, layout) = source;
        let guarded = self.guarded_field_add(prototype_guard);
        self.record_field_add_cache(
            site,
            FieldAddCache {
                atom,
                source_shape,
                target_shape,
                slot: slot.word() as u16,
                layouts: Object::add_layouts(layout, target_shape),
                ..guarded
            },
        );
    }

    /// An empty add entry proving `guard`'s prototype chain, interned (`field_add_chains`).
    pub(super) fn guarded_field_add(&mut self, guard: &AddPrototypeGuard) -> FieldAddCache {
        FieldAddCache {
            prototype_depth: guard.depth,
            chain: self.field.add_chains.intern(guard.shapes()),
            ..FieldAddCache::EMPTY
        }
    }

    pub(in crate::vm) fn record_field_add_cache(&mut self, site: usize, cache: FieldAddCache) {
        let before = self.field_add_rung(site);
        self.write_field_add_cache(site, cache);
        retire_field_step(site, before, self.field_add_rung(site));
    }

    fn write_field_add_cache(&mut self, site: usize, cache: FieldAddCache) {
        if !self.field_cache_records(site) {
            return;
        }
        if self.field.add_indices.get(site) == NO_FIELD_ADD_SET {
            self.note_field_cache_write(site);
            let set = self.field.tables.borrow_mut().new_add_set();
            self.field.add_indices.set(site, set as u32);
        }
        let index = self.field.add_indices.get(site) as usize;
        self.field.tables.borrow_mut().add_sets[index].insert(cache);
    }

    /// The add entry a class field define records once per transition (`define_field_missed`), from
    /// `(shape, layout, target_shape, slot)`.
    pub(super) fn record_class_field_add(
        &mut self,
        p: &ResidualProgram,
        function: u32,
        site: usize,
        atom: Atom,
        value: Value,
        transition: (ShapeId, LayoutId, ShapeId, SlotIndex),
    ) {
        let (shape, layout, target_shape, slot) = transition;
        // Once per transition: the add that creates `target_shape` seeds its slot from the
        // class's declared type, once the added `value` satisfies it; later adds of the shape
        // reuse this entry and its seed.
        if let Some(ty) = declared_field_type(p, function, atom) {
            self.heap
                .seed_declared_slot(target_shape, slot.index(), ty, value);
        }
        self.record_field_add_cache(
            site,
            FieldAddCache {
                atom,
                source_shape: shape,
                target_shape,
                slot: slot.word() as u16,
                layouts: Object::add_layouts(layout, target_shape),
                ..FieldAddCache::EMPTY
            },
        );
    }

    /// The own entry a define of `atom` on `object` may take next time as a plain value write
    /// (`proved_field_define_hit`): its exact shape holds `atom` as a data property that is
    /// writable, enumerable and configurable, which CreateDataProperty leaves as it is but its
    /// value. A shape names its slots' attributes, so the exact shape proves them again.
    /// `None` for any other property, a dictionary or an object with side descriptors.
    pub(super) fn field_define_overwrite(&self, object: Value, atom: Atom) -> Option<FieldCache> {
        let data = self.object_data(object)?;
        if data.has_side_descriptors(&self.heap.extras_arena) || self.shape_is_dictionary(data.shape()) {
            return None;
        }
        let slot = self.shape_slot(data.shape(), atom)?;
        let attributes = self.slot_attributes(data, slot)?;
        (!attributes.accessor
            && attributes.writable
            && attributes.enumerable
            && attributes.configurable)
            .then_some(slot)
            .filter(|slot| slot.index() < FIELD_CACHE_SLOT_CAPACITY)
            .map(|slot| FieldCache::own(data.exact_shape(), slot))
    }

    /// The prototype shapes a cached add of `key` to `object` must find again, as the depth and
    /// shape fields of a `FieldAddCache`; `None` when a link is exotic, a dictionary, or holds
    /// `key` as an accessor or read-only.
    pub(in crate::vm) fn add_prototype_guard(
        &self,
        object: Value,
        key: PropertyKey,
    ) -> Option<AddPrototypeGuard> {
        let mut prototype = self.object_data(object)?.proto();
        let mut guard = AddPrototypeGuard::EMPTY;
        while !prototype.is_null() {
            let depth = usize::from(guard.depth);
            if depth == FIELD_ADD_CACHE_MAX_PROTO_DEPTH {
                return None;
            }
            let data = self.heap.object(prototype)?;
            let shape = data.shape();
            if data.has_exotic_access()
                || self.shape_is_dictionary(shape)
                || self
                    .property_attributes(prototype, key)
                    .is_some_and(|attributes| attributes.accessor || !attributes.writable)
            {
                return None;
            }
            guard.shapes[depth] = shape;
            guard.depth += 1;
            prototype = data.proto();
        }
        Some(guard)
    }

    /// Whether the chain from the prototype `link` names still has the shapes `cache`
    /// recorded, and the chain's fact then holds for it (`Vm::field_fact_dependent`): `Some`
    /// with the fact the caller rests the entry on.
    pub(super) fn prove_add_chain(&mut self, cache: &FieldAddCache, link: ProtoLink) -> Option<FieldKey> {
        let (proto, depth) = (link.prototype(), cache.prototype_depth);
        // Entries record only non-dictionary source and prototype shapes, a shape's
        // dictionary state is fixed when it is created, and shape compaction clears these
        // caches, so a matching shape needs no dictionary probe here or along the chain.
        let chain = self.field.add_chains.get(cache.chain, usize::from(depth));
        if !self.field_add_prototype_chain_matches(proto, chain) {
            return None;
        }
        // Marking a link that was no prototype yet changes no layout, so the walk made before
        // it holds under the subscription made after.
        let key = FieldKey::chain(link, depth);
        self.field_fact_dependent(key)?;
        Some(key)
    }

    /// A keyed `[[Set]]` adding the plain name `atom` (`plain_named_key`) to `object` by the
    /// keyed add entry of its shape (`keyed_adds`), as a named site's cached add makes it
    /// (`try_cached_field_add`). `false` changes nothing.
    pub(in crate::vm) fn keyed_add_hit(&mut self, object: Value, atom: Atom, value: Value) -> bool {
        let Some(data) = self.heap.object_record(object) else {
            return false;
        };
        // Entries record no dictionary source, which `exact_shape` never names.
        let (shape, link) = (data.exact_shape(), data.proto_link());
        if !self.object_admits_cached_add(data)
            || data.has_side_descriptors(&self.heap.extras_arena)
            || !self.field_add_atom_eligible(atom)
        {
            return false;
        }
        let index = shape_key_index(shape, atom.raw(), KEYED_ADD_INDEX_BITS);
        let cache = self.field.tables.borrow().keyed_adds[index];
        if cache.source_shape != shape || cache.atom != atom || self.is_global_object(object) {
            return false;
        }
        if !cache.proved_for(link) {
            let Some(key) = self.prove_add_chain(&cache, link) else {
                return false;
            };
            self.field.tables.borrow_mut().keyed_adds[index].proved = Some(link);
            self.rest_on(key, FieldRest::Keyed(index));
        }
        let slot = SlotIndex::from_word(u32::from(cache.slot));
        self.apply_cached_field_add(object, atom, shape, cache.target_shape, slot, value);
        true
    }

    /// The source shape and prototype proof a keyed add of `atom` to `object` would record
    /// (`record_keyed_add`), taken before the add.
    pub(in crate::vm) fn keyed_add_guard(
        &self,
        object: Value,
        atom: Atom,
    ) -> Option<(ShapeId, AddPrototypeGuard)> {
        let data = self.heap.object_record(object)?;
        let shape = data.shape();
        if self.shape_is_dictionary(shape)
            || self.shape_slot(shape, atom).is_some()
            || !self.field_add_atom_eligible(atom)
        {
            return None;
        }
        Some((
            shape,
            self.add_prototype_guard(object, PropertyKey::string(atom))?,
        ))
    }

    /// Remembers the add of `atom` that moved `object` from `shape`, proved by `guard`
    /// (`keyed_add_guard`), as `keyed_add_hit` replays it: an append at the source shape's
    /// end to a non-dictionary shape.
    pub(in crate::vm) fn record_keyed_add(
        &mut self,
        object: Value,
        atom: Atom,
        shape: ShapeId,
        guard: AddPrototypeGuard,
    ) {
        let Some(target_shape) = self.heap.object_record(object).map(Object::shape) else {
            return;
        };
        let Some(slot) = self.shape_slot(target_shape, atom) else {
            return;
        };
        if target_shape == shape
            || self.shape_is_dictionary(target_shape)
            || slot.index() != self.shapes[shape.index()].storage_len()
        {
            return;
        }
        let Ok(slot) = u16::try_from(slot.index()) else {
            return;
        };
        let guarded = self.guarded_field_add(&guard);
        let index = shape_key_index(shape, atom.raw(), KEYED_ADD_INDEX_BITS);
        self.field.tables.borrow_mut().keyed_adds[index] = FieldAddCache {
            atom,
            source_shape: shape,
            target_shape,
            slot,
            ..guarded
        };
    }
}
