//! Named property set entry points: program-driven [[Set]], accessors, proxies and field records.

use super::field_cache_steps::retire_field_step;
use super::*;
use crate::staged::{Sloppy, Strictness};

impl Vm {
    pub(in crate::vm) fn set_property_with_program(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        value: Value,
    ) -> Result<(), JsError> {
        self.set_property_with_program_mode::<Sloppy>(p, object, atom, value)
    }

    pub(in crate::vm) fn set_property_with_program_mode<S: Strictness>(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        value: Value,
    ) -> Result<(), JsError> {
        self.set_property_program_writes::<S>(p, object, atom, value)
    }

    /// The writes of `set_property_with_program_mode`, which settles the prototype changes they queue.
    fn set_property_program_writes<S: Strictness>(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        value: Value,
    ) -> Result<(), JsError> {
        if object.is_null() || object.is_undefined() {
            let key = self.atom_name(atom).to_owned();
            return Err(self.nullish_assignment_error(p, object, &key));
        }
        if !self.is_object_like(object) {
            return self.set_non_object_property::<S>(p, object, atom, value);
        }
        let written = if let Some((target, handler)) = self.proxy_parts(object) {
            self.proxy_set_mode::<S>(
                p,
                target,
                handler,
                object,
                PropertyKey::string(atom),
                value,
            )?
        } else {
            self.set_property_with_receiver(p, object, atom, value, object)?
        };
        if written || !S::STRICT {
            Ok(())
        } else {
            Err(self.rejected_assignment_error(p, object, atom, false))
        }
    }

    fn set_non_object_property<S: Strictness>(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        value: Value,
    ) -> Result<(), JsError> {
        if p.key_rule == crate::bytecode::KeyRule::TypedValue {
            let key = self.atom_string(atom);
            if self.invoke_meta_newindex(p, object, key, value)? {
                return Ok(());
            }
            return Err(self.expected_error(p, Expected::AttemptToIndexANonObjectValue));
        }
        self.set_field_on_primitive::<S>(p, object, atom, value)
    }

    pub fn prototype_chain_contains_proxy(&self, object: Value) -> bool {
        let mut current = self.object_data(object).map(|data| data.proto());
        while let Some(value) = current.filter(|value| !value.is_null()) {
            if matches!(self.heap.get(value), Some(Cell::Proxy { .. })) {
                return true;
            }
            current = self.object_data(value).map(|data| data.proto());
        }
        false
    }

    pub fn property_accessor(&self, mut object: Value, atom: Atom) -> Option<PropertyAttributes> {
        loop {
            if self.heap.get(object).is_some_and(Cell::is_typed_array)
                && !matches!(
                    Self::typed_array_index_key(self.atom_name(atom)),
                    super::super::object_descriptors::TypedArrayIndexKey::NotCanonical
                )
            {
                return None;
            }
            if let Some(attributes) = self.property_attributes(object, PropertyKey::string(atom)) {
                return attributes.accessor.then_some(attributes);
            }
            if self.own_property(object, atom).is_some() {
                return None;
            }
            object = self.object_data(object)?.proto();
            if object.is_null() {
                return None;
            }
        }
    }

    pub(in crate::vm) fn inherited_write_blocked(&self, object: Value, atom: Atom) -> bool {
        let mut object = self.object_data(object).map(|data| data.proto());
        while let Some(current) = object.filter(|value| !value.is_null()) {
            if let Some(attributes) = self.property_attributes(current, PropertyKey::string(atom)) {
                return !attributes.accessor && !attributes.writable;
            }
            object = self.object_data(current).map(|data| data.proto());
        }
        false
    }
    /// How many runs of a lane body left at the site since its record was last reset,
    /// saturating at the leaves byte's maximum: the site's instability (the byte at `LEAVES_SHIFT`).
    #[inline]
    pub fn field_site_leaves(&self, site: usize) -> u8 {
        (self.field.caches.stored(site).slot >> field_cache_layout::LEAVES_SHIFT) as u8
    }
    #[inline]
    pub fn record_field_leave(&mut self, site: usize) {
        if !self.field_cache_records(site) {
            return;
        }
        let word = &mut self.field.caches.stored_mut(site).slot;
        if *word >> field_cache_layout::LEAVES_SHIFT != field_cache_layout::LEAVES_MASK {
            *word += 1 << field_cache_layout::LEAVES_SHIFT;
        }
    }
    pub(in crate::vm) fn record_field_cache(&mut self, site: usize, cache: FieldCache) {
        let before = self.field_get_rung(site);
        self.write_field_cache(site, cache);
        retire_field_step(site, before, self.field_get_rung(site));
    }

