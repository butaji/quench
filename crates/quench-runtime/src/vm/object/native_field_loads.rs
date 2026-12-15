//! Native field loads: the descriptors generated code reads from inline or arena storage.


use super::*;
use quench_edge::ShapeId;
use quench_rows::Dep;
use quench_rows::specialization::{Observation, Observed, Site, SiteFact, Specialization};
use quench_edge::LayoutId;
use quench_rows::SlotIndex;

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
        if cache.holder != NO_FIELD_HOLDER {
            return None;
        }
        let mut load = self.native_field_entry(site, cache)?;
        load.storage = receiver
            .and_then(|receiver| self.heap.object_record(receiver))
            .filter(|object| object.exact_shape().raw() == cache.receiver)
            .and_then(Object::plain_property_storage);
        Some(load)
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
        let slot = u16::try_from(self.shape_slot(shape, atom)?.index()).ok()?;
        self.native_field_entry(
            site,
            FieldCache {
                receiver: shape.raw(),
                holder: NO_FIELD_HOLDER,
                slot: SlotIndex::from_word(u32::from(slot)),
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

    /// The reads a site's live inherited entries answer (`proved_inherited_field_hit`), as
    /// constants: a receiver of the entry's shape whose prototype link is the entry's, while the
    /// entry's fact holds: the holder's values (`heap::record_prototype_values`) and the `depth`
    /// prototypes (`Heap::record_prototype_chain`, `FieldFactTables`). It reads what the holder held
    /// when the entry was recorded, `undefined` for an absent name.
    fn inherited_native_loads(&self, site: u16) -> Vec<crate::vm::engine_types::NativeFieldLoad> {
        let mut loads = Vec::new();
        let mut index = self
            .field
            .inherited_indices
            .get(self.field_cache_index(site));
        while index != NO_INHERITED_FIELD {
            let Some(cache) = self.inherited_cache(index) else {
                break;
            };
            index = cache.next;
            if cache.receiver == NO_FIELD_RECEIVER {
                continue;
            }
            let Some(holder) = self.heap.object_record(cache.holder) else {
                continue;
            };
            let Some((slot, value)) = self.inherited_load_answer(&cache, holder) else {
                continue;
            };
            let Some(specialization) = self.field_shape_specialization(site, ShapeId::from_raw(cache.receiver)) else {
                continue;
            };
            loads.push(Self::inherited_native_load(
                &cache,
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
        site_cache: u32,
    ) -> crate::vm::engine_types::NativeFieldLoad {
        crate::vm::engine_types::NativeFieldLoad {
            specialization,
            cache: site_cache,
            holder: Some(holder.exact_shape().raw()),
            slot,
            storage_len: usize::from(slot) + 1,
            storage: None,
            ty: crate::typed_ir::Type::ANY,
            slot_layout: None,
            inherited: crate::vm::engine_types::InheritedConstant::of([(
                cache.prototype.bits(),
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
        for prototype in self.heap.prototypes_of_shape(ShapeId::from_raw(holder)) {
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
    fn entry_layout_id(entry: FieldCache) -> Option<LayoutId> {
        (entry.holder_id != NO_FIELD_HOLDER_LAYOUT).then(|| LayoutId::from_raw(entry.holder_id))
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
        let owner = holder.unwrap_or(entry.receiver);
        let storage_len = self.shapes.get(ShapeId::from_raw(owner).index())?.storage_len();
        if entry.slot.index() >= storage_len {
            return None;
        }
        let specialization = self.field_shape_specialization(site, ShapeId::from_raw(entry.receiver))?;
        let observed = self.heap.slot_facts(ShapeId::from_raw(owner), entry.slot.index());
        let layout = Self::entry_layout_id(entry);
        Some(crate::vm::engine_types::NativeFieldLoad {
            specialization,
            cache: self.field_cache_index(site) as u32,
            holder,
            slot: entry.staged_slot(),
            storage_len,
            storage: None,
            ty: observed.ty(),
            slot_layout: if holder.is_none() { observed.layout() } else { None },
            inherited: holder.and_then(|holder| self.inherited_constant(holder, entry.staged_slot())),
            function_shape: false,
            formed: layout.filter(|_| holder.is_none()).map(LayoutId::raw),
            holder_id: layout.filter(|_| holder.is_some()).map(LayoutId::raw),
            absent: false,
        })
    }

    /// The specialization of cache site `site` to receiver `shape` (`SiteFact::Shape`), resting on that shape
    /// (`Dep::shape`), which the native loads of the site carry; `None` where `observe` refuses it.
    fn field_shape_specialization(&self, site: u16, shape: ShapeId) -> Option<Specialization> {
        self.specializations()
            .borrow()
            .observe(
                Site::cache(self.active.program.raw(), u32::from(site)),
                Dep::shape(shape),
                (SiteFact::Shape(shape.raw()), Observed::Shape(shape.raw())),
            )
            .map(Observation::into_specialization)
    }

    /// The type `slot` of `shape` holds where a reader may take its words as tagged values, which
    /// an ahead image's guessed field read is (`aot_image::symbols::guarded_shape`): `None` where no
    /// store has typed the slot yet. A type within Number is a dependency of the reader (`SlotDependency`).
    #[inline]
    pub fn tagged_slot_type(&self, shape: ShapeId, slot: u16) -> Option<crate::typed_ir::Type> {
        let ty = self.heap.slot_type(shape, usize::from(slot));
        (ty != crate::typed_ir::Type::NEVER).then_some(ty)
    }
}
