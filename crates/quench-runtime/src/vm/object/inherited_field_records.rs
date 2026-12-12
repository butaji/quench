//! Inherited field records: recording and proving inherited chains for a site's cache.

use super::*;

impl Vm {
    /// Records `cache` as the site's newest inherited entry. An entry for its receiver shape and
    /// prototype is replaced in place; a site holding `INHERITED_FIELD_CACHE_WAYS` entries reuses its
    /// oldest one's storage, so a site's entries stay bounded however many shapes reach it.
    /// `shapes` are the entry's chain, which the cache interns (`Dependencies::intern_inherited_chain`).
    pub(super) fn record_inherited_field(
        &mut self,
        site: usize,
        mut cache: InheritedFieldCache,
        shapes: &[u32],
    ) {
        cache.chain = self.heap.dependencies_mut().intern_inherited_chain(shapes);
        let head = self.field.inherited_indices.get(site);
        if let Some(slot) = record_mru_entry(
            self.heap.dependencies_mut(),
            head,
            INHERITED_FIELD_CACHE_WAYS,
            cache,
        ) {
            self.field.inherited_indices.set(site, slot);
        }
    }

    /// An inherited data field cached by `inherited_field`: the receiver keeps its shape and
    /// each prototype up to the holder still has its recorded shape, which an entry whose chain
    /// proof the subjects of those prototypes still hold (`InheritedFieldCache::proved`) knows
    /// without the walk. Consulted on the miss path,
    /// so the inline cache tiers keep their shape. A walk's hit comes with the proof
    /// `prove_inherited_chain` records.
    #[inline(always)]
    pub(super) fn cached_inherited_field_value(
        &self,
        site: usize,
        receiver: &Object,
        function_receiver: bool,
    ) -> Option<(FieldCacheHit, u32, Option<InheritedChainProof>)> {
        if self.needs_meta_index_fallback(receiver) {
            return None;
        }
        let (index, cache) = self.inherited_entry_for(site, receiver)?;
        if function_receiver && !cache.function_links {
            return None;
        }
        let hit = |value| FieldCacheHit { value };
        if cache.proved && cache.proved_prototype == receiver.proto_link() {
            let value = self.proved_inherited_answer(cache)?;
            return Some((hit(value), index, None));
        }
        self.walked_inherited_hit(receiver, index, cache)
    }

    /// `cached_inherited_field_value`'s walk, where the entry's proof does not hold for the
    /// receiver: the recorded chain walked from the receiver's prototype, with the proof the walk
    /// makes for its entry.
    fn walked_inherited_hit(
        &self,
        receiver: &Object,
        index: u32,
        cache: &InheritedFieldCache,
    ) -> Option<(FieldCacheHit, u32, Option<InheritedChainProof>)> {
        let first = receiver.proto();
        let (prototype, holder_value, holder) = self.walk_recorded_chain(
            first,
            cache.atom,
            cache.function_links,
            self.heap.dependencies().inherited_chain(cache),
        )?;
        let value = self.walked_inherited_answer(cache.answer, prototype, holder)?;
        let proof = InheritedChainProof {
            index,
            prototype: first,
            holder: holder_value,
            depth: cache.depth,
        };
        let hit = FieldCacheHit { value };
        Some((hit, index, Some(proof)))
    }

    /// The entry of the inherited field cache site `site` recorded for `receiver`'s shape and
    /// prototype, with its index, following the site's chain of entries.
    fn inherited_entry_for(
        &self,
        site: usize,
        receiver: &Object,
    ) -> Option<(u32, &InheritedFieldCache)> {
        let (shape, prototype) = (receiver.shape(), receiver.proto_link());
        // SAFETY: compiler-produced sites index exactly-sized cache vectors; every other
        // index was installed together with its entry.
        let mut index = unsafe { self.field.inherited_indices.get_unchecked(site) };
        loop {
            if index == NO_INHERITED_FIELD {
                return None;
            }
            // SAFETY: a site's index names a recorded entry (`record_inherited_field`).
            let cache = unsafe { self.heap.dependencies().inherited_unchecked(index) };
            if cache.receiver == shape && cache.prototype == prototype {
                return Some((index, cache));
            }
            index = cache.next;
        }
    }

