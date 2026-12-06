//! Own-field store hits: logged and unlogged primary stores, narrow and polymorphic stores.

use super::*;

impl Vm {
    /// The global object's own data field a by-name load's hint (an own entry) names, its
    /// values flat or behind extras (`Heap::global_field_hit`).
    #[inline(always)]
    pub fn global_field_hint_hit(&self, hint: FieldCache) -> Option<Value> {
        let receiver = self
            .heap
            .object_record_by_id(self.core.realm.globals.direct_object_index()?);
        // SAFETY: as for `own_field_entry_hit`; the hint is an own entry of the global object.
        unsafe {
            self.core
                .heap
                .global_field_hit(receiver, hint.receiver, hint.slot)
        }
    }

    /// The value the field cache entry `cache` proves for the direct object `object`: its own
    /// data field where the entry names no holder, else that of its prototype, an object
    /// record; `None` where either shape differs. The primary own and record-holder reads
    /// make it of their site's entry; a call's read memo makes it of a copy, which holds
    /// while the shapes it names do.
    #[inline(always)]
    pub fn record_field_entry_hit(&self, cache: FieldCache, object: Value) -> Option<Value> {
        let receiver = self
            .core
            .heap
            .object_record_by_id(object.direct_object_index()?);
        if cache.holder == NO_FIELD_HOLDER {
            let value = self.own_field_entry_hit(cache, receiver);
            #[cfg(feature = "profile-field-primitives")]
            if value.is_some() {
                self.core
                    .profile
                    .field_primitives
                    .hit(crate::profile::field_primitives::Path::HintOwnRead);
            }
            return value;
        }
        let holder = self
            .heap
            .object_record_by_id(receiver.proto_link().object_record_id()?);
        if cache.receiver != receiver.exact_shape() || !cached_holder_matches(holder, cache.holder)
        {
            return None;
        }
        #[cfg(feature = "profile-field-primitives")]
        self.core
            .profile
            .field_primitives
            .hit(crate::profile::field_primitives::Path::HintHolderRead);
        // SAFETY: as `cached_ordinary_holder_field_value`.
        Some(unsafe {
            self.core
                .heap
                .holder_property_get_flat(holder, cache.slot as usize)
        })
    }

    /// The store `cached_field_store_hit` makes to an own data field of a direct object that
    /// the site's primary entry names, without its other tiers. Without `LOGS`, `false` also
    /// leaves a store the write barrier logs (`Heap::record_property_set_flat`).
    #[inline(always)]
    pub fn primary_own_field_store_hit<const LOGS: bool>(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        value: Value,
        site: u16,
        layout: crate::heap::PropertyStoreLayout,
    ) -> bool {
        debug_assert!(self.specialized_operations_enabled(p));
        if self.method_caches_may_name(atom) {
            return false;
        }
        let Some(record_id) = object.direct_object_index() else {
            // An object without a record, as a RegExp's `lastIndex` store reaches, out of line.
            return LOGS && self.primary_cell_field_store_hit(object, value, site, layout);
        };
        // SAFETY: the active program's layout reserves every compiler-emitted site.
        let cache = self.field_cache_entry(site);
        let stored = (!LOGS && self.primary_site_store(object, value, site))
            || self.store_record_field_entry::<LOGS>(record_id, cache, value, layout);
        if !stored {
            return false;
        }
        #[cfg(feature = "profile-field-primitives")]
        self.core.profile.field_primitives.hit(if LOGS {
            crate::profile::field_primitives::Path::PrimaryStoreLogged
        } else {
            crate::profile::field_primitives::Path::PrimaryStoreNoLog
        });
        self.core.profile.field_cache_hit(0, 0);
        true
    }