    fn write_field_cache(&mut self, site: usize, cache: FieldCache) {
        if !self.field_cache_records(site) || !proves_holder(cache) {
            return;
        }
        self.note_field_cache_write(site);
        // SAFETY: compiler-produced sites index exactly-sized cache vectors.
        let table_index = unsafe { self.field.megamorphic_indices.get_unchecked(site) };
        if table_index != NO_MEGAMORPHIC_FIELD {
            // SAFETY: every non-sentinel index is written when its table is pushed.
            let entries = unsafe {
                self.field
                    .megamorphic
                    .get_unchecked_mut(table_index as usize)
            };
            entries.insert(cache);
            self.set_primary_field_cache(site, cache);
            return;
        }
        let entry = self.field.caches.get(site);
        if (entry.receiver == cache.receiver && entry.holder == cache.holder)
            || entry.receiver == NO_FIELD_RECEIVER
        {
            self.set_primary_field_cache(site, cache);
            return;
        }
        let table_index = self.field.megamorphic.len() as u32;
        self.field
            .megamorphic
            .push(FieldCacheSet::with_pair(entry, cache));
        // SAFETY: compiler-produced sites index exactly-sized cache vectors.
        unsafe {
            self.field
                .megamorphic_indices
                .set_unchecked(site, table_index);
        }
        self.set_primary_field_cache(site, cache);
    }
    /// Makes `cache` the site's primary entry, keeping its leave count. The primary entry is the
    /// one the specializers' site rows read (`staged::entry::site_read`), so it is always the
    /// latest the interpreter resolved: a receiver whose shape moved on is read natively again
    /// after one leave, where a primary entry pinned to the first shape left on every read.
    /// The megamorphic set, which holds every entry, still answers the interpreter's misses.
    fn set_primary_field_cache(&mut self, site: usize, cache: FieldCache) {
        let leaves = self.field_site_leaves(site);
        self.field.caches.set(site, cache);
        if leaves != 0 {
            self.field.caches.stored_mut(site).slot |=
                u32::from(leaves) << field_cache_layout::LEAVES_SHIFT;
        }
    }
    #[inline(always)]
    pub(in crate::vm) fn megamorphic_field_cache(
        &self,
        site: usize,
        receiver: quench_edge::ShapeId,
        holder: Option<quench_edge::ShapeId>,
    ) -> Option<FieldCache> {
        // SAFETY: compiler-produced sites index exactly-sized cache vectors;
        // every non-sentinel index was installed together with its table.
        let table_index = unsafe { self.field.megamorphic_indices.get_unchecked(site) };
        if table_index == NO_MEGAMORPHIC_FIELD {
            return None;
        }
        unsafe {
            self.field
                .megamorphic
                .get_unchecked(table_index as usize)
                .lookup(receiver, holder)
        }
    }
}

/// Whether `cache` is a proof its hit may trust. A holder entry keys the receiver by shape alone and
/// reads the holder through the receiver's live link, so the receiver shape must fix that link. The
/// empty shape does not: every object without properties starts there, whatever its prototype (an
/// array, a fresh `Object.create(p)`), so a holder entry on it would answer for any of them.
fn proves_holder(cache: FieldCache) -> bool {
    cache.holder == NO_FIELD_HOLDER || cache.receiver != EMPTY_SHAPE.word()
}
