//! Own-field cache hits: compiled probes, primary own and chained reads, and formed entries.

use super::*;

impl Vm {
    /// `cached_field_hit` for compiled code's probe (`compiled::field_get_in_lane`), which also
    /// answers from a polymorphic site's prototype-held entries, keyed by both exact shapes.
    /// The interpreter's reads leave that tier to their miss path, which also records the
    /// site's entries: answering them here left postcss's `cloneNode` reading a stale
    /// `constructor` (JetStream postcss-wtb), whose cause remains open (Linear TOD-121).
    pub fn compiled_field_hit(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        site: u16,
    ) -> FieldCacheProbe {
        let probe = self.cached_field_hit(p, object, site);
        if !matches!(probe, FieldCacheProbe::OrdinaryMiss) {
            return probe;
        }
        let Some(receiver) = self.heap.object(object) else {
            return probe;
        };
        // The holder is an object record, as most prototypes are, or another cell, as
        // `Array.prototype` of an array receiver (`ordinary_holder_entry_value`).
        let holder = match receiver.proto_link().object_record_id() {
            Some(record) => Some(self.heap.object_record_by_id(record)),
            None => self.heap.object(receiver.proto()),
        };
        if let Some(holder) = holder
            && let Some(cache) = self.megamorphic_field_cache(
                self.field_cache_index(site),
                receiver.exact_shape(),
                holder.exact_shape(),
            )
        {
            // SAFETY: as `ordinary_holder_entry_value`: the entry was recorded for an
            // immediate-prototype data property of these exact shapes.
            return FieldCacheProbe::Hit(unsafe {
                self.heap
                    .holder_property_get_flat(holder, cache.slot as usize)
            });
        }
        probe
    }

    /// Probe own and holder entries using the shape pinned by the receiver.
    #[inline(always)]
    pub fn cached_field_hit(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        site: u16,
    ) -> FieldCacheProbe {
        if !(self.specialized && p.specialized) {
            return FieldCacheProbe::Ineligible;
        }
        let Some(receiver) = self.heap.object(object) else {
            return FieldCacheProbe::Ineligible;
        };
        let index = self.field_cache_index(site);
        if let Some(hit) = self.cached_field_value(index, receiver) {
            self.profile
                .field_cache_hit(usize::from(hit.tier), hit.depth);
            return FieldCacheProbe::Hit(hit.value);
        }
        // A namespace answers by its bindings and a proxy by its handler: no tier below
        // records either, so neither walks them.
        if receiver.has_exotic_access()
            && (receiver.is_module_namespace() || self.proxy_parts(object).is_some())
        {
            return FieldCacheProbe::Ineligible;
        }
        if let Some(hit) = self.cached_ordinary_holder_field_value(index, receiver) {
            self.profile
                .field_cache_hit(usize::from(hit.tier), hit.depth);
            return FieldCacheProbe::Hit(hit.value);
        }
        self.cell_or_inherited_field_probe(p, object, site)
    }

    /// The tiers the lane's own handlers read past the ordinary holder: a receiver a heap cell
    /// holds (whose ordinary holder entry `cached_ordinary_holder_field_value` has already
    /// probed), and a field inherited from beyond the immediate prototype.
    fn cell_or_inherited_field_probe(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        site: u16,
    ) -> FieldCacheProbe {
        if let Some(value) = self
            .cell_own_field_hit(p, object, site)
            .or_else(|| self.inherited_field_hit(p, object, site))
        {
            return FieldCacheProbe::Hit(value);
        }
        FieldCacheProbe::OrdinaryMiss
    }

    /// The own data field of a direct object that the site's primary entry names: the read
    /// `cached_field_hit` answers first, without its other tiers.
    #[inline(always)]
    pub fn primary_own_field_hit(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        site: u16,
    ) -> Option<Value> {
        debug_assert!(self.specialized_operations_enabled(p));
        debug_assert!(self.field_cache_index(site) < self.field_caches.len());
        let (entries, records) = (
            self.active_field_entries as u64,
            self.heap.object_record_base()? as u64,
        );
        let offset =
            usize::from(site) as u64 * super::super::NATIVE_FIELD_CACHE_LAYOUT.entry_size as u64;
        // SAFETY: `active_field_entries` is the running program's table (`field_cache_entry`), the
        // site one of its sites, and the record table and arena the heap's own; the read ends here.
        let value = unsafe {
            crate::staged::concrete_site_own_read(
                self.heap.arena_values_base(),
                (entries, records),
                object,
                offset,
            )
        }?;
        #[cfg(feature = "profile-field-primitives")]
        self.profile
            .field_primitives
            .hit(crate::profile::field_primitives::Path::PrimaryOwnRead);
        self.profile.field_cache_hit(0, 0);
        Some(value)
    }

