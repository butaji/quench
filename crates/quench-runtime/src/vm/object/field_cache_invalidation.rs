//! What a retirement clears besides the retired dependency's own readers. `Vm::retire_dependency` is the only caller.

use super::*;

impl Vm {
    /// Clears the per-site tables (sparse reset), the field tables the sites share, and the caches derived from shapes.
    pub(in crate::vm) fn clear_retired_caches(&mut self) {
        self.field.reset_written();
        self.clear_field_tables();
        self.clear_shape_derived();
    }

    fn clear_field_tables(&mut self) {
        self.field.add_sets.clear();
        self.field.keyed_adds.clear();
        self.field.add_chains.clear();
        self.field.megamorphic.clear();
        self.field.accessors.clear();
    }

    fn clear_shape_derived(&mut self) {
        self.proof.symbol_write.clear();
        self.proof.symbol_load.clear();
        self.shape.array_iteration = None;
        self.shape.collection_iteration = None;
        self.proof.array_species.take();
        self.proof.concat_spreadable.take();
        self.shape.for_in.forget_snapshot();
        self.proof.species_slot.set(None);
        self.proof.promise_species.take();
        self.shape.promise_then_memo.take();
        self.heap.dependencies_mut().retire_all();
        self.shape.enumerable_keys.clear();
        self.shape.enumerable_key_table.clear();
        self.heap.dependencies_mut().clear_inherited();
        self.proof.instanceof_constructor_layouts = [None; INSTANCEOF_CONSTRUCTOR_LAYOUTS];
        *self.proof.in_presences.borrow_mut() = [None; super::super::in_presence::IN_PRESENCES];
        self.shape.closure = Default::default();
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

    /// Notes that `site`'s per-site cache entries change (`field_cache_writes`).
    #[inline]
    pub fn note_field_cache_write(&mut self, site: usize) {
        if let Some(sites) = &mut self.field.cache_writes {
            if sites.len() < self.field.caches.len() / FIELD_CACHE_SPARSE_RESET_SHARE {
                sites.push(site as u32);
            } else {
                self.field.cache_writes = None;
            }
        }
    }
}
