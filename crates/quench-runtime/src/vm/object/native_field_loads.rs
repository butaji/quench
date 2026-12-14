//! Native field loads: the descriptors generated code reads from inline or arena storage.

use super::*;
use quench_rows::Dep;
use quench_rows::specialization::{Observed, Site, SiteFact, Specialization};

impl Vm {
    /// The primary holderless shape and slot the field cache proves for this bytecode site,
    /// which generated code reads from inline or arena storage without a VM helper.
    #[inline(always)]
    pub(in crate::vm) fn native_field_load_descriptor(
        &self,
        site: u16,
        receiver: Option<Value>,
    ) -> Option<crate::vm::engine_types::NativeFieldLoad> {
        let cache = self.field_cache_entry(site);
        if cache.holder != NO_FIELD_HOLDER || cache.receiver == NO_FIELD_RECEIVER {
            return None;
        }
        let storage_len = self.shapes.get(cache.receiver as usize)?.storage_len();
        if usize::from(cache.slot) >= storage_len {
            return None;
        }
        let specialization = self.field_shape_specialization(site, cache.receiver)?;
        let ty = self.native_slot_rep(cache.receiver, None, cache.slot);
        let storage = receiver
            .and_then(|receiver| self.heap.object_record(receiver))
            .filter(|object| object.exact_shape() == cache.receiver)
            .and_then(Object::plain_property_storage);
        Some(crate::vm::engine_types::NativeFieldLoad {
            specialization,
            cache: self.field_cache_index(site) as u32,
            holder: None,
            slot: cache.slot,
            storage_len,
            storage,
            ty,
            slot_layout: self.heap.slot_layout(cache.receiver, usize::from(cache.slot)),
            inherited: None,
            function_shape: false,
            formed: Self::entry_layout_id(cache),
            holder_id: None,
            absent: false,
        })
    }

    /// Every holderless exact shape and slot the site's caches prove, for generated code to
    /// read by a shape switch: the primary entry, or a polymorphic site's own entries while
    /// they stay inline (`tier_policy::POLYMORPHISM`); none for a megamorphic site.
    /// The own-slot load of `atom` on the object `object` holds now, for cache site `site`: its exact shape and
    /// the slot that shape gives the name, as a cache entry would record it. An edge fact, read from the live value where a region
    /// is entered (the entry then guards that shape once), not from what a cache observed; `None` for a
    /// non-object, or a name the shape does not hold as its own.
    pub fn native_field_load_of(
        &self,
        site: u16,
        object: Value,
        atom: Atom,
    ) -> Option<crate::vm::engine_types::NativeFieldLoad> {
        let shape = self.heap.object_record(object)?.shape();
        let slot = u16::try_from(self.shape_slot(shape, atom)?).ok()?;
        self.native_field_entry(
            site,
            FieldCache {
                receiver: shape,
                holder: NO_FIELD_HOLDER,
                slot,
                holder_id: NO_FIELD_HOLDER_LAYOUT,
            },
        )
    }

    #[inline]
    pub fn native_field_load_descriptors(
        &self,
        site: u16,
    ) -> Vec<crate::vm::engine_types::NativeFieldLoad> {
        self.native_field_descriptors(site, false)
    }

    /// `native_field_load_descriptors` with the entries whose slot an immediate prototype
    /// holds (`NativeFieldLoad::holder`): what a read, not a store, may take from the site.
    /// The site's cached reads, with its proved inherited entries (`inherited_native_loads`)
    /// joined in: a receiver shape the cache does not name takes its proved entries' load, and
    /// receivers of one shape whose prototypes differ (sibling classes whose instances have the
    /// same fields) share one load, its constant selecting each prototype's value
    /// (`InheritedConstant::joined`).
    pub fn native_field_read_descriptors(
        &self,
        site: u16,
    ) -> Vec<crate::vm::engine_types::NativeFieldLoad> {
        let mut loads = self.native_field_descriptors(site, true);
        for load in self.inherited_native_loads(site) {
            match loads.iter_mut().find(|known| known.shape() == load.shape()) {
                Some(known) => {
                    if let (Some(held), Some(more)) = (known.inherited, load.inherited)
                        && let Some(joined) = held.joined(more)
                    {
                        known.inherited = Some(joined);
                    }
                }
                None => loads.push(load),
            }
        }
        loads
    }

