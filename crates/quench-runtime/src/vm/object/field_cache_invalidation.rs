//! Retirement of cached field answers when shapes, prototypes or method caches change.

use super::*;

impl Vm {
    pub(in crate::vm) fn invalidate_field_caches(&mut self) {
        self.reset_field_cache_tables();
        self.symbol_write_proofs.clear();
        self.symbol_load_proofs.clear();
        self.array_iteration_shape = None;
        self.collection_iteration_shape = None;
        self.array_species_proof = None;
        self.concat_spreadable_proof = None;
        self.for_in.forget_snapshot();
        self.species_slot_proof.set(None);
        self.promise_species_proof.take();
        self.promise_then_memo.take();
        self.heap.dependencies_mut().retire_all();
        self.enumerable_keys.clear();
        self.enumerable_key_lists.clear();
        self.enumerable_key_value_lists.clear();
        self.field_add_sets.clear();
        self.keyed_adds.clear();
        self.field_add_chains.clear();
        self.megamorphic_fields.clear();
        self.field_stubs.clear();
        self.heap.dependencies_mut().clear_inherited();
        self.accessor_fields.clear();
        self.instanceof_constructor_layouts = [None; INSTANCEOF_CONSTRUCTOR_LAYOUTS];
        self.in_presences = [None; super::super::in_presence::IN_PRESENCES];
        self.closure_shapes = [None; _];
        self.resolver_function_shape = None;
        self.bound_function_shape = None;
        self.function_name_shapes.clear();
        self.closure_templates.clear();
        self.iterator_result_header = None;
        self.reused_iterator_result = Value::UNDEFINED;
        self.descriptor_shapes = [None; _];
        self.descriptor_layout = None;
        self.regexp_object_header = None;
        self.regexp_last_index_layouts.clear();
        self.regexp_builtin_layouts.clear();
        self.regexp_symbol_layouts.clear();
    }
    /// Empties the per-site cache tables: the sites written since the last reset where they were
    /// tracked, else every site, which starts the tracking (`field_cache_writes`).
    fn reset_field_cache_tables(&mut self) {
        match &mut self.field_cache_writes {
            Some(sites) => {
                for &site in sites.iter() {
                    let site = site as usize;
                    self.field_caches.set(site, EMPTY_CACHE);
                    self.field_add_indices.set(site, NO_FIELD_ADD_SET);
                    self.megamorphic_field_indices
                        .set(site, NO_MEGAMORPHIC_FIELD);
                    self.inherited_field_indices.set(site, NO_INHERITED_FIELD);
                    self.accessor_field_indices.set(site, NO_ACCESSOR_FIELD);
                }
                sites.clear();
            }
            None => {
                self.field_caches.reset();
                self.field_add_indices.reset();
                self.megamorphic_field_indices.reset();
                self.inherited_field_indices.reset();
                self.accessor_field_indices.reset();
                self.field_cache_writes = Some(Vec::new());
            }
        }
    }
    /// Notes that `site`'s per-site cache entries change (`field_cache_writes`).
    pub fn note_field_cache_write(&mut self, site: usize) {
        if let Some(sites) = &mut self.field_cache_writes {
            if sites.len() < self.field_caches.len() / FIELD_CACHE_SPARSE_RESET_SHARE {
                sites.push(site as u32);
            } else {
                self.field_cache_writes = None;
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