    /// Store through an own-data entry's exact shape/slot proof. Both table entries and
    /// instruction hints use this operation; the caller has excluded method-observable writes.
    #[inline(always)]
    fn store_record_field_entry<const LOGS: bool>(
        &mut self,
        record_id: u32,
        cache: FieldCache,
        value: Value,
        layout: crate::heap::PropertyStoreLayout,
    ) -> bool {
        if !LOGS
            && layout == crate::heap::PropertyStoreLayout::Preserve
            && self.hinted_unlogged_store(record_id, cache, value)
        {
            return true;
        }
        let receiver = self.core.heap.object_record_by_id(record_id);
        if cache.receiver != receiver.exact_shape() || cache.holder != NO_FIELD_HOLDER {
            return false;
        }
        // The barrier's one test for this store. Without `LOGS` a logged store is left to the
        // caller; with it, a logged store takes the barriered store below.
        let logged = self.core.heap.object_store_logs(record_id, value);
        if logged && !LOGS {
            return false;
        }
        if !logged {
            let plain_arena = receiver.plain_arena_start().is_some();
            return self.store_unlogged_record_field(record_id, cache, value, layout, plain_arena);
        }
        // SAFETY: this exact own-data shape proves the slot outside dictionary storage.
        unsafe {
            self.core.heap.record_property_set_flat::<LOGS>(
                record_id,
                usize::from(cache.slot),
                value,
                layout,
            )
        }
    }

    /// The unlogged store `store_record_field_entry` makes through a hint: one compare proves the
    /// exact shape and the arena form (`Object::formed_plain_start`), then the store gate; any
    /// other form takes the staged store. A refusal changes nothing, so an observed arena's store
    /// goes on to the flat store.
    fn hinted_unlogged_store(&mut self, record_id: u32, cache: FieldCache, value: Value) -> bool {
        // SAFETY: a direct object's live record; the exact shape covers the slot.
        cache.holder == NO_FIELD_HOLDER
            && unsafe {
                crate::staged::store::concrete_own_store(
                    &mut self.core.heap,
                    record_id,
                    cache.receiver,
                    false,
                    cache.slot,
                    value,
                )
            }
    }

    /// The store of `store_record_field_entry` whose barrier logs nothing: a plain arena run whose
    /// slot already holds the value's class takes no join and no settling, and the rest is an
    /// unlogged store of the slot.
    fn store_unlogged_record_field(
        &mut self,
        record_id: u32,
        cache: FieldCache,
        value: Value,
        layout: crate::heap::PropertyStoreLayout,
        plain_arena: bool,
    ) -> bool {
        if plain_arena
            // SAFETY: the exact shape holds the slot; the record's values are a plain arena run; the barrier admitted the store.
            && unsafe { self.core.heap.held_arena_store(record_id, cache.receiver, cache.slot, value) }
        {
            return true;
        }
        // SAFETY: this exact own-data shape proves the slot outside dictionary storage; the barrier admitted the store.
        unsafe {
            self.core.heap.record_property_set_unlogged(
                record_id,
                usize::from(cache.slot),
                value,
                layout,
            )
        }
    }

    /// A monomorphic store's copied entry, with the no-log/preserve-layout admission of
    /// `primary_own_field_store_hit::<false>`: where the arena keeps slot representations
    /// (`TRACKED`), observed by them; otherwise with no call
    /// (`Heap::record_property_set_unobserved`), which refuses an observed store. Refusal
    /// leaves the logged path to the caller.
    #[inline(always)]
    pub fn hinted_primary_field_store_hit<const TRACKED: bool>(
        &mut self,
        hint: FieldCache,
        object: Value,
        atom: Atom,
        value: Value,
    ) -> bool {
        if self.method_caches_may_name(atom) {
            return false;
        }
        let Some(record_id) = object.direct_object_index() else {
            return false;
        };
        if hint.holder != NO_FIELD_HOLDER {
            return false;
        }
        if !self.hinted_store::<TRACKED>(record_id, hint, value) {
            return false;
        }
        #[cfg(feature = "profile-field-primitives")]
        self.core
            .profile
            .field_primitives
            .hit(crate::profile::field_primitives::Path::HintedPrimaryStore);
        self.core.profile.field_cache_hit(0, 0);
        true
    }

    /// The store of `value` into the direct record `record_id` at the hint's slot, through the
    /// tracked store where `TRACKED` and the unobserved store otherwise; `false` where it refuses.
    #[inline]
    fn hinted_store<const TRACKED: bool>(
        &mut self,
        record_id: u32,
        hint: FieldCache,
        value: Value,
    ) -> bool {
        // SAFETY: a direct object Value names a live record; the hint's slot is one its shape covers.
        unsafe {
            if TRACKED {
                self.core
                    .heap
                    .hinted_tracked_store(record_id, hint.receiver, hint.slot, value)
            } else {
                crate::staged::store::concrete_own_store(
                    &mut self.core.heap,
                    record_id,
                    hint.receiver,
                    true,
                    hint.slot,
                    value,
                )
            }
        }
    }

