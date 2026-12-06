//! Inherited and holder-cell field hits, and per-site field tier queries.

use super::*;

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
        let receiver = self
            .core
            .heap
            .object_record_by_id(object.direct_object_index()?);
        let hit = self.ordinary_holder_entry_value(self.field_cache_entry(site), receiver)?;
        self.core
            .profile
            .field_cache_hit(usize::from(hit.tier), hit.depth);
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
        if cache.holder == NO_FIELD_HOLDER {
            return None;
        }
        let value = self.record_field_entry_hit(cache, object)?;
        self.core.profile.field_cache_hit(0, 1);
        Some(value)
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
        let receiver = self.core.heap.object(object)?;
        // SAFETY: the active program's layout reserves every compiler-emitted site.
        let cache = self.field_cache_entry(site);
        if cache.receiver != receiver.exact_shape() || cache.holder != NO_FIELD_HOLDER {
            return None;
        }
        // SAFETY: as for `cached_field_hit`; the exact match rules out a dictionary.
        let value = unsafe {
            self.core
                .heap
                .property_get_flat(receiver, cache.slot as usize)
        };
        self.core.profile.field_cache_hit(0, 0);
        Some(value)
    }

    /// The hint of a generated own read (`CELL_OWN_SITE`) of `object`, a receiver outside the
    /// object records, at `site`: the receiver's layout id and the slot, where the site's own
    /// entry names the receiver's exact shape (`cell_own_field_hit`'s test).
    pub fn cell_own_hint(&self, object: Value, site: u16) -> Option<(u32, u16)> {
        let receiver = self.core.heap.object(object)?;
        let cache = self.field_cache_entry(site);
        if cache.receiver != receiver.exact_shape() || cache.holder != NO_FIELD_HOLDER {
            return None;
        }
        Some((self.receiver_layout_hint(object)?, cache.slot))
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
        let receiver = self.core.heap.object(object)?;
        let hit = self.ordinary_holder_entry_value(self.field_cache_entry(site), receiver)?;
        self.core
            .profile
            .field_cache_hit(usize::from(hit.tier), hit.depth);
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
    /// keeps as its hint (`inherited_hint_operands`).
    #[inline(always)]
    pub fn inherited_field_entry_hit(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        site: u16,
    ) -> Option<(Value, u32)> {
        debug_assert!(self.specialized_operations_enabled(p));
        // The site's head entry, proved against the receiver, answers without the walk and
        // without the holder's slot read (its constant is kept under a watch on that holder):
        // a site whose reads alternate between receiver shapes walks from the head to its own.
        let site = self.field_cache_index(site);
        // SAFETY: as `cached_inherited_field_value`: every site index was installed with its entry.
        let head = unsafe { self.field_state.inherited_field_indices.get_unchecked(site) };
        if head != NO_INHERITED_FIELD
            && let Some(value) = self.proved_inherited_entry_value(head, object)
        {
            return Some((value, head));
        }
        let (receiver, kind) = self.inherited_receiver(object)?;
        let (hit, index, proof) = self.cached_inherited_field_value(
            site,
            receiver,
            kind == super::super::field_cache::InheritedReceiver::Function,
        )?;
        self.inherited_entry_answers(kind, index).then_some(())?;
        if let Some(proof) = proof {
            self.prove_inherited_chain(proof);
        }
        self.core
            .profile
            .field_cache_hit(usize::from(hit.tier), hit.depth);
        Some((hit.value, index))
    }

    /// `inherited_field_hit` while the entry's proof holds (its chain's subjects unchanged and
    /// the receiver's prototype it was made under) and the holder is an object record: no
    /// chain walk and no call, so a lane handler inlining it saves no registers. `None`
    /// leaves any other read to `inherited_field_hit`.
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
            self.field_state
                .inherited_field_indices
                .get_unchecked(self.field_cache_index(site))
        };
        if index == NO_INHERITED_FIELD {
            return None;
        }
        self.proved_inherited_entry_value(index, object)
    }

    /// The operands of inherited hint `index` for a read of `atom` (`IcOp::Held`): the layout id
    /// of the receivers its proof last answered, the watch on its answer and the answer's bits;
    /// `None` where no proved entry of that atom is held, or its slot holds no constant yet.
    /// `others`: a function, array or builtin receiver reads it too, which the entry answers
    /// only where functions may stand on its chain and a builtin's own lookup is its shape's.
    #[inline(always)]
    pub fn inherited_hint_operands(
        &self,
        index: u16,
        atom: Atom,
        others: bool,
    ) -> Option<(u64, u64, u64)> {
        let cache = self
            .core
            .heap
            .dependencies()
            .inherited_get(u32::from(index))?;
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
        let (watch, value) = Self::inherited_answer_operands(cache)?;
        Some((u64::from(cache.proved_layout), watch, value.to_bits()))
    }

    /// The watch and the constant an inherited entry's read answers with. An absent name answers
    /// `undefined` while the proof holds, which the read tests each time: its watch is one never
    /// retired.
    fn inherited_answer_operands(cache: &InheritedFieldCache) -> Option<(u64, Value)> {
        let (watch, value) = match cache.answer {
            InheritedFieldAnswer::Absent => (
                super::super::holder_hints::never_retired(),
                Value::UNDEFINED,
            ),
            InheritedFieldAnswer::Slot(_) => (
                std::rc::Rc::as_ptr(cache.constant_watch.as_ref()?),
                cache.constant,
            ),
        };
        Some((watch as u64, value))
    }

    /// The value inherited entry `index` answers for `object` while its proof holds: its
    /// constant while the holder's values hold (`constant_watch`), else the proved
    /// holder's slot, which becomes the constant.
    #[inline(always)]
    fn proved_inherited_entry_value(&mut self, index: u32, object: Value) -> Option<Value> {
        let (receiver, kind) = self.inherited_receiver(object)?;
        let function_receiver = kind == super::super::field_cache::InheritedReceiver::Function;
        self.inherited_entry_answers(kind, index).then_some(())?;
        let layout = receiver.layout_id();
        // SAFETY: a site's index names a recorded entry (`record_inherited_field`), and a
        // hint's was found in the cache.
        let cache = unsafe { self.core.heap.dependencies().inherited_unchecked(index) };
        (cache.proved && (cache.function_links || !function_receiver)).then_some(())?;
        // The layout the proof last answered proves the receiver shape and prototype link
        // at once; another layout compares them and, matching, becomes that layout.
        if layout != cache.proved_layout {
            let (shape, link) = (receiver.shape(), receiver.proto_link());
            self.adopt_proved_receiver_layout(index, layout, shape, link)?;
        }
        // SAFETY: as above.
        let cache = unsafe { self.core.heap.dependencies().inherited_unchecked(index) };
        let depth = u16::from(cache.depth);
        let value = match cache.answer {
            InheritedFieldAnswer::Absent => Value::UNDEFINED,
            InheritedFieldAnswer::Slot(_)
                if cache
                    .constant_watch
                    .as_ref()
                    .is_some_and(|watch| watch.is_published()) =>
            {
                cache.constant
            }
            InheritedFieldAnswer::Slot(slot) => {
                self.hold_inherited_constant(index, (cache.proved_holder, slot))?
            }
        };
        self.core.profile.field_cache_hit(0, depth);
        Some(value)
    }

    /// Adopts `layout` as the receiver layout inherited entry `index`'s proof answers for, where
    /// the proof names the receiver's `shape` and prototype `link`; `None` where it does not.
    #[inline]
    fn adopt_proved_receiver_layout(
        &mut self,
        index: u32,
        layout: u32,
        shape: u32,
        link: ProtoLink,
    ) -> Option<()> {
        let entry = self.core.heap.dependencies_mut().inherited_mut(index);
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
        let holder = self.core.heap.object_record(proved_holder)?;
        // SAFETY: the proof keeps the holder and its recorded shape.
        let value = unsafe {
            self.core
                .heap
                .property_get_shaped(holder, usize::from(slot))
        }?;
        let watch = crate::heap::watch_prototype_values(holder.exact_shape());
        let cache = self.core.heap.dependencies_mut().inherited_mut(index);
        (cache.constant, cache.constant_watch) = (value, watch);
        Some(value)
    }

    /// Whether the site has an inherited entry (`inherited_field_hit`).
    pub(in crate::vm) fn field_site_inherited(&self, site: u16) -> bool {
        self.field_state
            .inherited_field_indices
            .get(self.field_cache_index(site))
            != NO_INHERITED_FIELD
    }

    /// The entry tier of a single-read site, in the order the four `field_site_*` predicates
    /// test it: an accessor, the megamorphic entries, a prototype holder, then an inherited
    /// entry, else the primary own entry. The site's cache index is derived once, so each
    /// table is read at the same index without re-deriving the active cache layout.
    pub fn field_site_tier(&self, site: u16) -> crate::vm::engine_types::FieldSiteTier {
        use crate::vm::engine_types::FieldSiteTier;
        let index = self.field_cache_index(site);
        if self.field_state.accessor_field_indices.get(index) != NO_ACCESSOR_FIELD {
            FieldSiteTier::Getter
        } else if self.field_state.megamorphic_field_indices.get(index) != NO_MEGAMORPHIC_FIELD {
            FieldSiteTier::Polymorphic
        } else if self.field_state.field_caches.get(index).holder != NO_FIELD_HOLDER {
            FieldSiteTier::Holder
        } else if self.field_state.inherited_field_indices.get(index) != NO_INHERITED_FIELD {
            FieldSiteTier::Inherited
        } else {
            FieldSiteTier::Own
        }
    }

    /// Whether a read at the site met an accessor it cached (`cached_field_getter`).
    pub(in crate::vm) fn field_site_getter(&self, site: u16) -> bool {
        self.field_state
            .accessor_field_indices
            .get(self.field_cache_index(site))
            != NO_ACCESSOR_FIELD
    }

    /// Whether the site's primary entry names a prototype holder (`primary_holder_field_hit`).
    /// Whether the site cached no entry yet: its first read has not recorded one.
    pub fn field_site_empty(&self, site: u16) -> bool {
        let entry = self
            .field_state
            .field_caches
            .get(self.field_cache_index(site));
        entry.receiver == EMPTY_CACHE.receiver && entry.holder == EMPTY_CACHE.holder
    }

    /// Whether the site's primary entry is a prototype's (`FieldSiteTier::Holder`).
    pub(in crate::vm) fn field_site_holder(&self, site: u16) -> bool {
        self.field_state
            .field_caches
            .get(self.field_cache_index(site))
            .holder
            != NO_FIELD_HOLDER
    }
}
