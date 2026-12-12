//! Cached reads of string and number receivers, and the field-miss fallback.

use super::*;

impl Vm {
    /// The field cache's answer for a string primitive's read of `atom`, which
    /// `String.prototype` answers: `None` when its shape cannot answer it, else the site's
    /// hit, if any.
    #[inline(always)]
    pub(super) fn string_field_cache_read(
        &self,
        atom: Atom,
        site: u16,
    ) -> Option<Option<FieldCacheHit>> {
        self.primitive_field_cache_read(self.proto.string, atom, site)
    }

    /// `string_field_cache_read` for a primitive whose reads `prototype` answers.
    #[inline(always)]
    pub(super) fn primitive_field_cache_read(
        &self,
        prototype: Value,
        atom: Atom,
        site: u16,
    ) -> Option<Option<FieldCacheHit>> {
        if !self.field_cache_atom_eligible(atom) {
            return None;
        }
        let receiver = self.shape_property_lookup(prototype, atom)?;
        Some(self.cached_field_value(self.field_cache_index(site), receiver))
    }

    /// A string primitive's `GetField` where no lookup can run guest code, in the order
    /// `get_field_cached` takes: its `length`, then the `String.prototype` data property
    /// its site cache holds (`string_prototype_field_hit`). An index, or any other key, is
    /// left to the general path.
    pub fn cached_string_field_hit(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        site: u16,
    ) -> Option<Value> {
        if p.key_rule == crate::bytecode::KeyRule::TypedValue {
            return self.cached_typed_string_field_hit(object, atom, site);
        }
        if atom == self.atom.length {
            return self.string_length_value(object);
        }
        self.heap.string(object)?;
        if !self.string_field_site_cacheable(p, atom) {
            return None;
        }
        // A name the chain lacks, as an absent `type`, is `undefined` by a data walk of the
        // prototype chain, which the string's own index and `length` keys never shadow. A
        // present one the site has not recorded is left to the general read, which records
        // it (`get_string_field_miss`), so the site's later reads hit.
        self.string_prototype_field_hit(site).or_else(|| self.absent_primitive_field(self.proto.string, atom))
    }

    /// `undefined` for a name `prototype`'s chain lacks, by a data walk. A metadata descriptor (a
    /// Lua string metatable) answers reads through its `__index` hook, not its own names, so its
    /// reads are left to the general path.
    fn absent_primitive_field(&self, prototype: Value, atom: Atom) -> Option<Value> {
        if self.object_data(prototype)?.is_meta_descriptor() {
            return None;
        }
        match self.plain_property_lookup(prototype, PropertyKey::string(atom))? {
            None => Some(Value::UNDEFINED),
            Some(_) => None,
        }
    }

    fn cached_typed_string_field_hit(
        &mut self,
        object: Value,
        atom: Atom,
        site: u16,
    ) -> Option<Value> {
        self.heap.string(object)?;
        if self.atom.meta_hooks.index_mutated {
            return None;
        }
        let tbl = self.typed_string_index_table()?;
        let tbl_data = self.object_data(tbl)?;
        if tbl_data.has_meta_descriptor() {
            return None;
        }
        let cache = self.field_cache_entry(site);
        if cache.holder == NO_FIELD_HOLDER && cache.receiver == tbl_data.exact_shape() {
            // SAFETY: exact shape and slot were recorded together for an own data property on tbl.
            let value = unsafe { self.heap.property_get_flat(tbl_data, cache.slot as usize) };
            if !value.is_deleted() {
                return Some(value);
            }
        }
        self.miss_typed_string_field(tbl, atom, site)
    }

    #[inline(always)]
    fn typed_string_index_table(&mut self) -> Option<Value> {
        let proto_data = self.object_data(self.proto.string)?;
        if let Some((shape, slot)) = self.atom.meta_hooks.string_index_slot
            && proto_data.exact_shape() == shape
            && let Some(tbl) = self.heap.property_get(proto_data, usize::from(slot))
            && (tbl.direct_object_index().is_some() || tbl.direct_array_index().is_some())
        {
            return Some(tbl);
        }
        self.slow_typed_string_index_table()
    }

