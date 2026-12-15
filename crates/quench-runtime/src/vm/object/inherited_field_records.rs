//! Inherited field records: the fill of an inherited entry, and the lookup of a site's entries.

use quench_rows::SlotIndex;

use super::*;
use quench_edge::{LayoutId, ShapeId};

impl Vm {
    /// Records the inherited entry `cache`, walked for `site`, as the site's newest entry. It rests on its fact
    /// (`InheritedFieldCache::fact`), so the entry is recorded only where the fact is subscribed: the fact's dependent
    /// empties it when the chain or the holder's values change. An entry for its receiver shape and prototype is
    /// replaced in place; a site holding `INHERITED_FIELD_CACHE_WAYS` entries reuses its oldest one's storage.
    pub(super) fn record_inherited_field(&mut self, site: usize, cache: InheritedFieldCache) {
        let fact = cache.fact();
        let key = MruEntry::key(&cache);
        if self.field_fact_dependent(fact).is_none() {
            return;
        }
        self.note_field_cache_write(site);
        let head = self.field.inherited_indices.get(site);
        let recorded = {
            let mut tables = self.field.tables.borrow_mut();
            record_mru_entry(&mut tables.inherited, head, INHERITED_FIELD_CACHE_WAYS, cache)
        };
        if let Some(slot) = recorded {
            self.field.inherited_indices.set(site, slot);
        }
        let head = self.field.inherited_indices.get(site);
        let index = mru_index_of(&self.field.tables.borrow().inherited, head, key);
        if let Some(index) = index {
            self.rest_on(fact, FieldRest::Inherited(index as usize));
        }
    }

    /// The copy of inherited entry `index`, where the tables hold one.
    pub(in crate::vm) fn inherited_cache(&self, index: u32) -> Option<InheritedFieldCache> {
        self.field.tables.borrow().inherited.get(index as usize).cloned()
    }

