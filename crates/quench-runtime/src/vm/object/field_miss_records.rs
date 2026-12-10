//! Field-miss records: the data value a miss resolves to and the shaped entry it records.

use super::*;

impl Vm {
    /// The part of `get_field_miss` that reads a data property of a shaped receiver or its
    /// ordinary prototypes, recording the cache entry that answers it next time; it runs no
    /// guest code. `None` leaves the read to `get_property`.
    pub fn field_miss_data_value(
        &mut self,
        object: Value,
        atom: Atom,
        site: usize,
    ) -> Option<Value> {
        let receiver = self.shape_property_lookup(object, atom)?;
        if self.proto_mutated_after_nil() && receiver.has_meta_descriptor() {
            return None;
        }
        let function_receiver =
            object.direct_object_index().is_none() && self.heap.function(object).is_some();
        if let Some((hit, _, proof)) =
            self.cached_inherited_field_value(site, receiver, function_receiver)
        {
            let value = self.finish_inherited_field_hit(hit, proof);
            return Some(value);
        }
        let own = self.shape_slot(receiver.shape(), atom);
        if self.own_field_accessor(object, receiver, own, atom) {
            return None;
        }
        if let Some((entry, slot, value)) = self.shaped_data_entry(object, receiver, own, atom) {
            return Some(self.record_data_field_hit(site, slot, entry, value));
        }
        let shape_holds_own = self.shape_holds_own_name(object, atom);
        let (cache, shapes, value) = self.inherited_field(receiver, shape_holds_own, atom)?;
        self.record_walked_inherited_field(site, cache, &shapes);
        Some(value)
    }

    /// The entry and value of a data field of `object` that `own` (the receiver's own slot of
    /// `atom`, if any) or its immediate prototype holds in a slot a field cache entry can name.
    fn shaped_data_entry(
        &self,
        object: Value,
        receiver: &Object,
        own: Option<usize>,
        atom: Atom,
    ) -> Option<(FieldCache, usize, Value)> {
        if let Some(slot) = own
            && let Some(value) = self.heap.property_get(receiver, slot)
        {
            let entry = FieldCache {
                receiver: receiver.shape(),
                holder: NO_FIELD_HOLDER,
                slot: slot as u16,
                holder_id: NO_FIELD_HOLDER_LAYOUT,
            };
            return Some((entry, slot, value));
        }
        let (holder_shape, holder_id, slot, value) =
            self.immediate_prototype_data_field(object, atom)?;
        if slot >= FIELD_CACHE_SLOT_CAPACITY {
            return None;
        }
        let entry = FieldCache {
            receiver: receiver.shape(),
            holder: holder_shape,
            slot: slot as u16,
            holder_id,
        };
        Some((entry, slot, value))
    }

    /// Records the inherited entry `inherited_field` walked for `site`, when the site records entries.
    fn record_walked_inherited_field(
        &mut self,
        site: usize,
        cache: InheritedFieldCache,
        shapes: &[u32; INHERITED_FIELD_CACHE_MAX_DEPTH],
    ) {
        if self.field_cache_records(site) {
            self.note_field_cache_write(site);
            let depth = usize::from(cache.depth);
            self.record_inherited_field(site, cache, &shapes[..depth]);
        }
    }

    /// The inherited data field `field_miss_data_value` answers from a recorded entry: its
    /// walk's proof is kept, and the hit is counted.
    fn finish_inherited_field_hit(
        &mut self,
        hit: FieldCacheHit,
        proof: Option<InheritedChainProof>,
    ) -> Value {
        if let Some(proof) = proof {
            self.prove_inherited_chain(proof);
        }
        self.profile
            .field_cache_hit(usize::from(hit.tier), hit.depth);
        hit.value
    }

    /// Records the data field `field_miss_data_value` read at `slot` as `entry`, for the next
    /// read, when `slot` fits a field cache slot, and returns the value.
    fn record_data_field_hit(
        &mut self,
        site: usize,
        slot: usize,
        entry: FieldCache,
        value: Value,
    ) -> Value {
        if slot < FIELD_CACHE_SLOT_CAPACITY {
            self.record_field_cache(site, entry);
        }
        value
    }

    /// Whether a shape of `object` holds its own `atom` (`field_miss_data_value` reads an inherited
    /// name through the walk only when the shape does not).
    fn shape_holds_own_name(&self, object: Value, atom: Atom) -> bool {
        // A shape holds every own name of an ordinary object, every named own property of a
        // direct array (whose elements and virtual length the caller's shape lookup excludes),
        // every own name `function_links_answer` admits of a function, and every own name of
        // a collection, date, regexp, promise or iterator (`ordinary_builtin_object`).
        self.heap.ordinary_object(object).is_some()
            || self.heap.array(object).is_some()
            || self.heap.function(object).is_some() && self.function_links_answer(atom)
            || self.heap.ordinary_builtin_object(object).is_some()
    }

    /// Whether `object`'s own `atom`, at `slot` of `receiver`'s shape where it has one, is an
    /// accessor, as `property_attributes` tells: a shape chain that never made one holds data
    /// properties alone, so its slot needs no attribute lookup.
    #[inline(always)]
    fn own_field_accessor(
        &self,
        object: Value,
        receiver: &Object,
        slot: Option<usize>,
        atom: Atom,
    ) -> bool {
        if slot.is_some() && !self.shape_may_have_accessors(receiver.shape()) {
            return false;
        }
        match slot.and_then(|slot| self.shape_slot_attributes(receiver.shape(), slot)) {
            Some(attributes) => attributes.accessor,
            None => self
                .side_descriptor(object, PropertyKey::string(atom))
                .is_some_and(|attributes| attributes.accessor),
        }
    }

    /// Whether `object`'s property at `slot` is an accessor (`slot_attributes`), without
    /// building its attributes: a shape that may hold no accessor answers at once.
    #[inline(always)]
    pub(super) fn slot_holds_accessor(&self, object: &Object, slot: usize) -> bool {
        self.shape_may_have_accessors(object.shape())
            && self
                .shape_slot_attributes(object.shape(), slot)
                .is_some_and(|attributes| attributes.accessor)
    }

    /// Whether `object`'s property at `slot` is an accessor with a setter (`stores`) or a
    /// getter, as `slot_attributes` tells, building them only where its shape may hold an
    /// accessor.
    pub(super) fn slot_holds_accessor_part(
        &self,
        object: &Object,
        slot: usize,
        stores: bool,
    ) -> bool {
        self.slot_holds_accessor(object, slot)
            && self
                .slot_attributes(object, slot)
                .is_some_and(|attributes| {
                    if stores {
                        attributes.setter
                    } else {
                        attributes.getter
                    }
                    .is_some()
                })
    }
}