    /// `hinted_primary_field_store_hit` of a site whose objects keep narrow runs
    /// (`lane_set_field_narrow`): the value's narrow form in place (`concrete_narrow_store`).
    #[inline(always)]
    pub fn hinted_narrow_field_store_hit(
        &mut self,
        hint: FieldCache,
        object: Value,
        atom: Atom,
        value: Value,
    ) -> bool {
        if self.method_caches_may_name(atom) || hint.holder != NO_FIELD_HOLDER {
            return false;
        }
        let Some(record_id) = object.direct_object_index() else {
            return false;
        };
        // SAFETY: a direct object Value names a live record; the hint's slot is one its shape covers.
        unsafe {
            crate::staged::store::concrete_narrow_store(
                &mut self.core.heap,
                record_id,
                hint.receiver,
                hint.slot,
                value,
            )
        }
    }

    /// `primary_own_field_store_hit` of an object in a slot cell: its exact shape the site's
    /// own entry (`Heap::cell_property_set_exact`).
    #[inline(never)]
    fn primary_cell_field_store_hit(
        &mut self,
        object: Value,
        value: Value,
        site: u16,
        layout: crate::heap::PropertyStoreLayout,
    ) -> bool {
        let cache = self.field_cache_entry(site);
        let (shape, slot) = (cache.receiver, cache.slot as usize);
        // SAFETY: a recorded own entry names a non-dictionary shape holding `slot`.
        cache.holder == NO_FIELD_HOLDER
            && unsafe {
                self.core
                    .heap
                    .cell_property_set_exact(object, shape, slot, value, layout)
            }
            && {
                self.core.profile.field_cache_hit(0, 0);
                true
            }
    }

    /// `primary_own_field_store_hit` at a site past one shape (`field_site_polymorphic`): the
    /// own-data slot its megamorphic entries, inline or hashed, record for the receiver's
    /// exact shape, stored with the write barrier; the own entry that hit, a store record's
    /// hint (`hinted_own_field_store_hit`).
    #[inline(always)]
    pub fn polymorphic_own_field_store_hit(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        value: Value,
        site: u16,
        layout: crate::heap::PropertyStoreLayout,
    ) -> Option<FieldCache> {
        debug_assert!(self.specialized_operations_enabled(p));
        if self.method_caches_may_name(atom) {
            return None;
        }
        let record_id = object.direct_object_index()?;
        let receiver = self.core.heap.object_record_by_id(record_id);
        let (index, shape) = (self.field_cache_index(site), receiver.exact_shape());
        let slot = self
            .inline_megamorphic_field_slot(index, shape)
            .or_else(|| self.hashed_megamorphic_own_field_slot(index, shape))?;
        // SAFETY: as for `primary_own_field_store_hit`: the entry was recorded for this exact
        // shape's own data slot.
        if !unsafe {
            self.core.heap.record_property_set_flat::<true>(
                record_id,
                usize::from(slot),
                value,
                layout,
            )
        } {
            return None;
        }
        self.core.profile.field_cache_hit(POLYMORPHIC_HIT_TIER, 0);
        #[cfg(feature = "profile-field-primitives")]
        self.core
            .profile
            .field_primitives
            .hit(crate::profile::field_primitives::Path::PolymorphicStore);
        Some(FieldCache::own(shape, slot))
    }

    /// `polymorphic_own_field_store_hit` through the own entry a store record's hint names
    /// (`LaneInstruction::field_hint`), which an earlier hit of the site's entries proved for
    /// the receiver's exact shape: `false` where the shape differs or the store is refused.
    #[inline(always)]
    pub fn hinted_own_field_store_hit(
        &mut self,
        hint: FieldCache,
        object: Value,
        atom: Atom,
        value: Value,
    ) -> bool {
        if self.method_caches_may_name(atom) {
            return false;
        }
        let Some(record_id) = object.direct_object_index() else {
            return false;
        };
        if !self.store_record_field_entry::<true>(
            record_id,
            hint,
            value,
            crate::heap::PropertyStoreLayout::MayWiden,
        ) {
            return false;
        }
        #[cfg(feature = "profile-field-primitives")]
        self.core
            .profile
            .field_primitives
            .hit(crate::profile::field_primitives::Path::HintedStore);
        self.core.profile.field_cache_hit(POLYMORPHIC_HIT_TIER, 0);
        true
    }
}
