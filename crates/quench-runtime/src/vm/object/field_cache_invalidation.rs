//! Retirement of cached field answers when shapes, prototypes or method caches change.

use super::*;

impl Vm {
    pub(in crate::vm) fn invalidate_field_caches(&mut self) {
        self.reset_field_cache_tables();
        self.shape_proofs.symbol_write_proofs.clear();
        self.shape_proofs.symbol_load_proofs.clear();
        self.shape_proofs.array_iteration_shape = None;
        self.shape_proofs.collection_iteration_shape = None;
        self.shape_proofs.array_species_proof = None;
        self.shape_proofs.concat_spreadable_proof = None;
        self.object_tables.for_in.forget_snapshot();
        self.shape_proofs.species_slot_proof.set(None);
        self.shape_proofs.promise_species_proof.take();
        self.shape_proofs.promise_then_memo.take();
        self.core.heap.dependencies_mut().retire_all();
        self.object_tables.enumerable_keys.clear();
        self.object_tables.enumerable_key_lists.clear();
        self.object_tables.enumerable_key_value_lists.clear();
        self.field_state.field_add_sets.clear();
        self.field_state.keyed_adds.clear();
        self.field_state.field_add_chains.clear();
        self.field_state.megamorphic_fields.clear();
        self.field_state.field_stubs.clear();
        self.core.heap.dependencies_mut().clear_inherited();
        self.field_state.accessor_fields.clear();
        self.shape_proofs.instanceof_constructor_layouts = [None; INSTANCEOF_CONSTRUCTOR_LAYOUTS];
        self.shape_proofs.in_presences = [None; super::super::in_presence::IN_PRESENCES];
        self.shape_state.closure_shapes = [None; _];
        self.shape_state.resolver_function_shape = None;
        self.shape_state.bound_function_shape = None;
        self.shape_state.function_name_shapes.clear();
        self.shape_proofs.closure_templates.clear();
        self.shape_proofs.iterator_result_header = None;
        self.shape_proofs.reused_iterator_result = Value::UNDEFINED;
        self.shape_state.descriptor_shapes = [None; _];
        self.shape_state.descriptor_layout = None;
        self.string_state.regexp_object_header = None;
        self.string_state.regexp_last_index_layouts.clear();
        self.string_state.regexp_builtin_layouts.clear();
        self.string_state.regexp_symbol_layouts.clear();
    }
    /// Empties the per-site cache tables: the sites written since the last reset where they were
    /// tracked, else every site, which starts the tracking (`field_cache_writes`).
    fn reset_field_cache_tables(&mut self) {
        match &mut self.field_state.field_cache_writes {
            Some(sites) => {
                for &site in sites.iter() {
                    let site = site as usize;
                    self.field_state.field_caches.set(site, EMPTY_CACHE);
                    self.field_state
                        .field_add_indices
                        .set(site, NO_FIELD_ADD_SET);
                    self.field_state
                        .megamorphic_field_indices
                        .set(site, NO_MEGAMORPHIC_FIELD);
                    self.field_state
                        .inherited_field_indices
                        .set(site, NO_INHERITED_FIELD);
                    self.field_state
                        .accessor_field_indices
                        .set(site, NO_ACCESSOR_FIELD);
                }
                sites.clear();
            }
            None => {
                self.field_state.field_caches.reset();
                self.field_state.field_add_indices.reset();
                self.field_state.megamorphic_field_indices.reset();
                self.field_state.inherited_field_indices.reset();
                self.field_state.accessor_field_indices.reset();
                self.field_state.field_cache_writes = Some(Vec::new());
            }
        }
    }
    /// Notes that `site`'s per-site cache entries change (`field_cache_writes`).
    pub fn note_field_cache_write(&mut self, site: usize) {
        if let Some(sites) = &mut self.field_state.field_cache_writes {
            if sites.len() < self.field_state.field_caches.len() / FIELD_CACHE_SPARSE_RESET_SHARE {
                sites.push(site as u32);
            } else {
                self.field_state.field_cache_writes = None;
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