    /// The reads a site's proved inherited entries answer (`proved_inherited_field_hit`), as
    /// constants: a receiver of the entry's shape whose prototype link is the proved one, while
    /// the value stays (`heap::subscribe_prototype_values`) and so do the `depth` prototypes the
    /// proof read (`Heap::subscribe_prototype_chain`), reads what the proved holder held when the
    /// code was compiled, `undefined` for an absent name.
    fn inherited_native_loads(&self, site: u16) -> Vec<crate::vm::engine_types::NativeFieldLoad> {
        let mut loads = Vec::new();
        let mut index = self
            .field
            .inherited_indices
            .get(self.field_cache_index(site));
        while index != NO_INHERITED_FIELD {
            let cache = self.heap.dependencies().inherited(index);
            index = cache.next;
            if !cache.proved || cache.receiver == NO_FIELD_RECEIVER {
                continue;
            }
            let Some(holder) = self.heap.object_record(cache.proved_holder) else {
                continue;
            };
            let Some((slot, value)) = self.inherited_load_answer(cache, holder) else {
                continue;
            };
            let Some(specialization) = self.field_shape_specialization(site, cache.receiver) else {
                continue;
            };
            loads.push(Self::inherited_native_load(
                cache,
                holder,
                slot,
                value,
                specialization,
                self.field_cache_index(site) as u32,
            ));
        }
        loads
    }

    /// The slot and value an inherited entry's native load reads from its proved `holder`: the
    /// holder's slot, or `undefined` for an absent name. `None` where that slot holds a deleted
    /// value, which the load leaves out.
    fn inherited_load_answer(
        &self,
        cache: &InheritedFieldCache,
        holder: &Object,
    ) -> Option<(u16, Value)> {
        match cache.answer {
            InheritedFieldAnswer::Slot(slot) => {
                match self.heap.property_get(holder, usize::from(slot)) {
                    Some(value) if !value.is_deleted() => Some((slot, value)),
                    _ => None,
                }
            }
            InheritedFieldAnswer::Absent => Some((0, Value::UNDEFINED)),
        }
    }

    /// The native load of inherited entry `cache` at `slot` of its proved `holder`, answering `value`, with the
    /// holder's exact shape and the prototype value the proof read, under the entry's `specialization`.
    fn inherited_native_load(
        cache: &InheritedFieldCache,
        holder: &Object,
        slot: u16,
        value: Value,
        specialization: Specialization,
        cache: u32,
    ) -> crate::vm::engine_types::NativeFieldLoad {
        crate::vm::engine_types::NativeFieldLoad {
            specialization,
            cache,
            holder: Some(holder.exact_shape()),
            slot,
            storage_len: usize::from(slot) + 1,
            storage: None,
            ty: crate::typed_ir::Type::ANY,
            slot_layout: None,
            inherited: crate::vm::engine_types::InheritedConstant::of([(
                cache.proved_prototype.bits(),
                value,
                cache.depth,
            )]),
            function_shape: false,
            formed: None,
            holder_id: None,
            absent: matches!(cache.answer, InheritedFieldAnswer::Absent),
        }
    }

    fn native_field_descriptors(
        &self,
        site: u16,
        holders: bool,
    ) -> Vec<crate::vm::engine_types::NativeFieldLoad> {
        let index = self.field_cache_index(site);
        // SAFETY: compiler-produced sites index exactly-sized cache vectors.
        let table_index = unsafe { self.field.megamorphic_indices.get_unchecked(index) };
        if table_index == NO_MEGAMORPHIC_FIELD {
            let cache = self.field_cache_entry(site);
            return match cache.holder {
                NO_FIELD_HOLDER => self
                    .native_field_load_descriptor(site, None)
                    .into_iter()
                    .collect(),
                _ if holders => self.native_field_entry(site, cache).into_iter().collect(),
                _ => Vec::new(),
            };
        }
        // SAFETY: every non-sentinel index was installed together with its table.
        let set = unsafe { self.field.megamorphic.get_unchecked(table_index as usize) };
        // A site past its inline entries reads its hashed ones (`object_slots::field_load_groups`).
        let overflow = set.overflow.iter().flat_map(|entries| entries.values());
        let mut loads: Vec<_> = set
            .recorded()
            .filter(|_| set.overflow.is_none())
            .chain(overflow)
            .filter(|entry| holders || entry.holder == NO_FIELD_HOLDER)
            .filter_map(|entry| self.native_field_entry(site, *entry))
            .collect();
        loads.sort_unstable_by_key(|load| (load.shape(), load.holder));
        loads
    }