    #[cold]
    #[inline(never)]
    fn slow_typed_string_index_table(&mut self) -> Option<Value> {
        let idx_atom = self.meta_hook_atom(crate::vm::meta_hooks::MetaHook::Index)?;
        let proto_data = self.object_data(self.proto.string)?;
        let proto_shape = proto_data.exact_shape();
        let tbl = if proto_data.exact_shape() == proto_data.shape()
            && let Some(slot) = self.shape_slot(proto_data.shape(), idx_atom)
            && !self
                .property_attributes(self.proto.string, PropertyKey::string(idx_atom))
                .is_some_and(|attributes| attributes.accessor)
            && let Some(tbl) = self
                .object_data(self.proto.string)
                .and_then(|d| self.heap.property_get(d, slot))
        {
            if let Ok(slot) = u16::try_from(slot) {
                self.atom.meta_hooks.string_index_slot = Some((proto_shape, slot));
            }
            tbl
        } else {
            self.plain_property_lookup(self.proto.string, PropertyKey::string(idx_atom))??
        };
        (self
            .object_data(tbl)
            .is_some_and(|d| !d.has_meta_descriptor())
            && self.call_target(tbl).is_err())
        .then_some(tbl)
    }

    #[cold]
    #[inline(never)]
    fn miss_typed_string_field(&mut self, tbl: Value, atom: Atom, site: u16) -> Option<Value> {
        let tbl_data = self.object_data(tbl)?;
        let tbl_shape = tbl_data.exact_shape();
        if tbl_data.exact_shape() == tbl_data.shape()
            && let Some(slot) = self.shape_slot(tbl_data.shape(), atom)
            && slot < FIELD_CACHE_SLOT_CAPACITY
            && !self
                .property_attributes(tbl, PropertyKey::string(atom))
                .is_some_and(|attributes| attributes.accessor)
            && let Some(value) = self.object_data(tbl).and_then(|d| self.heap.property_get(d, slot))
        {
            let cache_site = self.field_cache_index(site);
            self.record_field_cache(cache_site, FieldCache::own(tbl_shape, slot as u16));
            return Some(value);
        }
        match self.plain_property_lookup(tbl, PropertyKey::string(atom)) {
            Some(Some(value)) => Some(value),
            Some(None) => Some(Value::UNDEFINED),
            None => None,
        }
    }

    /// A number, boolean, symbol or bigint primitive's `GetField` where no lookup can run guest
    /// code: the data its primitive prototype's chain holds under `atom`, or `undefined` for a
    /// name the chain lacks (an absent feature test such as `value.isColor`), as
    /// `get_property` finds it. An accessor, an exotic link and a name `primitive_read_holder`
    /// answers with a builtin where the prototype holds none are left to the general read.
    pub fn cached_primitive_field_hit(&self, object: Value, atom: Atom) -> Option<Value> {
        let prototype = self
            .primitive_prototype(object)
            .filter(|_| !self.heap.is_string(object))?;
        if self.object_data(prototype)?.is_meta_descriptor() {
            return None;
        }
        match self.plain_property_lookup(prototype, PropertyKey::string(atom))? {
            Some(value) => Some(value),
            None if matches!(
                self.atom_name(atom),
                "toString" | "valueOf" | "toFixed" | "toPrecision"
            ) =>
            {
                None
            }
            None => Some(Value::UNDEFINED),
        }
    }

    /// Whether a string primitive's read of `atom` in `p` can take the `String.prototype`
    /// data property its site caches (`string_prototype_field_hit`): specialized code
    /// reading neither `length` nor an index, which the string itself answers, nor a name
    /// no shape answers. It depends on the site alone, so a handler checks it once.
    #[inline]
    pub fn string_field_site_cacheable(&self, p: &ResidualProgram, atom: Atom) -> bool {
        p.key_rule != crate::bytecode::KeyRule::TypedValue
            && atom != self.atom.length
            && self.specialized
            && p.specialized
            && !self.atom_class(atom).contains(AtomClass::ARRAY_INDEX)
            && self.field_cache_atom_eligible(atom)
    }

    /// The `String.prototype` data property site `site` caches, at a site that
    /// `string_field_site_cacheable` admits.
    #[inline(always)]
    pub fn string_prototype_field_hit(&self, site: u16) -> Option<Value> {
        self.prototype_field_hit(self.proto.string, site)
    }

    /// Whether a number primitive's read of `atom` in `p` can take the `Number.prototype`
    /// data property its site caches (`number_prototype_field_hit`): a number has no own
    /// properties, so any name the field cache admits.
    #[inline]
    pub fn number_field_site_cacheable(&self, p: &ResidualProgram, atom: Atom) -> bool {
        self.specialized
            && p.specialized
            && self.proto.number.is_heap()
            && self.field_cache_atom_eligible(atom)
    }

    /// The `Number.prototype` data property site `site` caches.
    #[inline(always)]
    pub fn number_prototype_field_hit(&self, site: u16) -> Option<Value> {
        self.prototype_field_hit(self.proto.number, site)
    }