    /// The two reads of a nested lookup, `base.first.second`, through the primary entries of both
    /// sites: `primary_own_field_hit` of each, the tables proved once (`staged::entry::site_chain`).
    #[inline(always)]
    pub fn primary_own_chain_hit(
        &mut self,
        p: &ResidualProgram,
        base: Value,
        (first, second): (u16, u16),
    ) -> Option<Value> {
        debug_assert!(self.specialized_operations_enabled(p));
        let (entries, records) = (
            self.active_field_entries as u64,
            self.heap.object_record_base()? as u64,
        );
        let offset =
            |site: u16| u64::from(site) * super::super::NATIVE_FIELD_CACHE_LAYOUT.entry_size as u64;
        // SAFETY: as `primary_own_field_hit`, for both sites.
        let value = unsafe {
            crate::staged::concrete_site_own_chain(
                self.heap.arena_values_base(),
                (entries, records),
                base,
                (offset(first), offset(second)),
            )
        }?;
        // One hit for each of the two reads.
        self.profile.field_cache_hit(0, 0);
        self.profile.field_cache_hit(0, 0);
        Some(value)
    }

    /// The store of `value` through the site's primary entry into the own data field of a direct
    /// object, where the write barrier needs no log (`staged::entry::site_store`): the store
    /// `primary_own_field_store_hit::<false>` makes first.
    #[inline(always)]
    pub(super) fn primary_site_store(&mut self, object: Value, value: Value, site: u16) -> bool {
        let Some(records) = self.heap.object_record_base() else {
            return false;
        };
        let offset =
            usize::from(site) as u64 * super::super::NATIVE_FIELD_CACHE_LAYOUT.entry_size as u64;
        // SAFETY: as `primary_own_field_hit`, with the heap that owns the record table.
        unsafe {
            crate::staged::concrete_site_store(
                &self.heap,
                (self.active_field_entries as u64, records as u64),
                object,
                offset,
                value,
            )
        }
    }

    /// The own data field the holderless field cache entry `cache` proves for `receiver`;
    /// `None` where its shape differs.
    #[inline(always)]
    pub(in crate::vm) fn own_field_entry_hit(
        &self,
        cache: FieldCache,
        receiver: &Object,
    ) -> Option<Value> {
        // The exact shape matches only outside dictionary storage (`Object::exact_shape`); the
        // read is the staged `[GuardShape, LoadSlot]`, which the native tiers run from the same rows.
        // SAFETY: as for `cached_field_hit`; the exact match rules out a dictionary.
        unsafe {
            self.heap
                .own_field_hit(receiver, cache.receiver, cache.slot)
        }
    }

    /// `own_field_entry_hit` through a lane record's own-field hint (`form_hint`), whose
    /// receiver is a layout id: one compare proves the shape and storage form.
    #[inline(always)]
    pub fn own_field_hint_hit<const FORM: u32>(
        &self,
        hint: FieldCache,
        receiver: &Object,
    ) -> Option<Value> {
        // SAFETY: as for `own_field_entry_hit`; the hint's shape is an own entry's.
        unsafe {
            self.heap
                .own_field_hint_hit::<FORM>(receiver, hint.receiver, hint.slot)
        }
    }

    /// `entry`, an own entry `object` just answered, as a lane record's own-field hint: its
    /// object's layout id (`Object::hint_shape`), which the hinted hits compare
    /// whole (`own_field_hint_hit`, `hinted_primary_field_store_hit`,
    /// `hinted_polymorphic_field_hit`). An entry the object does not match stays as recorded.
    #[inline(always)]
    pub fn form_hint(&self, entry: FieldCache, object: Value) -> FieldCache {
        match self.heap.record_object_value(object) {
            Some(receiver)
                if entry.holder == NO_FIELD_HOLDER && receiver.exact_shape() == entry.receiver =>
            {
                FieldCache {
                    receiver: receiver.hint_shape(),
                    ..entry
                }
            }
            _ => entry,
        }
    }

