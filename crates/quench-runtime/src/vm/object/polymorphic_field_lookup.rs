//! Polymorphic and megamorphic field lookups and the uncached get paths.

use quench_rows::SlotIndex;
use super::*;
use quench_edge::ShapeId;

impl Vm {
    /// `polymorphic_field_hit`, probing the hashed entries where `HASHED`, after `hint`, an own
    /// entry of the site (`EMPTY_CACHE` for none); with which entry answered.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn polymorphic_field_entries_hit<const HASHED: bool>(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        site: u16,
        hint: FieldCache,
    ) -> Option<(Value, PolymorphicHit)> {
        debug_assert!(self.specialized_operations_enabled(p));
        debug_assert!(hint.holder == NO_FIELD_HOLDER);
        // Any record receiver, an array's too: entries name only shape slots, which an
        // array's length and elements are not.
        let receiver = self.heap.record_object_value(object)?;
        if self.stale_field_chain(|| Some(receiver)) {
            return None;
        }
        // Exact shapes: a match proves a layout outside dictionary storage, so each hit
        // reads its slot flat (`Object::exact_shape`).
        // The hint is a layout id (`form_hint`); the entries record exact shapes.
        if hint.receiver == receiver.hint_layout().raw() {
            // SAFETY: as for `cached_field_hit`; the hint is one of the site's own entries.
            let value = unsafe {
                self.heap
                    .property_get_flat(receiver, hint.slot.index())
            };
            return Some((value, PolymorphicHit::Hint));
        }
        self.polymorphic_entry_read::<HASHED>(site, receiver)
    }

    /// The site's megamorphic entry for `receiver` past its hint: the hashed entries of an
    /// overflowing set where `HASHED`, else the recorded ones. Returns the value and the entry
    /// that answered.
    #[inline]
    fn polymorphic_entry_read<const HASHED: bool>(
        &self,
        site: u16,
        receiver: &Object,
    ) -> Option<(Value, PolymorphicHit)> {
        let index = self.field_cache_index(site);
        // SAFETY: compiler-produced sites index exactly-sized cache vectors;
        // every non-sentinel index was installed together with its table.
        let table_index = unsafe { self.field.megamorphic_indices.get_unchecked(index) };
        if table_index == NO_MEGAMORPHIC_FIELD {
            return None;
        }
        let set = unsafe { self.field.megamorphic.get_unchecked(table_index as usize) };
        if set.overflow.is_some() {
            return if HASHED {
                self.hashed_polymorphic_entry_read(set, receiver)
            } else {
                None
            };
        }
        self.recorded_polymorphic_entry_read(set, receiver)
    }

    /// The hashed entries of an overflowing set: an own one for the receiver's shape, else one
    /// for its immediate prototype in an object record. A shape either holds the atom or not,
    /// so at most one of the two is recorded; a set of holders alone has no own one.
    fn hashed_polymorphic_entry_read(
        &self,
        set: &FieldCacheSet,
        receiver: &Object,
    ) -> Option<(Value, PolymorphicHit)> {
        let shape = receiver.exact_shape();
        if set.holds_own
            && let Some(entry) = set.get(shape.raw(), NO_FIELD_HOLDER)
        {
            // SAFETY: as for `cached_field_hit`.
            let value = unsafe {
                self.heap
                    .property_get_flat(receiver, entry.slot.index())
            };
            return Some((value, PolymorphicHit::own(receiver, entry.slot)));
        }
        let holder = self.heap.record_prototype(receiver)?;
        let entry = set.get(shape.raw(), holder.exact_shape().raw())?;
        debug_assert!(cached_holder_matches(holder, &self.heap.extras_arena, ShapeId::from_raw(entry.holder)));
        // SAFETY: as for the inline holder entries below.
        let value = unsafe {
            self.heap
                .holder_property_get_flat(holder, entry.slot.index())
        };
        Some((value, PolymorphicHit::Holder(entry)))
    }

    /// The recorded entries of a set, in record order: the first whose receiver shape matches
    /// and whose holder (own, or the immediate prototype) is the one it recorded.
    fn recorded_polymorphic_entry_read(
        &self,
        set: &FieldCacheSet,
        receiver: &Object,
    ) -> Option<(Value, PolymorphicHit)> {
        let shape = receiver.exact_shape();
        for entry in set.recorded() {
            if entry.receiver != shape.raw() {
                continue;
            }
            if entry.holder == NO_FIELD_HOLDER {
                // SAFETY: as for `cached_field_hit`.
                let value = unsafe {
                    self.heap
                        .property_get_flat(receiver, entry.slot.index())
                };
                return Some((value, PolymorphicHit::own(receiver, entry.slot)));
            }
            // A prototype outside the records takes the slow path.
            let holder = self.heap.record_prototype(receiver)?;
            if !cached_holder_matches(holder, &self.heap.extras_arena, ShapeId::from_raw(entry.holder)) {
                continue;
            }
            // SAFETY: both immutable shapes and the property slot were recorded together
            // after confirming an immediate-prototype data property.
            let value = unsafe {
                self.heap
                    .holder_property_get_flat(holder, entry.slot.index())
            };
            return Some((value, PolymorphicHit::Holder(*entry)));
        }
        None
    }

    /// A read after `cached_field_hit` missed, up to the point where it would run guest code:
    /// that probe tried the site's own, megamorphic and holder entries, so the data lookup of
    /// `get_field_miss` alone. `None` leaves the read to `get_property`.
    #[inline]
    pub fn probed_field_miss_value(
        &mut self,
        object: Value,
        atom: Atom,
        site: u16,
    ) -> Option<Value> {
        self.field_miss_data_value(object, atom, self.field_cache_index(site))
    }

    /// Whether the site's shapes moved to megamorphic entries, inline or hashed:
    /// `polymorphic_field_hit` then sees every entry the site has recorded.  // AUDIT(TOD-2542 #51) open work order (do it, then delete this comment; never delete it unfixed): derive this from the FieldSite enum's Poly variant instead of probing the sentinel tables.
    pub fn field_site_polymorphic(&self, site: u16) -> bool {
        self.field
            .megamorphic_indices
            .get(self.field_cache_index(site))
            != NO_MEGAMORPHIC_FIELD
    }

    /// Whether the site's megamorphic entries moved to the hash (`FieldCacheSet::overflow`),
    /// which only `polymorphic_field_hit` probes.
    pub fn field_site_hashed(&self, site: u16) -> bool {
        let table_index = self
            .field
            .megamorphic_indices
            .get(self.field_cache_index(site));
        table_index != NO_MEGAMORPHIC_FIELD
            && self
                .field
                .megamorphic
                .get(table_index as usize)
                .is_some_and(|set| set.overflow.is_some())
    }

    /// An own-data slot from a site's inline megamorphic entries; the hashed overflow is
    /// left to `cached_field_value`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn inline_megamorphic_field_slot(&self, site: usize, receiver: ShapeId) -> Option<SlotIndex> {
        // SAFETY: compiler-produced sites index exactly-sized cache vectors;
        // every non-sentinel index was installed together with its table.
        let table_index = unsafe { self.field.megamorphic_indices.get_unchecked(site) };
        if table_index == NO_MEGAMORPHIC_FIELD {
            return None;
        }
        let set = unsafe { self.field.megamorphic.get_unchecked(table_index as usize) };
        if set.overflow.is_some() {
            return None;
        }
        let slot = set
            .recorded()
            .find(|entry| entry.receiver == receiver.raw() && entry.holder == NO_FIELD_HOLDER)?
            .slot;
        Some(slot)
    }

    /// An own-data slot from a site's hashed megamorphic entries, once its inline entries
    /// overflowed: the store at an AST-building site sees a receiver shape per node kind
    /// (Babel's and TypeScript's `node.end =` and `e.parent =`), so its writes stay cached
    /// in the lane instead of each leaving it. Out of line, as the hash probe needs
    /// registers the inline store does not.
    #[inline(never)]
    pub(super) fn hashed_megamorphic_own_field_slot(
        &self,
        site: usize,
        receiver: ShapeId,
    ) -> Option<SlotIndex> {
        // SAFETY: as for `inline_megamorphic_field_slot`.
        let table_index = unsafe { self.field.megamorphic_indices.get_unchecked(site) };
        if table_index == NO_MEGAMORPHIC_FIELD {
            return None;
        }
        let set = unsafe { self.field.megamorphic.get_unchecked(table_index as usize) };
        set.overflow.as_ref()?;
        set.get(receiver.raw(), NO_FIELD_HOLDER).map(|entry| entry.slot)
    }

    /// `get_field_cached`'s miss path past `cached_field_hit`, which already probed the
    /// receiver's own entries and its ordinary holder entry: only the megamorphic
    /// prototype-holder probe remains, then the uncached path. The receiver is an ordinary object.
    #[inline(never)]
    pub(super) fn get_field_polymorphic(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        site: u16,
        heap_reference: Option<HeapReference>,
    ) -> Result<Value, JsError> {
        let index = self.field_cache_index(site);
        if let Some(receiver) =
            heap_reference.and_then(|reference| self.heap.record_object(reference))
        {
            if let Some(hit) = self.cached_holder_field_value(index, receiver, atom) {
                return Ok(hit.value);
            }
            return self.get_field_miss(p, object, atom, index);
        }
        self.get_field_uncached(p, object, atom, site, heap_reference)
    }

    /// The receiver-shape miss path of `get_field_cached`: strings, proxies, prototype holders,
    /// cache population and generic lookup.
    #[inline(never)]
    pub(super) fn get_field_uncached(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        site: u16,
        heap_reference: Option<HeapReference>,
    ) -> Result<Value, JsError> {
        if let Some(receiver) =
            heap_reference.and_then(|reference| self.heap.record_object(reference))
        {
            if let Some(hit) = self.receiver_cache_hit(p, atom, site, receiver) {
                return Ok(hit.value);
            }
            return self.get_field_miss(p, object, atom, self.field_cache_index(site));
        }
        self.get_non_record_field_uncached(p, object, atom, site, heap_reference)
    }

    /// The part of `get_field_uncached` for a receiver that is no record: a number through
    /// `Number.prototype`, and a legacy cell, a string, a function-like record or a proxy.
    fn get_non_record_field_uncached(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        site: u16,
        heap_reference: Option<HeapReference>,
    ) -> Result<Value, JsError> {
        if heap_reference.is_none() && object.as_number().is_some() && self.proto.number.is_heap() {
            let lookup = self.number_field_lookup(p, atom, site);
            return self.finish_field_cache_read(p, object, atom, lookup);
        }
        let legacy_cell = match heap_reference {
            Some(HeapReference::LegacySlot(index)) => self.heap.get_legacy(index),
            Some(reference) => {
                match self.reference_field_lookup(p, object, atom, site, reference) {
                    Some(lookup) => return self.finish_field_cache_read(p, object, atom, lookup),
                    None => None,
                }
            }
            None => None,
        };
        if matches!(legacy_cell, Some(Cell::TypedArray { .. }))
            && self.atom_class(atom).contains(AtomClass::VIRTUAL_FIELD)
        {
            return self.typed_array_virtual_field_read(p, object, atom);
        }
        let lookup = self.legacy_cell_field_lookup(p, atom, site, legacy_cell);
        self.finish_field_cache_read(p, object, atom, lookup)
    }

    /// A virtual field of a typed array (its length or geometry) read by `get_non_record_field_uncached`,
    /// which the typed array answers itself, and otherwise the generic read.
    fn typed_array_virtual_field_read(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
    ) -> Result<Value, JsError> {
        if let Some(value) = self.typed_array_geometry_read(object, atom) {
            return Ok(value);
        }
        self.finish_field_cache_read(p, object, atom, FieldCacheRead::Generic)
    }

    /// The field cache's answer for a read of `atom` from a legacy cell: a proxy is never cached,
    /// and an object cell answers from the cache where the program is specialized.
    fn legacy_cell_field_lookup(
        &self,
        p: &ResidualProgram,
        atom: Atom,
        site: u16,
        legacy_cell: Option<&Cell>,
    ) -> FieldCacheRead {
        match legacy_cell {
            Some(Cell::Proxy { .. }) => FieldCacheRead::Proxy,
            Some(cell) if self.specialized && p.specialized => {
                self.object_field_cache_read(cell, atom, site)
            }
            Some(_) | None => FieldCacheRead::Generic,
        }
    }

    /// The cache hit a record receiver's own or holder field answers `get_field_uncached` with,
    /// when the program is specialized and the receiver is not a module namespace.
    fn receiver_cache_hit(
        &self,
        p: &ResidualProgram,
        atom: Atom,
        site: u16,
        receiver: &Object,
    ) -> Option<FieldCacheHit> {
        if !(self.specialized && p.specialized && !receiver.is_module_namespace(&self.heap.extras_arena)) {
            return None;
        }
        let index = self.field_cache_index(site);
        self.cached_field_value(index, receiver)
            .or_else(|| self.cached_holder_field_value(index, receiver, atom))
    }

    /// The field cache's answer for a read of `atom` from a number, through `Number.prototype`.
    fn number_field_lookup(&self, p: &ResidualProgram, atom: Atom, site: u16) -> FieldCacheRead {
        if !(self.specialized && p.specialized) {
            return FieldCacheRead::Generic;
        }
        match self.primitive_field_cache_read(self.proto.number, atom, site) {
            Some(Some(hit)) => FieldCacheRead::Hit(hit),
            Some(None) => FieldCacheRead::StringMiss {
                prototype: self.proto.number,
                site: self.field_cache_index(site),
            },
            None => FieldCacheRead::Generic,
        }
    }

    /// The field cache's answer for a read of `atom` from a heap reference that has no cell:
    /// a function, iterator or collection record answers by its shape (`shape_property_lookup`),
    /// and a string by its own table. `None` for the other references.
    fn reference_field_lookup(
        &self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        site: u16,
        reference: HeapReference,
    ) -> Option<FieldCacheRead> {
        let specialized = self.specialized && p.specialized;
        match reference {
            HeapReference::FunctionRecord(_)
            | HeapReference::IteratorRecord(_)
            | HeapReference::CollectionRecord(_) => Some(if specialized {
                self.receiver_field_cache_read(self.shape_property_lookup(object, atom), atom, site)
            } else {
                FieldCacheRead::Generic
            }),
            HeapReference::StringRecord(_) => Some(if specialized {
                match self.string_field_cache_read(atom, site) {
                    Some(Some(hit)) => FieldCacheRead::Hit(hit),
                    Some(None) => FieldCacheRead::StringMiss {
                        prototype: self.proto.string,
                        site: self.field_cache_index(site),
                    },
                    None => FieldCacheRead::StringGeneric,
                }
            } else {
                FieldCacheRead::Generic
            }),
            _ => None,
        }
    }

    /// Completes a field read from the field cache's answer for its receiver.
    fn finish_field_cache_read(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        lookup: FieldCacheRead,
    ) -> Result<Value, JsError> {
        match lookup {
            FieldCacheRead::Proxy if self.is_private_name(atom) => {
                self.get_private_proxy_field(p, object, atom)
            }
            FieldCacheRead::Proxy | FieldCacheRead::Generic => self.get_property(p, object, atom),
            FieldCacheRead::StringGeneric => self.get_property(p, object, atom),
            FieldCacheRead::Miss(site) => {
                self.get_field_miss(p, object, atom, site)
            }
            FieldCacheRead::StringMiss { prototype, site } => {
                self.get_string_field_miss(p, object, prototype, atom, site)
            }
            FieldCacheRead::Hit(hit) => {
                Ok(hit.value)
            }
        }
    }
}