    /// The data property of `prototype`'s own storage that site `site` caches.
    #[inline(always)]
    fn prototype_field_hit(&self, prototype: Value, site: u16) -> Option<Value> {
        let prototype = self.heap.object_record(prototype)?;
        // SAFETY: the active program's layout reserves every compiler-emitted site.
        let cache = self.field_cache_entry(site);
        // An entry records only a non-dictionary shape, which the exact shape matches only
        // outside dictionary storage; a polymorphic site's other entries take the walk.
        (cache.holder == NO_FIELD_HOLDER && cache.receiver == prototype.exact_shape())
            // SAFETY: the shape and its own data slot were recorded together on the miss path.
            .then(|| unsafe { self.heap.property_get_flat(prototype, cache.slot as usize) })
    }

    /// The field cache's answer for an object cell other than a string or a
    /// proxy: a hit, a miss at the resolved site, or no cacheable receiver.
    #[inline(always)]
    pub(super) fn object_field_cache_read(
        &self,
        cell: &Cell,
        atom: Atom,
        site: u16,
    ) -> FieldCacheRead {
        self.receiver_field_cache_read(
            self.shape_property_lookup_cell(cell, self.atom_class(atom)),
            atom,
            site,
        )
    }

    /// The field cache's answer for a receiver whose shape answers the read (`None`: it
    /// does not).
    #[inline(always)]
    pub(super) fn receiver_field_cache_read(
        &self,
        receiver: Option<&Object>,
        atom: Atom,
        site: u16,
    ) -> FieldCacheRead {
        let Some(receiver) = receiver else {
            return FieldCacheRead::Generic;
        };
        let site = self.field_cache_index(site);
        match self
            .cached_field_value(site, receiver)
            .or_else(|| self.cached_holder_field_value(site, receiver, atom))
        {
            Some(hit) => FieldCacheRead::Hit(hit),
            None => FieldCacheRead::Miss(site),
        }
    }

    #[inline(always)]
    pub(super) fn cached_field_value(
        &self,
        site: usize,
        receiver: &Object,
    ) -> Option<FieldCacheHit> {
        let receiver_shape = receiver.shape();
        // SAFETY: the active program's layout reserves every compiler-emitted site.
        let cache = unsafe { self.field.caches.get_unchecked(site) };
        if cache.receiver == receiver_shape && cache.holder == NO_FIELD_HOLDER {
            // SAFETY: receiver shape and slot were recorded together for an
            // own data property on the cache miss path.
            let value = unsafe {
                self.heap
                    .property_get_unchecked(receiver, cache.slot as usize)
            };
            return Some(FieldCacheHit { value });
        }
        if let Some(cache) = self.megamorphic_field_cache(site, receiver_shape, NO_FIELD_HOLDER) {
            // SAFETY: the table is keyed by the immutable receiver shape.
            let value = unsafe {
                self.heap
                    .property_get_unchecked(receiver, cache.slot as usize)
            };
            return Some(FieldCacheHit { value });
        }
        None
    }

    /// The monomorphic prototype-holder hit when the immediate prototype is an ordinary object;
    /// any other holder takes `cached_holder_field_value` on the uncached path.
    #[inline(always)]
    pub(super) fn cached_ordinary_holder_field_value(
        &self,
        site: usize,
        receiver: &Object,
    ) -> Option<FieldCacheHit> {
        // SAFETY: the active program's layout reserves every compiler-emitted site.
        self.ordinary_holder_entry_value(unsafe { self.field.caches.get_unchecked(site) }, receiver)
    }

    /// `cached_ordinary_holder_field_value` of the site entry `cache`.
    #[inline(always)]
    pub(super) fn ordinary_holder_entry_value(
        &self,
        cache: FieldCache,
        receiver: &Object,
    ) -> Option<FieldCacheHit> {
        if cache.holder == NO_FIELD_HOLDER || cache.receiver != receiver.exact_shape() {
            return None;
        }
        // Most prototypes are object records, read from the stored link without decoding it
        // or the cell families' dispatch.
        let holder = match receiver.proto_link().object_record_id() {
            Some(record) => self.heap.object_record_by_id(record),
            None => self.heap.object(receiver.proto())?,
        };
        if !cached_holder_matches(holder, cache.holder) {
            return None;
        }
        // SAFETY: both immutable shapes and the property slot were recorded together after
        // confirming an immediate-prototype data property; the exact holder match rules out
        // a dictionary.
        let value = unsafe {
            self.heap
                .holder_property_get_flat(holder, cache.slot as usize)
        };
        Some(FieldCacheHit { value })
    }

