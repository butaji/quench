//! Field add fills: defining a field through a cached add and recording its prototype proof.

use super::*;

impl Vm {
    /// CreateDataPropertyOrThrow of the non-index key `atom` (a class field or literal
    /// property) through the site's add cache. A define never consults the prototype chain,
    /// so an entry needs only the source shape: the object's shape proves the key absent, and
    /// `class_field_define_target` proves no exotic own property or integrity level intervenes.
    pub fn define_field_cached(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        value: Value,
        site: u16,
        function: u32,
    ) -> Result<(), JsError> {
        let key = PropertyKey::string(atom);
        let cacheable = self.specialized && p.specialized && self.field_cache_atom_eligible(atom);
        let Some(shape) = self.class_field_define_target(object).filter(|_| cacheable) else {
            return self.define_class_field(p, object, key, value);
        };
        // The site's proved define, as the lane takes it inline: above all the plain value write
        // over a name the receiver's exact shape already holds, as a receiver made in its
        // constant layout does (`preshaped_receiver`).
        if self.proved_field_define_hit(object, atom, value, site) {
            return Ok(());
        }
        let site = self.field_cache_index(site);
        if let Some((_, cache)) = self.field_add_entry(site, shape, atom) {
            let (target_shape, slot) = (cache.target_shape, cache.slot);
            debug_assert!(self.class_field_is_plain_add(object, key));
            self.apply_cached_field_add(object, atom, shape, target_shape, slot, value);
            return Ok(());
        }
        self.define_field_missed(p, object, atom, value, site, shape, function)
    }

    /// The define of `define_field_cached` that its add entry does not answer: an overwrite of the
    /// entry the site holds, or a define the class field may record as the add entry of the
    /// transition it makes from `shape`.
    pub(super) fn define_field_missed(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        value: Value,
        site: usize,
        shape: u32,
        function: u32,
    ) -> Result<(), JsError> {
        let key = PropertyKey::string(atom);
        if let Some(entry) = self.field_define_overwrite(object, atom) {
            self.define_class_field(p, object, key, value)?;
            self.record_field_cache(site, entry);
            return Ok(());
        }
        let plain = self.class_field_is_plain_add(object, key);
        let layout = self.object_data(object).map_or(0, Object::layout_id);
        self.define_class_field(p, object, key, value)?;
        let target_shape = self.object_data(object).map_or(shape, Object::shape);
        if plain && let Some(slot) = self.appended_class_field_slot(shape, target_shape, atom) {
            self.record_class_field_add(
                p,
                function,
                site,
                atom,
                value,
                (shape, layout, target_shape, slot),
            );
        }
        Ok(())
    }

    /// The slot a define of `atom` appends when it takes `shape` to `target_shape`, where neither
    /// shape is a dictionary and the new slot is the one `shape` appends; `None` otherwise.
    fn appended_class_field_slot(&self, shape: u32, target_shape: u32, atom: Atom) -> Option<u16> {
        if self.shape_is_dictionary(shape) || self.shape_is_dictionary(target_shape) {
            return None;
        }
        let slot = self.shape_slot(target_shape, atom)?;
        if slot != self.shapes[shape as usize].storage_len() {
            return None;
        }
        u16::try_from(slot).ok()
    }

    /// Whether the chain from the prototype `link` names still has the shapes the add entry
    /// of `shape` and `atom` recorded, which then holds that proof under the chain's cell.
    /// Every link becomes a prototype first, so a later change to any of them retires the
    /// proof (`Vm::chain_cell`).
    #[cold]
    #[inline(never)]
    pub(super) fn prove_field_add_chain(
        &mut self,
        set: usize,
        shape: u32,
        atom: Atom,
        link: ProtoLink,
    ) -> bool {
        // Each entry records one prototype chain; the receiver's must be one of them.
        let entries = self.field.add_sets[set]
            .matching(shape, atom)
            .collect::<smallvec::SmallVec<[usize; FIELD_ADD_CACHE_WAYS]>>();
        for index in entries {
            let cache = *self.field.add_sets[set].entry(index);
            let Some(proved) = self.prove_add_chain(&cache, link) else {
                continue;
            };
            if let Some(cell) = proved {
                let cache = self.field.add_sets[set].entry_mut(index);
                cache.proved = Some(cell);
                cache.proved_prototype = link;
            }
            return true;
        }
        false
    }

