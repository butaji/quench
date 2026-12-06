//! Retirement of cached field answers when shapes, prototypes or method caches change.

use super::*;

impl Vm {
    pub(in crate::vm) fn invalidate_field_caches(&mut self) {
        self.reset_field_cache_tables();
        self.proof.symbol_write.clear();
        self.proof.symbol_load.clear();
        self.shape.array_iteration = None;
        self.shape.collection_iteration = None;
        self.proof.array_species = None;
        self.proof.concat_spreadable = None;
        self.shape.for_in.forget_snapshot();
        self.proof.species_slot.set(None);
        self.proof.promise_species.take();
        self.shape.promise_then_memo.take();
        self.heap.dependencies_mut().retire_all();
        self.shape.enumerable_keys.clear();
        self.shape.enumerable_key_lists.clear();
        self.shape.enumerable_key_value_lists.clear();
        self.field.add_sets.clear();
        self.field.keyed_adds.clear();
        self.field.add_chains.clear();
        self.field.megamorphic.clear();
        self.field.stubs.clear();
        self.heap.dependencies_mut().clear_inherited();
        self.field.accessors.clear();
        self.proof.instanceof_constructor_layouts = [None; INSTANCEOF_CONSTRUCTOR_LAYOUTS];
        self.proof.in_presences = [None; super::super::in_presence::IN_PRESENCES];
        self.shape.closure = [None; _];
        self.shape.resolver_function = None;
        self.shape.bound_function = None;
        self.shape.function_name.clear();
        self.call.closure_templates.clear();
        self.shape.iterator_result_header = None;
        self.reuse.iterator_result = Value::UNDEFINED;
        self.shape.descriptor = [None; _];
        self.shape.descriptor_layout = None;
        self.regexp.object_header = None;
        self.regexp.last_index_layouts.clear();
        self.regexp.builtin_layouts.clear();
        self.regexp.symbol_layouts.clear();
    }
    /// Empties the per-site cache tables: the sites written since the last reset where they were
    /// tracked, else every site, which starts the tracking (`field_cache_writes`).
    fn reset_field_cache_tables(&mut self) {
        match &mut self.field.written_cache_sites {
            Some(sites) => {
                for &site in sites.iter() {
                    let site = site as usize;
                    self.field.caches.set(site, EMPTY_CACHE);
                    self.field.add_indices.set(site, NO_FIELD_ADD_SET);
                    self.field
                        .megamorphic_indices
                        .set(site, NO_MEGAMORPHIC_FIELD);
                    self.field.inherited_indices.set(site, NO_INHERITED_FIELD);
                    self.field.accessor_indices.set(site, NO_ACCESSOR_FIELD);
                }
                sites.clear();
            }
            None => {
                self.field.caches.reset();
                self.field.add_indices.reset();
                self.field.megamorphic_indices.reset();
                self.field.inherited_indices.reset();
                self.field.accessor_indices.reset();
                self.field.written_cache_sites = Some(Vec::new());
            }
        }
    }
    /// Notes that `site`'s per-site cache entries change (`field_cache_writes`).
    pub fn note_field_cache_write(&mut self, site: usize) {
        if let Some(sites) = &mut self.field.written_cache_sites {
            if sites.len() < self.field.caches.len() / FIELD_CACHE_SPARSE_RESET_SHARE {
                sites.push(site as u32);
            } else {
                self.field.written_cache_sites = None;
            }
        }
    }
    pub(in crate::vm) fn invalidate_method_caches_for_key(&mut self, key: PropertyKey) {
        match key {
            PropertyKey::String(atom) | PropertyKey::Private(_, atom) => {
                self.invalidate_method_caches_for_atom(atom);
            }
            PropertyKey::Symbol(_) => {}
        }
    }
}