    #[inline(always)]
    pub(super) fn cached_holder_field_value(
        &self,
        site: usize,
        receiver: &Object,
        atom: Atom,
    ) -> Option<FieldCacheHit> {
        // A record prototype (an object's, or an array's as `Array.prototype`) is the holder as
        // it stands: entries record only holder shapes whose lookup answered the atom
        // (`shape_property_lookup`), and a shape fixes its dictionary state and keys, so a
        // matching entry proves what the lookup would. An array's length and elements are no
        // shape slots, so no entry names them.
        let holder = match self.heap.record_prototype(receiver) {
            Some(holder) => holder,
            None => self.non_record_hit_holder(receiver.proto(), atom)?,
        };
        // SAFETY: the active program's layout reserves every compiler-emitted site.
        let cache = unsafe { self.field.caches.get_unchecked(site) };
        let cache = if cache.receiver == receiver.shape() && cache.holder == holder.shape() {
            cache
        } else {
            self.megamorphic_field_cache(site, receiver.shape(), holder.shape())?
        };
        let value = unsafe {
            // SAFETY: both immutable shapes and the property slot were recorded
            // together after confirming an immediate-prototype data property.
            self.heap
                .property_get_unchecked(holder, cache.slot as usize)
        };
        Some(FieldCacheHit { value })
    }

    /// The holder of a field cache hit whose prototype `proto` is not a record. For an atom
    /// outside `AtomClass::FAMILY_SENSITIVE` (and not `length`), an object without exotic
    /// access answers exactly as `shape_property_lookup` does: its shape then decides the
    /// rest. The atom is fixed per site and the exotic bit is the holder's own header word,
    /// so the lookup's per-family rules are not re-run here. A dictionary holder needs no test
    /// of its own: it carries a dictionary shape id, which no recorded holder shape equals (the
    /// same argument as `cached_holder_matches`). Every other case is decided by the lookup,
    /// which is also what a cache hit compares against.
    #[inline(always)]
    pub(super) fn non_record_hit_holder(&self, proto: Value, atom: Atom) -> Option<&Object> {
        if let Some(holder) = self.heap.object(proto)
            && !holder.has_exotic_access()
            && atom != self.atom.length
            && !self
                .atom_class(atom)
                .intersects(AtomClass::FAMILY_SENSITIVE)
        {
            return Some(holder);
        }
        self.shape_property_lookup(proto, atom)
    }

    #[cold]
    #[inline(never)]
    pub(super) fn get_string_field_miss(
        &mut self,
        p: &ResidualProgram,
        primitive: Value,
        prototype: Value,
        atom: Atom,
        site: usize,
    ) -> Result<Value, JsError> {
        if self
            .property_attributes(prototype, PropertyKey::string(atom))
            .is_some_and(|attributes| attributes.accessor)
        {
            return self.get_property_with_receiver(p, prototype, atom, primitive);
        }
        let Some(receiver) = self.shape_property_lookup(prototype, atom) else {
            return self.get_property(p, primitive, atom);
        };
        if let Some(slot) = self.shape_slot(receiver.shape(), atom)
            && let Some(value) = self.heap.property_get(receiver, slot)
        {
            if slot < FIELD_CACHE_SLOT_CAPACITY {
                self.record_field_cache(
                    site,
                    FieldCache {
                        receiver: receiver.shape(),
                        holder: NO_FIELD_HOLDER,
                        slot: slot as u16,
                        holder_id: NO_FIELD_HOLDER_LAYOUT,
                    },
                );
            }
            return Ok(value);
        }
        self.get_property(p, primitive, atom)
    }

    #[cold]
    #[inline(never)]
    pub(in crate::vm) fn get_field_miss(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        site: usize,
    ) -> Result<Value, JsError> {
        // A getter the site's accessor entry answers is the `[[Get]]` result's whole
        // computation: its call with the receiver, without the data walk, which it would fail.
        // A trivial getter's forward is that call's value (getters-as-calls.md).
        match self.getter_entry_read(object, site) {
            super::super::accessor_cache::GetterEntryRead::Answer(value, _) => return Ok(value),
            super::super::accessor_cache::GetterEntryRead::Call(getter) => {
                return self.call_value(p, getter, object, &[]);
            }
            super::super::accessor_cache::GetterEntryRead::Miss => {}
        }
        if let Some(getter) = self.cached_getter_after_miss(object, atom, site) {
            return self.call_value(p, getter, object, &[]);
        }
        if let Some(value) = self.field_miss_data_value(object, atom, site) {
            return Ok(value);
        }
        self.record_accessor_field_cache(object, atom, site, false);
        let getter = self.cached_field_getter(object, atom, site);
        match getter {
            Some(getter) => self.call_value(p, getter, object, &[]),
            None => self.get_property(p, object, atom),
        }
    }
}
