//! Inherited and holder-cell field hits, and per-site field tier queries.

use super::*;
use quench_edge::{ShapeId, LayoutId};

impl Vm {
    /// The data field a direct object's immediate prototype holds at the site's primary
    /// holder entry: `cached_field_hit`'s holder tier for a site whose primary entry names a
    /// prototype (`field_site_holder`).
    #[inline(always)]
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
    #[inline(always)]
    pub fn primary_record_holder_field_hit(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        site: u16,
    ) -> Option<Value> {
        debug_assert!(self.specialized_operations_enabled(p));
        let cache = self.field_cache_entry(site);
        if cache.holder == NO_FIELD_HOLDER
            || (self.proto_mutated_after_nil()
                && self.heap.object(object).is_some_and(|data| self.has_metatable(data)))
        {
            return None;
        }
        self.primary_site_read(object, site)
    }

    /// The primary entry of `site` read by the staged `site_read` row (`staged::concrete_site_read`),
    /// own or prototype-held, over the running program's field table and the heap's record table.
    #[inline(always)]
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
    #[inline(always)]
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
        if cache.receiver != receiver.exact_shape()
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
        if cache.receiver != receiver.exact_shape()
            || cache.holder != NO_FIELD_HOLDER
            || (self.proto_mutated_after_nil() && self.has_metatable(receiver))
        {
            return None;
        }
        Some((self.receiver_layout_hint(object)?, cache.staged_slot()))
    }

    /// `primary_holder_field_hit` for a receiver any heap cell holds, such as a function whose
    /// prototype holds the method (`f.apply`), which a direct object's record lookup misses.
    #[inline(always)]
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
    #[inline(always)]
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
    #[inline(always)]
    pub fn inherited_field_entry_hit(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        site: u16,
    ) -> Option<(Value, u32)> {
        debug_assert!(self.specialized_operations_enabled(p));
        if self.proto_mutated_after_nil()
            && self.heap.object(object).is_some_and(|data| self.has_metatable(data))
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
    #[inline(always)]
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

    /// The operands of inherited hint `index` for a read of `atom` (`IcOp::Held`): the layout id
    /// of the receivers its proof last answered and the answer's bits; `None` where no proved
    /// entry of that atom is held, its slot holds no constant yet, or its constant's watch retired.
    /// `others`: a function, array or builtin receiver reads it too, which the entry answers
    /// only where functions may stand on its chain and a builtin's own lookup is its shape's.
    #[inline(always)]
    pub fn inherited_hint_operands(
        &self,
        index: u16,
        atom: Atom,
        others: bool,
    ) -> Option<(u64, u64)> {
        let cache = self.heap.dependencies().inherited_get(u32::from(index))?;
        if cache.atom != atom || !cache.proved {
            return None;
        }
        if others
            && !(cache.function_links
                && self.inherited_entry_answers(
                    super::super::field_cache::InheritedReceiver::Builtin,
                    u32::from(index),
                ))
        {
            return None;
        }
        let value = Self::inherited_answer(cache)?;
        Some((u64::from(cache.proved_layout), value.to_bits()))
    }

    /// The constant an inherited entry's read answers with while its answer holds. An absent name
    /// answers `undefined` while the proof holds; a slot's constant holds while its watch does.
    fn inherited_answer(cache: &InheritedFieldCache) -> Option<Value> {
        match cache.answer {
            InheritedFieldAnswer::Absent => Some(Value::UNDEFINED),
            InheritedFieldAnswer::Slot(_) => cache
                .constant_watch
                .as_ref()
                .is_some_and(|watch| watch.is_published())
                .then_some(cache.constant),
        }
    }

    /// The value inherited entry `index` answers for `object` while its proof holds: its
    /// constant while the holder's values hold (`constant_watch`), else the proved
    /// holder's slot, which becomes the constant.
    #[inline(always)]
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
            cache.constant,
        );
        if let Some(value) = proved {
            return Some(value);
        }
        // SAFETY: as above.
        let cache = unsafe { self.heap.dependencies().inherited_unchecked(index) };
        let value = match cache.answer {
            InheritedFieldAnswer::Absent => Value::UNDEFINED,
            InheritedFieldAnswer::Slot(_)
                if cache.constant_watch.as_ref().is_some_and(|w| w.is_published()) =>
            {
                cache.constant
            }
            InheritedFieldAnswer::Slot(slot) => {
                self.hold_inherited_constant(index, (cache.proved_holder, slot))?
            }
        };
        Some(value)
    }

    /// Adopts `layout` as the receiver layout inherited entry `index`'s proof answers for, where
    /// the proof names the receiver's `shape` and prototype `link`; `None` where it does not.
    #[inline]
    fn adopt_proved_receiver_layout(
        &mut self,
        index: u32,
        layout: LayoutId,
        shape: ShapeId,
        link: ProtoLink,
    ) -> Option<()> {
        let entry = self.heap.dependencies_mut().inherited_mut(index);
        if entry.receiver != shape || entry.proved_prototype != link {
            return None;
        }
        entry.proved_layout = layout;
        Some(())
    }

    /// The value the proved holder's `slot` holds, which becomes inherited entry `index`'s constant
    /// under a watch on the holder's prototype values.
    fn hold_inherited_constant(
        &mut self,
        index: u32,
        (proved_holder, slot): (Value, u16),
    ) -> Option<Value> {
        let holder = self.heap.object_record(proved_holder)?;
        // SAFETY: the proof keeps the holder and its recorded shape.
        let value = unsafe { self.heap.property_get_shaped(holder, usize::from(slot)) }?;
        let watch = crate::heap::watch_prototype_values(holder.exact_shape());
        let cache = self.heap.dependencies_mut().inherited_mut(index);
        (cache.constant, cache.constant_watch) = (value, watch);
        Some(value)
    }

    /// The entry tier of a single-read site, tested in order: an accessor, the megamorphic
    /// entries, a prototype holder, then an inherited entry, else the primary own entry. The site's cache index is derived once, so each
    /// table is read at the same index without re-deriving the active cache layout.
    pub fn field_site_tier(&self, site: u16) -> crate::vm::engine_types::FieldSiteTier {
        use crate::vm::engine_types::FieldSiteTier;
        let index = self.field_cache_index(site);
        if self.field.accessor_indices.get(index) != NO_ACCESSOR_FIELD {
            FieldSiteTier::Getter
        } else if self.field.megamorphic_indices.get(index) != NO_MEGAMORPHIC_FIELD {
            FieldSiteTier::Polymorphic
        } else if self.field.caches.get(index).holder != NO_FIELD_HOLDER {
            FieldSiteTier::Holder
        } else if self.field.inherited_indices.get(index) != NO_INHERITED_FIELD {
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