    /// The values the prototypes of exact shape `holder` hold at `slot` now, each with the
    /// link that names it: what a holder read may take while the receiver's link names one of
    /// them and no value changes (`NativeFieldLoad::inherited`). A shape does not name one prototype: sibling
    /// prototypes holding the same names share it. Each is the receiver's own prototype, the one
    /// link of its chain.
    fn inherited_constant(
        &self,
        holder: u32,
        slot: u16,
    ) -> Option<crate::vm::engine_types::InheritedConstant> {
        let mut holders = Vec::new();
        for prototype in self.heap.prototypes_of_shape(holder) {
            let value = self
                .heap
                .property_get(self.heap.object(prototype)?, usize::from(slot))?;
            if value.is_deleted() {
                return None;
            }
            holders.push((crate::heap::ProtoLink::of(prototype).bits(), value, 1));
        }
        crate::vm::engine_types::InheritedConstant::of(holders)
    }

    /// The layout id an entry keeps in `FieldCache::holder_id`, `None` where it keeps none.
    /// For an own entry it is the receiver's layout (`formed`), for a holder entry the holder's.
    fn entry_layout_id(entry: FieldCache) -> Option<u32> {
        (entry.holder_id != NO_FIELD_HOLDER_LAYOUT).then_some(entry.holder_id)
    }

    /// The descriptor of one cache entry of `site`: its receiver's shape, its holder's where it names
    /// one, and the slot, which the shape that holds it must cover.
    fn native_field_entry(
        &self,
        site: u16,
        entry: FieldCache,
    ) -> Option<crate::vm::engine_types::NativeFieldLoad> {
        if entry.receiver == NO_FIELD_RECEIVER {
            return None;
        }
        let holder = (entry.holder != NO_FIELD_HOLDER).then_some(entry.holder);
        let storage_len = self
            .shapes
            .get(holder.unwrap_or(entry.receiver) as usize)?
            .storage_len();
        if usize::from(entry.slot) >= storage_len {
            return None;
        }
        let specialization = self.field_shape_specialization(site, entry.receiver)?;
        let ty = self.native_slot_rep(entry.receiver, holder, entry.slot);
        // The entry's layout id (`FieldCache::holder_id`) is the holder's for a holder read, which
        // the plan checks names the holder's shape before a read guards by it, and the receiver's
        // for an own read (`formed`).
        let (holder_id, formed) = if holder.is_some() {
            (Self::entry_layout_id(entry), None)
        } else {
            (None, Self::entry_layout_id(entry))
        };
        Some(crate::vm::engine_types::NativeFieldLoad {
            specialization,
            cache: self.field_cache_index(site) as u32,
            holder,
            slot: entry.slot,
            storage_len,
            storage: None,
            ty,
            slot_layout: holder
                .is_none()
                .then(|| self.heap.slot_layout(entry.receiver, usize::from(entry.slot)))
                .flatten(),
            inherited: holder.and_then(|holder| self.inherited_constant(holder, entry.slot)),
            function_shape: false,
            formed,
            holder_id,
            absent: false,
        })
    }

    /// The specialization of cache site `site` to receiver `shape` (`SiteFact::Shape`), resting on that shape
    /// (`Dep::shape`), which the native loads of the site carry; `None` where `observe` refuses it.
    fn field_shape_specialization(&self, site: u16, shape: u32) -> Option<Specialization> {
        self.specializations().borrow().observe(
            Site::cache(self.active.program.raw(), u32::from(site)),
            Dep::shape(shape),
            (SiteFact::Shape(shape), Observed::Shape(shape)),
        )
    }

    /// The type of `slot` of the shape that holds it (`holder`, else the receiver's). Generated code
    /// reads the slot under a dependency on its type (`NativeFieldLoad::slot_dependency`).
    fn native_slot_rep(
        &self,
        receiver: u32,
        holder: Option<u32>,
        slot: u16,
    ) -> crate::typed_ir::Type {
        self.heap
            .slot_type(holder.unwrap_or(receiver), usize::from(slot))
    }

    /// The type `slot` of `shape` holds where a reader may take its words as tagged values, which
    /// an ahead image's guessed field read is (`aot_image::symbols::guarded_shape`): `None` where no
    /// store has typed the slot yet. A type within Number is a dependency of the reader (`SlotDependency`).
    #[inline]
    pub fn tagged_slot_type(&self, shape: u32, slot: u16) -> Option<crate::typed_ir::Type> {
        let ty = self.heap.slot_type(shape, usize::from(slot));
        (ty != crate::typed_ir::Type::NEVER).then_some(ty)
    }
}