    /// How many inherited entries the field tables hold.
    #[quench_macros::test_visible]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn inherited_count(&self) -> usize {
        self.field.tables.borrow().inherited.len()
    }

    /// The value an inherited entry of `site` answers for `receiver`, with its index: the live entry for the receiver's
    /// shape and prototype, which rests on its fact, so it answers with no chain walk. A function receiver needs an
    /// entry whose chain may hold functions.
    #[inline(always)]
    pub(super) fn cached_inherited_field_value(
        &self,
        site: usize,
        receiver: &Object,
        function_receiver: bool,
    ) -> Option<(Value, u32)> {
        if self.needs_meta_index_fallback(receiver) {
            return None;
        }
        let (index, cache) = self.inherited_entry_for(site, receiver)?;
        (!function_receiver || cache.function_links).then_some((cache.answer.value(), index))
    }

    /// The live entry of the inherited field cache site `site` recorded for `receiver`'s shape and prototype, with its
    /// index, following the site's chain of entries.
    fn inherited_entry_for(&self, site: usize, receiver: &Object) -> Option<(u32, InheritedFieldCache)> {
        let (shape, prototype) = (receiver.shape(), receiver.proto_link());
        let tables = self.field.tables.borrow();
        // SAFETY: compiler-produced sites index exactly-sized cache vectors; every other index was installed
        // together with its entry.
        let mut index = unsafe { self.field.inherited_indices.get_unchecked(site) };
        while index != NO_INHERITED_FIELD {
            let cache = tables.inherited.get(index as usize)?;
            if cache.receiver == shape.raw() && cache.prototype == prototype {
                return Some((index, cache.clone()));
            }
            index = cache.next;
        }
        None
    }

    /// Whether a function on a prototype chain answers `atom` from its shape as an ordinary
    /// object does, so an inherited entry for it may pass one: every name but its restricted
    /// ones (`caller`, `arguments`), the names exotic receivers answer outside their shape,
    /// the native-info names (`Vm::reads_function_info`) and `prototype`, whose slot may hold
    /// a constructor's prototype before it is made.
    #[inline]
    pub(super) fn function_links_answer(&self, atom: Atom) -> bool {
        !self
            .atom_class(atom)
            .intersects(AtomClass::RESTRICTED_FUNCTION_PROPERTY | AtomClass::VIRTUAL_FIELD)
            && !self.reads_function_info(atom)
            && self.known_prototype_atom() != Some(atom)
    }

    /// The object of a prototype-chain link an inherited entry passes, when its shape answers
    /// `atom` (`shape_property_lookup`); a function only where `function_links`
    /// (`function_links_answer`), as Node's classes inherit from their parent constructors
    /// (`Readable` from `Stream`).
    #[inline(always)]
    fn inherited_chain_link(
        &self,
        value: Value,
        atom: Atom,
        function_links: bool,
    ) -> Option<&Object> {
        if !function_links && self.heap.function(value).is_some() {
            return None;
        }
        self.shape_property_lookup(value, atom)
    }

    /// The answer `inherited_field` takes from the prototype `data` at `depth` holding the name in its
    /// data slot `slot`: the entry records the slot, and the value is the slot's. `None` where the
    /// answer is not cached: the immediate prototype is the regular field cache's holder tier, and
    /// an accessor or an out-of-range slot is not a data field a cache entry names.
    fn inherited_slot_answer(
        &self,
        holder: Value,
        depth: usize,
        data: &Object,
        slot: SlotIndex,
    ) -> Option<InheritedFieldAnswer> {
        if depth == 0 || slot.index() >= FIELD_CACHE_SLOT_CAPACITY || self.slot_holds_accessor(data, slot) {
            return None;
        }
        Some(InheritedFieldAnswer::Slot {
            slot: u16::try_from(slot.word()).ok()?,
            holder,
            shape: data.exact_shape(),
            value: self.heap.property_get(data, slot.index())?,
        })
    }

    /// Whether an absence of `atom` down the chain of `object` may be cached: shapes alone prove a
    /// name absent only for a receiver whose shape holds every own property of that name
    /// (`shape_holds_own`); an arguments object's indices and other index names stay uncached.
    fn inherited_absence_cacheable(
        &self,
        object: &Object,
        shape_holds_own: bool,
        atom: Atom,
    ) -> bool {
        shape_holds_own
            && !object.is_arguments_object(&self.heap.extras_arena)
            && !self.atom_class(atom).contains(AtomClass::ARRAY_INDEX)
            && !self.needs_meta_index_fallback(object)
    }
    /// The entry `inherited_field` starts from for `receiver` reading `atom`: no answer yet, which the walk sets.
    fn inherited_field_entry(
        receiver: &Object,
        atom: Atom,
        function_links: bool,
        builtin_answers: bool,
    ) -> InheritedFieldCache {
        InheritedFieldCache {
            receiver: receiver.shape().raw(),
            prototype: receiver.proto_link(),
            atom,
            depth: 0,
            function_links,
            builtin_answers,
            answer: InheritedFieldAnswer::Absent,
            layout: crate::heap::NO_INHERITED_LAYOUT,
            holder: Value::UNDEFINED,
            constant: Value::UNDEFINED,
            constant_shape: ShapeId::from_raw(0),
            next: NO_INHERITED_FIELD,
        }
    }

    /// A data field of `atom` held more than one prototype above `object`, which lacks it,
    /// with every prototype on the way a non-dictionary object `inherited_chain_link` passes:
    /// the cache entry that answers the load again, and the value.
    #[cold]
    #[inline(never)]
    pub(super) fn inherited_field(
        &self,
        object: &Object,
        shape_holds_own: bool,
        atom: Atom,
    ) -> Option<(InheritedFieldCache, Value)> {
        if self.shape_slot(object.shape(), atom).is_some() {
            return None;
        }
        let function_links = self.function_links_answer(atom);
        let cache = Self::inherited_field_entry(
            object,
            atom,
            function_links,
            self.builtin_answers_atom(atom),
        );
        let absence_cacheable = self.inherited_absence_cacheable(object, shape_holds_own, atom);
        self.walk_inherited_field(object.proto(), cache, absence_cacheable, atom, function_links)
    }

    /// The walk of `inherited_field` from `first` up the receiver's prototype chain, recording the depth it
    /// reaches: the answer of the first holder of `atom` (its slot's value, with the holder and its shape), or
    /// `undefined` where the chain ends with the absence cacheable.
    fn walk_inherited_field(
        &self,
        first: Value,
        mut cache: InheritedFieldCache,
        absence_cacheable: bool,
        atom: Atom,
        function_links: bool,
    ) -> Option<(InheritedFieldCache, Value)> {
        let mut prototype = first;
        for depth in 0..INHERITED_FIELD_CACHE_MAX_DEPTH {
            if prototype.is_null() {
                return absence_cacheable.then_some((cache, Value::UNDEFINED));
            }
            let data = self.inherited_chain_link(prototype, atom, function_links)?;
            let shape = data.shape();
            if data.has_exotic_access() || self.shape_is_dictionary(shape) {
                return None;
            }
            cache.depth = (depth + 1) as u8;
            if let Some(slot) = self.shape_slot(shape, atom) {
                cache.answer = self.inherited_slot_answer(prototype, depth, data, slot)?;
                let value = cache.answer.value();
                return Some((cache, value));
            }
            if self.needs_meta_index_fallback(data) {
                return None;
            }
            prototype = data.proto();
        }
        (prototype.is_null() && absence_cacheable).then_some((cache, Value::UNDEFINED))
    }

    #[cold]
    #[inline(never)]
    /// The shape object `holder` has now and the slot of its plain data field `atom`, as a
    /// prototype read of it guards and reads them (`immediate_prototype_data_field`): `None` where
    /// `holder` is no object record, holds no such field, holds it as an accessor, is a module
    /// namespace, or keeps its properties as a dictionary. An ahead
    /// image's guessed prototype read resolves its holder guard by it (`aot_image::symbols`).
    pub fn holder_data_field(&self, holder: Value, atom: Atom) -> Option<(ShapeId, SlotIndex)> {
        self.heap.object_record(holder)?;
        let record = self.shape_property_lookup(holder, atom)?;
        if record.is_module_namespace(&self.heap.extras_arena) {
            return None;
        }
        let shape = record.shape();
        // A dictionary's slots move as it changes: its shape word names no layout to read by.
        if record.exact_shape().raw() & crate::value_vec::DICTIONARY_STORAGE != 0 {
            return None;
        }
        let slot = self.shape_slot(shape, atom)?;
        (!self.slot_holds_accessor(record, slot)).then_some((shape, slot.index()))
    }

    pub(super) fn immediate_prototype_data_field(
        &self,
        receiver_value: Value,
        atom: Atom,
    ) -> Option<(ShapeId, LayoutId, SlotIndex, Value)> {
        let holder_value = self.object_data(receiver_value)?.proto();
        let holder = self.shape_property_lookup(holder_value, atom)?;
        // A module namespace's [[Get]] is exotic: no field cache names it as a holder. A
        // namespace's shape descends from its own dictionary transition
        // (`DictionaryTrigger::ModuleNamespace`), which no other object takes, so a cached
        // holder shape never matches a namespace (`cached_holder_matches`).
        if holder.is_module_namespace(&self.heap.extras_arena) {
            return None;
        }
        let holder_shape = holder.shape();
        let slot = self.shape_slot(holder_shape, atom)?;
        if self.slot_holds_accessor(holder, slot) {
            return None;
        }
        let holder_id = holder_layout_id(holder, holder_shape);
        Some((
            holder_shape.raw(),
            holder_id.raw(),
            slot,
            self.heap.property_get(holder, slot.index())?,
        ))
    }
}