    /// The value of a proved inherited entry, which holds its answer in the recorded holder.
    fn proved_inherited_answer(&self, cache: &InheritedFieldCache) -> Option<Value> {
        match cache.answer {
            InheritedFieldAnswer::Slot(slot) => {
                // A holder in the object records, as most prototypes are, without the
                // out-of-line lookup of one in a slot.
                let holder = self.heap.object(cache.proved_holder)?;
                // SAFETY: the proof keeps the holder and its recorded shape.
                unsafe { self.heap.property_get_shaped(holder, usize::from(slot)) }
            }
            InheritedFieldAnswer::Absent => Some(Value::UNDEFINED),
        }
    }

    /// The value a walked inherited entry answers with, from the holder the walk reached.
    fn walked_inherited_answer(
        &self,
        answer: InheritedFieldAnswer,
        prototype: Value,
        holder: Option<&Object>,
    ) -> Option<Value> {
        match answer {
            // SAFETY: the holder's shape was recorded together with this data slot.
            InheritedFieldAnswer::Slot(slot) => unsafe {
                self.heap.property_get_shaped(holder?, usize::from(slot))
            },
            // Every recorded shape lacks the name, and the chain still ends here.
            InheritedFieldAnswer::Absent if prototype.is_null() => Some(Value::UNDEFINED),
            InheritedFieldAnswer::Absent => None,
        }
    }

