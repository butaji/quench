//! Inherited and holder-cell field hits, and per-site field tier queries.

use super::*;

impl Vm {
    /// The data field a direct object's immediate prototype holds at the site's primary
    /// holder entry: `cached_field_hit`'s holder tier for a site whose primary entry names a
    /// prototype (`field_site_holder`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn primary_holder_field_hit(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        site: u16,
    ) -> Option<Value> {
        debug_assert!(self.specialized_operations_enabled(p));
        let receiver = self.heap.object_record_by_id(object.direct_object_index()?);
        let hit = self.ordinary_holder_entry_value(self.field_cache_entry(site), receiver)?;
        Some(hit.value)
    }

    /// `primary_holder_field_hit` when the receiver's prototype is an object record, the
    /// common holder, read without the cell families' dispatch (`Heap::object`), which is a
    /// call: `None` for any other prototype as for a miss.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn primary_record_holder_field_hit(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        site: u16,
    ) -> Option<Value> {
        debug_assert!(self.specialized_operations_enabled(p));
        let cache = self.field_cache_entry(site);
        if cache.holder == NO_FIELD_HOLDER
            || self.stale_field_chain(|| self.heap.object(object))
        {
            return None;
        }
        self.primary_site_read(object, site)
    }

    /// The primary entry of `site` read by the staged `site_read` row (`staged::concrete_site_read`),
    /// own or prototype-held, over the running program's field table and the heap's record table.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn primary_site_read(&self, object: Value, site: u16) -> Option<Value> {
        let offset = u64::from(site) * super::super::NATIVE_FIELD_CACHE_LAYOUT.entry_size as u64;
        // SAFETY: as `primary_own_field_hit`: the active table, the site one of its sites, and the
        // heap's own record table and arena; the read ends here.
        unsafe {
            crate::staged::concrete_site_read(
                &self.heap,
                self.active.field_entries as u64,
                object,
                offset,
            )
        }
    }

    /// `primary_own_field_hit` for a receiver any heap cell holds, such as a function's own
    /// static field (`Strength.REQUIRED`), which a direct object's record lookup misses.
    #[quench_macros::test_visible]
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn cell_own_field_hit(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        site: u16,
    ) -> Option<Value> {
        debug_assert!(self.specialized_operations_enabled(p));
        let receiver = self.heap.object(object)?;
        // SAFETY: the active program's layout reserves every compiler-emitted site.
        let cache = self.field_cache_entry(site);
        if cache.receiver != receiver.exact_shape().raw()
            || cache.holder != NO_FIELD_HOLDER
            || (self.proto_mutated_after_nil() && self.has_metatable(receiver))
        {
            return None;
        }
        // SAFETY: as for `cached_field_hit`; the exact match rules out a dictionary.
        let value = unsafe { self.heap.property_get_flat(receiver, cache.slot.index()) };
        Some(value)
    }

    /// The hint of a generated own read (`CELL_OWN_SITE`) of `object`, a receiver outside the
    /// object records, at `site`: the receiver's layout id and the slot, where the site's own
    /// entry names the receiver's exact shape (`cell_own_field_hit`'s test).
    pub fn cell_own_hint(&self, object: Value, site: u16) -> Option<(u32, u16)> {
        let receiver = self.heap.object(object)?;
        let cache = self.field_cache_entry(site);
        if cache.receiver != receiver.exact_shape().raw()
            || cache.holder != NO_FIELD_HOLDER
            || (self.proto_mutated_after_nil() && self.has_metatable(receiver))
        {
            return None;
        }
        Some((self.receiver_layout_hint(object)?.raw(), cache.staged_slot()))
    }

    /// `primary_holder_field_hit` for a receiver any heap cell holds, such as a function whose
    /// prototype holds the method (`f.apply`), which a direct object's record lookup misses.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn cell_holder_field_hit(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        site: u16,
    ) -> Option<Value> {
        debug_assert!(self.specialized_operations_enabled(p));
        let receiver = self.heap.object(object)?;
        let hit = self.ordinary_holder_entry_value(self.field_cache_entry(site), receiver)?;
        Some(hit.value)
    }

    /// The data field a direct object inherits from beyond its immediate prototype, at the
    /// site's inherited entry (`cached_inherited_field_value`): `field_miss_data_value`'s
    /// cache hit for a site that has one (`field_site_inherited`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn inherited_field_hit(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        site: u16,
    ) -> Option<Value> {
        self.inherited_field_entry_hit(p, object, site)
            .map(|(value, _)| value)
    }

    /// `inherited_field_hit` with the index of the entry that answered, which a lane record
    /// keeps as its hint (`bake_hint_answer` bakes its answer).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn inherited_field_entry_hit(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        site: u16,
    ) -> Option<(Value, u32)> {
        debug_assert!(self.specialized_operations_enabled(p));
        if self.stale_field_chain(|| self.heap.object(object))
        {
            return None;
        }
        let site = self.field_cache_index(site);
        // SAFETY: as `cached_inherited_field_value`: every site index was installed with its entry.
        let head = unsafe { self.field.inherited_indices.get_unchecked(site) };
        if head != NO_INHERITED_FIELD
            && let Some(value) = self.proved_inherited_entry_value(head, object)
        {
            return Some((value, head));
        }
        self.inherited_field_entry_miss(site, object)
    }

    #[cold]
    #[inline(never)]
    fn inherited_field_entry_miss(&mut self, site: usize, object: Value) -> Option<(Value, u32)> {
        let (receiver, kind) = self.inherited_receiver(object)?;
        let fn_receiver = kind == super::super::field_cache::InheritedReceiver::Function;
        let (value, index) = self.cached_inherited_field_value(site, receiver, fn_receiver)?;
        self.inherited_entry_answers(kind, index).then_some(())?;
        Some((value, index))
    }

    /// `inherited_field_hit` for the site's head entry while it is live for the receiver's shape and prototype: no
    /// chain walk and no call, so a lane handler inlining it saves no registers. `None` leaves any other read to
    /// `inherited_field_hit`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn proved_inherited_field_hit(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        site: u16,
    ) -> Option<Value> {
        debug_assert!(self.specialized_operations_enabled(p));
        // SAFETY: as for `cached_inherited_field_value`.
        let index = unsafe {
            self.field
                .inherited_indices
                .get_unchecked(self.field_cache_index(site))
        };
        if index == NO_INHERITED_FIELD {
            return None;
        }
        self.proved_inherited_entry_value(index, object)
    }

    /// The dependency of inherited hint `index`: the holder's shape its constant was read under
    /// (`Dep::prototype`), so a write to the holder's values retires the record's hint. An absent
    /// name answers from its fact alone, which no prototype value write changes: `None`.
    pub fn inherited_hint_dependency(&self, index: u16) -> Option<quench_rows::Dep> {
        let tables = self.field.tables.borrow();
        let cache = tables.inherited.get(usize::from(index))?;
        cache.answer.holder_shape().map(|shape| quench_rows::Dep::prototype(shape.raw()))
    }

    /// The value inherited entry `index` answers for `object`, where the entry is live for `object`'s shape and
    /// prototype: its answer (`InheritedFieldCache::answer`), which the entry's fact keeps current. The receiver's
    /// layout is adopted on its first use.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn proved_inherited_entry_value(&self, index: u32, object: Value) -> Option<Value> {
        let (receiver, kind) = self.inherited_receiver(object)?;
        let fn_receiver = kind == super::super::field_cache::InheritedReceiver::Function;
        (!self.needs_meta_index_fallback(receiver) && self.inherited_entry_answers(kind, index))
            .then_some(())?;
        let mut tables = self.field.tables.borrow_mut();
        let cache = tables.inherited.get_mut(index as usize)?;
        (cache.receiver != NO_FIELD_RECEIVER && (cache.function_links || !fn_receiver)).then_some(())?;
        // The layout the entry proved reads its constant through the staged holder row's guard.
        let proved = crate::staged::holder::concrete_holder_read(
            receiver,
            u64::from(cache.layout),
            cache.answer.value(),
        );
        if let Some(value) = proved {
            return Some(value);
        }
        // An entry answers the receivers of its shape and prototype, whatever their layouts.
        (cache.receiver == receiver.shape().raw() && cache.prototype == receiver.proto_link())
            .then_some(())?;
        cache.layout = receiver.layout_id().raw();
        Some(cache.answer.value())
    }

    /// The entry tier of a single-read site, tested in order: an accessor, megamorphic or combined
    /// holder + inherited entries (`Polymorphic`), a prototype holder alone, an inherited entry
    /// alone, else the primary own entry. The site's cache index is derived once, so each table
    /// is read at the same index without re-deriving the active cache layout.
    pub fn field_site_tier(&self, site: u16) -> crate::vm::engine_types::FieldSiteTier {
        use crate::vm::engine_types::FieldSiteTier;
        let index = self.field_cache_index(site);
        let has_holder = self.field.caches.get(index).holder != NO_FIELD_HOLDER;
        let has_inherited = self.field.inherited_indices.get(index) != NO_INHERITED_FIELD;
        if self.field.accessor_indices.get(index) != NO_ACCESSOR_FIELD {
            FieldSiteTier::Getter
        } else if self.field.megamorphic_indices.get(index) != NO_MEGAMORPHIC_FIELD
            || (has_holder && has_inherited)
        {
            FieldSiteTier::Polymorphic
        } else if has_holder {
            FieldSiteTier::Holder
        } else if has_inherited {
            FieldSiteTier::Inherited
        } else {
            FieldSiteTier::Own
        }
    }

    /// Whether the site cached no entry yet: its first read has not recorded one.
    #[inline]
    pub fn field_site_empty(&self, site: u16) -> bool {
        let entry = self.field.caches.get(self.field_cache_index(site));
        entry.receiver == EMPTY_CACHE.receiver && entry.holder == EMPTY_CACHE.holder
    }
}
