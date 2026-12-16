//! Cached field stores: hits on recorded store entries and their writable-slot proofs.

use quench_rows::SlotIndex;

use super::*;
use quench_edge::ShapeId;
use crate::staged::Strictness;

impl Vm {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn set_field_cached<S: Strictness>(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        value: Value,
        site: u16,
    ) -> Result<(), JsError> {
        let typed = p.key_rule == crate::bytecode::KeyRule::TypedValue;
        let bypass_fast = self.is_meta_hook_write_atom(atom)
            || (typed && self.typed_store_needs_general(object, atom, value, false));
        if !bypass_fast && self.cached_own_store_hit(p, object, value, site) {
            return Ok(());
        }
        self.set_field_polymorphic::<S>(p, object, atom, value, site)
    }

    /// Stores `value` when it is an own-data store hit, which writes the cached slot in place
    /// and neither allocates nor throws. Adds and misses return false for `set_field_polymorphic`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn cached_field_store_hit(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        value: Value,
        site: u16,
    ) -> bool {
        !self.is_meta_hook_write_atom(atom)
            && !(p.key_rule == crate::bytecode::KeyRule::TypedValue
                && self.typed_store_needs_general(object, atom, value, false))
            && self.cached_own_store_hit(p, object, value, site)
    }

    /// The own-store probes of `cached_field_store_hit`: the site's primary entry, then its
    /// megamorphic own slot, inline or hashed.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn cached_own_store_hit(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        value: Value,
        site: u16,
    ) -> bool {
        if !(self.specialized && p.specialized) {
            return false;
        }
        let Some(data) = self.heap.object(object) else {
            return false;
        };
        if data.has_exotic_access() || (self.meta_newindex_installed() && self.has_metatable(data))
        {
            return false;
        }
        let index = self.field_cache_index(site);
        let Some(slot) = self.own_store_slot(index, data.shape()) else {
            return false;
        };
        // SAFETY: a matching immutable shape proves the cached slot layout.
        unsafe {
            self.heap
                .property_set_unchecked(object, slot.index(), value)
        };
        true
    }

    /// The slot an own store of site index `index` writes for a receiver of `shape`: the site's
    /// primary entry when it names the shape, else the megamorphic own slot, inline or hashed.
    fn own_store_slot(&self, index: usize, shape: ShapeId) -> Option<SlotIndex> {
        // SAFETY: the active program's layout reserves every compiler-emitted site.
        let cache = unsafe { self.field.caches.get_unchecked(index) };
        if cache.receiver == shape.raw() && cache.holder == NO_FIELD_HOLDER {
            Some(cache.slot)
        } else {
            self.inline_megamorphic_field_slot(index, shape)
                .or_else(|| self.hashed_megamorphic_own_field_slot(index, shape))
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    #[quench_macros::test_visible]
    /// The raw address for a warmed, own-data store site whose exact receiver shape still
    /// matches. Shared native execution admits `writes` once, without allocation,
    /// collection, or guest calls; misses stay on the ordinary path before the store.
    ///
    /// # Safety
    /// The caller must keep `object` rooted and must use the returned pointer only during the
    /// current no-allocation native operation, without reentry or type re-admission.
    /// Every stored value must fit `writes`; references require the collector's write barrier.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) unsafe fn cached_field_store_pointer(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        site: u16,
        writes: crate::typed_ir::Type,
    ) -> Option<*mut Value> {
        let slot = self.cached_own_writable_slot(p, object, atom, site)?;
        // SAFETY: as `own_slot_pointer`, whose admission is `slot`'s.
        unsafe { self.own_slot_pointer(object, slot, writes) }
    }

    /// The raw address of the own data slot `slot` of `object`, which `cached_own_writable_slot`
    /// admitted: the pointer is the admission's, so no caller admits again.
    ///
    /// # Safety
    /// As `cached_field_store_pointer`: the caller owns the raw writer's type and storage lifetime.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    unsafe fn own_slot_pointer(
        &mut self,
        object: Value,
        slot: SlotIndex,
        writes: crate::typed_ir::Type,
    ) -> Option<*mut Value> {
        // SAFETY: the admission proves the own data slot; the caller owns the raw writer's type
        // and storage lifetime obligations.
        unsafe { self.heap.flat_property_mut_ptr_unchecked(object, slot.index(), writes) }
    }

    /// Whether a loop region's native stores of `writes` to the own data slot `site` caches on
    /// `object` are admitted, and the slot's address for its entry record.
    pub fn cached_field_store_admission(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        site: u16,
        writes: crate::typed_ir::Type,
    ) -> Option<*mut Value> {
        let slot = self.cached_own_writable_slot(p, object, atom, site)?;
        let shape = self.heap.object(object)?.shape();
        // A Number store's own row admits the domain of the value it stores
        // (`Lowering::admit_slot_writes`): the entry keeps a Number slot's narrower type
        // rather than widening it to every Number, which would decline the code its compile
        // planned on that slot.
        let current = self.heap.slot_type(shape, slot.index());
        let writes = if writes == crate::typed_ir::Type::NUMBER && current.is_subtype(writes) {
            current
        } else {
            writes
        };
        // SAFETY: the address goes to the entry record alone; the region writes it as its admission says.
        unsafe { self.own_slot_pointer(object, slot, writes) }
    }

    /// Admit an own data slot once for a no-reentry operation. Its physical
    /// encoding is independent of the shape/descriptor permission to write it.
    fn cached_own_writable_slot(
        &self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        site: u16,
    ) -> Option<SlotIndex> {
        if !(self.specialized && p.specialized) || !self.field_cache_atom_eligible(atom) {
            return None;
        }
        let data = self.heap.object(object)?;
        let properties = data.properties(&self.heap.extras_arena);
        // A prototype's or a read global's stores move what code holds (`Object::note_value_write`).
        if properties.is_dictionary() || data.observes_value_writes(&self.heap.extras_arena) {
            return None;
        }
        let cache = self.field_cache_entry(site);
        if cache.holder != NO_FIELD_HOLDER || cache.receiver != data.exact_shape().raw() {
            return None;
        }
        let slot = cache.slot;
        if !self.own_slot_writable_now(object, data.shape(), atom, slot) {
            return None;
        }
        Some(slot)
    }

    /// Whether `atom` still names the own data slot `slot` of `object` (of `shape`) and its descriptor
    /// is writable. Integrity changes can update descriptor attributes without changing the
    /// receiver's shape, so `cached_own_writable_slot` rechecks the current own descriptor before
    /// bypassing the ordinary SetField path, which must observe read-only and accessor semantics.
    fn own_slot_writable_now(&self, object: Value, shape: ShapeId, atom: Atom, slot: SlotIndex) -> bool {
        self.property_shape_slot(shape, PropertyKey::string(atom)) == Some(slot)
            && self
                .property_attributes(object, PropertyKey::string(atom))
                .is_some_and(|attributes| attributes.writable && !attributes.accessor)
    }

    /// A cached own-data store or a cached property add to an ordinary object: neither runs
    /// guest code nor throws, so the dispatch loop's fast match completes both.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn cached_field_write_hit(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        value: Value,
        site: u16,
    ) -> bool {
        self.cached_field_store_hit(p, object, atom, value, site)
            || self.cached_field_add_hit(p, object, atom, value, site)
    }

    /// The add half of `cached_field_write_hit`, out of line so stores keep their code.
    #[inline(never)]
    pub(super) fn cached_field_add_hit(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        value: Value,
        site: u16,
    ) -> bool {
        if !(self.specialized && p.specialized)
            || !self.field_add_atom_eligible(atom)
            || (p.key_rule == crate::bytecode::KeyRule::TypedValue && value.is_undefined())
            || self.is_meta_hook_write_atom(atom)
        {
            return false;
        }
        let Some(data) = self.add_receiver(object, atom) else {
            return false;
        };
        if !self.object_admits_cached_add(data) {
            return false;
        }
        let (shape, link) = (data.shape(), data.proto_link());
        let site = self.field_cache_index(site);
        self.try_cached_field_add(object, atom, shape, link, value, site)
    }
}