    /// The walk of `cached_inherited_field_value` over the prototypes `chain` recorded from
    /// `first`, each an ordinary object of its recorded shape: the prototype the walk ends at, the
    /// last prototype it passed, and that prototype's data object.
    fn walk_recorded_chain<'a>(
        &'a self,
        first: Value,
        atom: Atom,
        function_links: bool,
        chain: &[u32],
    ) -> Option<(Value, Value, Option<&'a Object>)> {
        let mut prototype = first;
        let mut holder = None;
        let mut holder_value = Value::UNDEFINED;
        for &shape in chain {
            let data = self.inherited_chain_link(prototype, atom, function_links)?;
            if data.ordinary_shape() != shape {
                return None;
            }
            holder_value = prototype;
            prototype = data.proto();
            holder = Some(data);
        }
        Some((prototype, holder_value, holder))
    }

    /// Records that a walk proved inherited entry `proof.index`'s chain. Every link becomes
    /// a watched prototype first, and the proof is held as read from each of them
    /// (`Dependencies::prove_inherited`), so a later change to any of them retires it.
    #[cold]
    #[inline(never)]
    pub(super) fn prove_inherited_chain(&mut self, proof: InheritedChainProof) {
        let Some(subjects) = self.heap.chain_subjects(proof.prototype, proof.depth) else {
            return;
        };
        let dependencies = self.heap.dependencies_mut();
        let cache = dependencies.inherited_mut(proof.index);
        cache.proved_prototype = crate::heap::ProtoLink::of(proof.prototype);
        cache.proved_layout = crate::heap::NO_PROVED_LAYOUT;
        cache.proved_holder = proof.holder;
        cache.constant_watch = None;
        dependencies.prove_inherited(proof.index, &subjects);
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
        cache: &mut InheritedFieldCache,
        depth: usize,
        data: &Object,
        slot: usize,
    ) -> Option<Value> {
        if depth == 0 || slot >= FIELD_CACHE_SLOT_CAPACITY || self.slot_holds_accessor(data, slot) {
            return None;
        }
        cache.answer = InheritedFieldAnswer::Slot(slot as u16);
        self.heap.property_get(data, slot)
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
            && !object.is_arguments_object()
            && !self.atom_class(atom).contains(AtomClass::ARRAY_INDEX)
            && !self.needs_meta_index_fallback(object)
    }

    /// The entry `inherited_field` starts from for `receiver` reading `atom`: no chain and no
    /// answer yet.
    fn inherited_field_entry(
        receiver: &Object,
        atom: Atom,
        function_links: bool,
        builtin_answers: bool,
    ) -> InheritedFieldCache {
        InheritedFieldCache {
            receiver: receiver.shape(),
            prototype: receiver.proto_link(),
            atom,
            chain: 0,
            depth: 0,
            function_links,
            builtin_answers,
            answer: InheritedFieldAnswer::Absent,
            proved: false,
            proved_prototype: crate::heap::ProtoLink::NULL,
            proved_layout: crate::heap::NO_PROVED_LAYOUT,
            proved_holder: Value::UNDEFINED,
            constant: Value::UNDEFINED,
            constant_watch: None,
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
    ) -> Option<(
        InheritedFieldCache,
        [u32; INHERITED_FIELD_CACHE_MAX_DEPTH],
        Value,
    )> {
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
        self.walk_inherited_field(
            object.proto(),
            cache,
            absence_cacheable,
            atom,
            function_links,
        )
    }

    /// The walk of `inherited_field` from `first` up the receiver's prototype chain, recording
    /// the depth it reaches and the shapes it passes: the answer of the first holder of `atom`,
    /// or `undefined` where the chain ends with the absence cacheable.
    fn walk_inherited_field(
        &self,
        first: Value,
        mut cache: InheritedFieldCache,
        absence_cacheable: bool,
        atom: Atom,
        function_links: bool,
    ) -> Option<(
        InheritedFieldCache,
        [u32; INHERITED_FIELD_CACHE_MAX_DEPTH],
        Value,
    )> {
        // The chain's shapes, which `record_inherited_field` interns as the entry's `chain`.
        let mut shapes = [NO_FIELD_HOLDER; INHERITED_FIELD_CACHE_MAX_DEPTH];
        let mut prototype = first;
        for depth in 0..INHERITED_FIELD_CACHE_MAX_DEPTH {
            if prototype.is_null() {
                return absence_cacheable.then_some((cache, shapes, Value::UNDEFINED));
            }
            let data = self.inherited_chain_link(prototype, atom, function_links)?;
            let shape = data.shape();
            if data.has_exotic_access() || self.shape_is_dictionary(shape) {
                return None;
            }
            shapes[depth] = shape;
            cache.depth = (depth + 1) as u8;
            if let Some(slot) = self.shape_slot(shape, atom) {
                let value = self.inherited_slot_answer(&mut cache, depth, data, slot)?;
                return Some((cache, shapes, value));
            }
            if self.needs_meta_index_fallback(data) {
                return None;
            }
            prototype = data.proto();
        }
        (prototype.is_null() && absence_cacheable).then_some((cache, shapes, Value::UNDEFINED))
    }

    #[cold]
    #[inline(never)]
    /// The shape object `holder` has now and the slot of its plain data field `atom`, as a
    /// prototype read of it guards and reads them (`immediate_prototype_data_field`): `None` where
    /// `holder` is no object record, holds no such field, holds it as an accessor, is a module
    /// namespace, or keeps its properties as a dictionary. An ahead
    /// image's guessed prototype read resolves its holder guard by it (`aot_image::symbols`).
    pub fn holder_data_field(&self, holder: Value, atom: Atom) -> Option<(u32, usize)> {
        self.heap.object_record(holder)?;
        let record = self.shape_property_lookup(holder, atom)?;
        if record.is_module_namespace() {
            return None;
        }
        let shape = record.shape();
        // A dictionary's slots move as it changes: its shape word names no layout to read by.
        if shape & crate::value_vec::DICTIONARY_STORAGE != 0 {
            return None;
        }
        let slot = self.shape_slot(shape, atom)?;
        (!self.slot_holds_accessor(record, slot)).then_some((shape, slot))
    }

    pub(super) fn immediate_prototype_data_field(
        &self,
        receiver_value: Value,
        atom: Atom,
    ) -> Option<(u32, u32, usize, Value)> {
        let receiver = self.object_data(receiver_value)?;
        if self.needs_meta_index_fallback(receiver) {
            return None;
        }
        let holder_value = receiver.proto();
        let holder = self.shape_property_lookup(holder_value, atom)?;
        // A module namespace's [[Get]] is exotic: no field cache names it as a holder. A
        // namespace's shape descends from its own dictionary transition
        // (`DictionaryTrigger::ModuleNamespace`), which no other object takes, so a cached
        // holder shape never matches a namespace (`cached_holder_matches`).
        if holder.is_module_namespace() {
            return None;
        }
        let holder_shape = holder.shape();
        let slot = self.shape_slot(holder_shape, atom)?;
        if self.slot_holds_accessor(holder, slot) {
            return None;
        }
        let holder_id = holder_layout_id(holder, holder_shape);
        Some((
            holder_shape,
            holder_id,
            slot,
            self.heap.property_get(holder, slot)?,
        ))
    }
}
