//! The object bases native code reads, as a JavaScript step's dispatch holds them: the
//! bases a native entry stands on, and their rereads.

use super::*;

#[quench_macros::ext(JsStepDispatchInline)]
impl JsStepDispatch {
    /// Object loads, stores and barriers share these bases in lane and general code.
    /// Allocation or collection between native entries may move any of them.
    /// The bases native code reads, as `vm` holds them now. They stand while this VM's record
    /// layout (`Heap::native_layout_epoch`: collections, record blocks, mark blocks), method
    /// cache atom words, typed view directory and slot tracking are as last read, and the
    /// lazily made empty string and unit strings exist: then one pass of compares replaces the
    /// rereads every allocating, call or step helper ends with.
    #[inline]
    pub(super) fn refresh_object_bases(&mut self, vm: &Vm) {
        let layout = vm.heap_reads().native_layout_epoch();
        let atoms = vm.field_state.method_cache_atoms.words();
        let (directory, pages) = vm.heap_reads().typed_view_directory();
        if self.records_stand(vm, layout, atoms, (directory, pages)) && self.templates_stand(vm) {
            return;
        }
        self.reread_object_bases(vm);
        (self.layout_seen, self.bases_vm) = (layout, (vm as *const Vm).addr());
    }

    /// Whether the record bases `refresh_object_bases` reads still stand as last read: the VM,
    /// the layout, the method cache atom words, the typed view directory and the store watch.
    fn records_stand(
        &self,
        vm: &Vm,
        layout: u64,
        atoms: &[u64],
        (directory, pages): (*const usize, usize),
    ) -> bool {
        self.bases_vm == (vm as *const Vm).addr()
            && self.layout_seen == layout
            && self.method_cache_atoms == atoms.as_ptr() as usize
            && self.method_cache_atom_words == atoms.len()
            && self.typed_view_directory == directory.addr()
            && self.typed_view_pages == pages
            && self.store_watch == vm.heap_reads().store_watch_word()
    }

    /// Whether the templates and strings the bases name still stand: the empty string and the
    /// unit strings exist, and the empty object and array prototypes and collection base are as read.
    fn templates_stand(&self, vm: &Vm) -> bool {
        self.empty_string != Value::DELETED.to_bits()
            && self.ascii_unit_strings != 0
            && self.empty_object_proto == vm.realm_object_prototype(vm.core.realm.globals).to_bits()
            && self.empty_array_proto
                == vm
                    .array_prototype_for_realm(vm.core.realm.globals)
                    .to_bits()
            && self.collection_record_base
                == vm
                    .heap_reads()
                    .collection_record_base()
                    .map_or(0, |base| base as usize)
    }

    #[cold]
    #[inline(never)]
    pub(super) fn reread_object_bases(&mut self, vm: &Vm) {
        self.reread_templates(vm);
        self.reread_record_bases(vm);
        self.reread_collection_state(vm);
        self.empty_string = vm.empty_string_word().to_bits();
        self.store_watch = vm.heap_reads().store_watch_word();
        let atoms = vm.field_state.method_cache_atoms.words();
        (self.method_cache_atoms, self.method_cache_atom_words) =
            (atoms.as_ptr() as usize, atoms.len());
    }

    /// The empty object's and array's templates, which are dropped with the bases, and their cursors.
    fn reread_templates(&mut self, vm: &Vm) {
        // The empty object's template is dropped with the bases: the next empty allocation's helper
        // makes an object again, which captures the template anew (`capture_empty_object`).
        self.empty_object_proto = vm.realm_object_prototype(vm.core.realm.globals).to_bits();
        (self.empty_object_layout, self.empty_object_payload) = (0, 0);
        self.object_cursor = vm.heap_reads().native_object_cursor();
        // The empty array's template is dropped with the bases, as the object's is (`capture_empty_array`).
        self.empty_array_proto = vm
            .array_prototype_for_realm(vm.core.realm.globals)
            .to_bits();
        (self.empty_array_layout, self.empty_array_payload) = (0, 0);
        self.array_cursor = vm.heap_reads().native_array_cursor();
    }

    /// The record bases of the heap's kinds, as the VM reads them now.
    fn reread_record_bases(&mut self, vm: &Vm) {
        self.object_record_base = vm
            .heap_reads()
            .object_record_base()
            .map_or(0, |base| base as usize);
        self.function_record_base = vm
            .heap_reads()
            .function_record_base()
            .map_or(0, |base| base as usize);
        self.array_record_base = vm
            .heap_reads()
            .array_record_base()
            .map_or(0, |base| base as usize);
        self.collection_record_base = vm
            .heap_reads()
            .collection_record_base()
            .map_or(0, |base| base as usize);
        self.string_record_base = vm
            .heap_reads()
            .string_record_base()
            .map_or(0, |base| base as usize);
        self.ascii_unit_strings = vm
            .heap_reads()
            .ascii_unit_strings_base()
            .map_or(0, |base| base as usize);
    }

    /// The typed view directory, the buffer relocations, the collection epoch and the mark blocks.
    fn reread_collection_state(&mut self, vm: &Vm) {
        let (directory, pages) = vm.heap_reads().typed_view_directory();
        (self.typed_view_directory, self.typed_view_pages) = (directory.addr(), pages);
        self.buffer_relocations = quench_runtime::tier_surface::buffer_relocations_address().addr();
        self.epoch = vm.heap_reads().collection_epoch();
        let (blocks, count) = vm.heap_reads().native_object_mark_blocks();
        (self.object_mark_blocks, self.object_mark_block_count) = (blocks as usize, count);
        let (blocks, count) = vm.heap_reads().native_function_mark_blocks();
        (self.function_mark_blocks, self.function_mark_block_count) = (blocks as usize, count);
        let (blocks, count) = vm.heap_reads().native_array_mark_blocks();
        (self.array_mark_blocks, self.array_mark_block_count) = (blocks as usize, count);
    }

    /// The run state a region's run leaves, reset to `idle`'s.
    #[inline(always)]
    pub(super) fn reset_region_run(&mut self) {
        self.set_captures_word(0);
        (self.inlined, self.exit_line, self.returned_pc) = (0, 0, 0);
        (
            self.lane_values_top,
            self.lane_values_end,
            self.lane_activations_top,
            self.lane_frames_end,
        ) = (0, 0, 0, 0);
        self.environment_storage = quench_runtime::tier_surface::absent_environment_storage();
        self.outcome = None;
    }

    /// Readies a region's parked dispatch for another run of the activation it was last fully
    /// bound for (`EntryStamp`): its program, frame, register, local and body words, `this` slot
    /// and frame capture view stand (the run binds its captures itself, `osr_lane::bind_captures`).
    /// What the VM may have changed since is bound again: its run storage, the run state, the
    /// bases (a compare-only pass while nothing moved), the program's
    /// field entries (a moved cache table moves them) and the store specialization.
    #[inline]
    pub(super) fn rewarm_region(&mut self, vm: &mut Vm, program_specialized: bool) {
        self.bind_run_storage(vm);
        self.reset_region_run();
        self.refresh_object_bases(vm);
        self.field_entries = vm.program_field_entries(self.program_id).unwrap_or(0);
        self.stores_specialized = usize::from(vm.core.specialized && program_specialized);
    }
}