    #[inline(always)]
    pub(super) fn field_add_prototype_chain_matches(
        &self,
        mut prototype: Value,
        expected: &[u32],
    ) -> bool {
        for expected_shape in expected {
            let Some(data) = self.heap.object(prototype) else {
                return false;
            };
            if data.shape() != *expected_shape
                || data.has_exotic_access()
                || self.shape_is_dictionary(data.shape())
            {
                return false;
            }
            prototype = data.proto();
        }
        prototype.is_null()
    }

    #[inline]
    fn field_cache_program_eligible(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        value: Value,
    ) -> bool {
        self.specialized
            && p.specialized
            && !self.is_private_name(atom)
            && !self.is_meta_hook_write_atom(atom)
            && !(p.key_rule == crate::bytecode::KeyRule::TypedValue
                && self.typed_store_needs_general(object, atom, value, false))
    }

    #[inline(always)]
    /// Store through the field cache when it covers the write: a plain data
    /// object whose shape hits the site. Strictness only shapes failures, so
    /// a hit is the same store either way; a miss changes nothing. `store_owed` is false when
    /// `cached_own_store_hit` already probed the store half and missed, leaving the add half.
    pub(in crate::vm) fn set_field_cache_hit(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        value: Value,
        site: u16,
        store_owed: bool,
    ) -> bool {
        if !self.field_cache_program_eligible(p, object, atom, value) {
            return false;
        }
        let Some(data) = self.heap.object(object).filter(|d| !d.has_exotic_access()) else {
            return false;
        };
        if data.has_meta_descriptor() && self.atom.meta_hooks.newindex_installed {
            return false;
        }
        let disallow_add =
            p.key_rule == crate::bytecode::KeyRule::TypedValue && value.is_undefined();
        let (shape, link, extensible) = (data.shape(), data.proto_link(), data.is_extensible());
        let site = self.field_cache_index(site);
        (store_owed && self.try_cached_field_store(object, atom, shape, value, site))
            || (!disallow_add
                && extensible
                && self.field_cache_atom_eligible(atom)
                && self.try_cached_field_add(object, atom, shape, link, value, site))
    }

    pub(super) fn try_cached_field_store(
        &mut self,
        object: Value,
        atom: Atom,
        shape: u32,
        value: Value,
        site: usize,
    ) -> bool {
        let cache = self.field.caches.get(site);
        let (cache, kind) = if cache.receiver == shape && cache.holder == NO_FIELD_HOLDER {
            (cache, 0)
        } else if let Some(cache) = self.megamorphic_field_cache(site, shape, NO_FIELD_HOLDER) {
            (cache, POLYMORPHIC_HIT_TIER)
        } else {
            return false;
        };
        // Callable writes matter only to method caches, so atoms no cache names skip the probe.
        let invalidates_method = self.method_caches_may_name(atom)
            && self.cached_store_is_callable(object, cache.slot as usize, value);
        // SAFETY: a matching immutable shape proves the cached slot layout.
        unsafe {
            self.heap
                .property_set_unchecked(object, cache.slot as usize, value);
        }
        if invalidates_method {
            self.invalidate_method_caches_for_atom(atom);
        }
        #[cfg(feature = "profile-field-primitives")]
        self.profile
            .field_primitives
            .hit(crate::profile::field_primitives::Path::GeneralStore);
        self.profile.field_cache_hit(kind, 0);
        true
    }
}