    /// `entry`, which just answered a read of the direct object `object`, as a call memo's step
    /// (`record_field_formed_hit`): its receiver shape, and its holder's where it names one,
    /// as layout ids (`Object::hint_shape`), so each compare also proves the storage
    /// form. An entry the objects do not match stays as recorded.
    pub fn formed_entry(&self, entry: FieldCache, object: Value) -> FieldCache {
        let Some(receiver) = object
            .direct_object_index()
            .map(|id| self.heap.object_record_by_id(id))
        else {
            return entry;
        };
        if receiver.exact_shape() != entry.receiver {
            return entry;
        }
        if entry.holder == NO_FIELD_HOLDER {
            return FieldCache {
                receiver: receiver.hint_shape(),
                ..entry
            };
        }
        match receiver
            .proto_link()
            .object_record_id()
            .map(|id| self.heap.object_record_by_id(id))
        {
            Some(holder) if cached_holder_matches(holder, entry.holder) => FieldCache {
                receiver: receiver.hint_shape(),
                holder: holder.hint_shape(),
                holder_id: NO_FIELD_HOLDER_LAYOUT,
                ..entry
            },
            _ => entry,
        }
    }

    /// `record_field_entry_hit` of a call memo's step (`formed_entry`), whose shapes are whole
    /// auxiliary words: `None` where either differs, storage form included.
    #[inline(always)]
    pub fn record_field_formed_hit(&self, cache: FieldCache, object: Value) -> Option<Value> {
        self.record_field_formed_hit_in(
            cache,
            self.heap.object_record_by_id(object.direct_object_index()?),
        )
    }

    /// `record_field_formed_hit` of a direct object's record.
    #[inline(always)]
    pub fn record_field_formed_hit_in(
        &self,
        cache: FieldCache,
        receiver: &crate::heap::Object,
    ) -> Option<Value> {
        if cache.holder == NO_FIELD_HOLDER {
            return self.own_field_hint_hit::<{ crate::staged::HINTED_FORM }>(cache, receiver);
        }
        let holder = self
            .heap
            .object_record_by_id(receiver.proto_link().object_record_id()?);
        if cache.receiver != receiver.hint_shape() || holder.hint_shape() != cache.holder {
            return None;
        }
        // SAFETY: as for `record_field_entry_hit`: the holder's exact shape holds the slot.
        Some(unsafe {
            self.heap
                .holder_property_get_flat(holder, usize::from(cache.slot))
        })
    }

    /// The own-field hint (`FieldCache::own`) of `object`'s own data property `atom`: its exact
    /// shape and slot, which `record_field_entry_hit` reads while the shape, dictionary or not,
    /// holds. `None` for any other object, dictionary storage, a shape edited in place
    /// (`Vm::owned_shape_edits_in_place`), an accessor or an absent name; with `STORES`, also a read-only one.
    pub fn own_data_field_hint<const STORES: bool>(
        &self,
        object: Value,
        atom: Atom,
    ) -> Option<FieldCache> {
        let receiver = self.heap.object_record_by_id(object.direct_object_index()?);
        // An exotic object's exact shape, or dictionary storage's, is no shape (`Object::exact_shape`).
        let shape = receiver.exact_shape();
        if shape != receiver.shape()
            || self.owned_shape_edits_in_place(shape)
            || self.atom_class(atom).contains(AtomClass::PRIVATE)
        {
            return None;
        }
        let slot = self.shape_slot(shape, atom)?;
        let attributes = self.slot_attributes(receiver, slot)?;
        if attributes.accessor || (STORES && !attributes.writable) {
            return None;
        }
        Some(FieldCache::own(shape, u16::try_from(slot).ok()?))
    }

    /// The field cache entry of the active program's `site`.
    #[inline(always)]
    pub fn field_cache_entry(&self, site: u16) -> FieldCache {
        debug_assert_eq!(
            self.active_field_entries,
            self.field_caches
                .entries_from(self.active_cache_layout().field_base)
        );
        debug_assert!(self.field_cache_index(site) < self.field_caches.len());
        // SAFETY: `active_field_entries` is re-derived whenever the active program or the
        // table changes, and the active program's layout reserves every compiler-emitted site.
        unsafe {
            super::super::site_table::CacheSiteTable::<FieldCache>::load_from(
                self.active_field_entries,
                usize::from(site),
            )
        }
    }
}
