//! The JS step dispatch's per-frame state: the native binding of its storage and captures, the object and array bases it refreshes, and the region rebinding.

use super::*;

#[quench_macros::ext(JsStepDispatchOps2)]
impl JsStepDispatch {
    /// The payload of no activation: no frame, registers, locals or VM, every base word unbound.
    pub(super) fn idle() -> Self {
        Self {
            head: JsStepHead {
                loop_entry: 0,
                array_record_base: 0, collection_record_base: 0, string_record_base: 0, object_record_base: 0, function_record_base: 0,
                object_mark_blocks: 0, object_mark_block_count: 0, function_mark_blocks: 0, function_mark_block_count: 0,
                property_buffer: 0, field_entries: 0, native_locals: std::ptr::null_mut(), local_count: 0,
                epoch: 0, method_cache_atoms: 0, method_cache_atom_words: 0, stores_specialized: 0, store_watch: 0,
                empty_string: Value::DELETED.to_bits(),
                environment_storage: quench_runtime::tier_surface::absent_environment_storage(),
                array_mark_blocks: 0, array_mark_block_count: 0,
                typed_view_directory: 0, typed_view_pages: 0, buffer_relocations: 0,
                vm: 0, residual: 0, lane_context: 0, returned_pc: 0,
                lane_values_top: 0, lane_values_end: 0, lane_activations_top: 0, lane_frames_end: 0,
                object_cursor: 0, empty_object_layout: 0, empty_object_payload: 0, empty_object_proto: 0,
                array_cursor: 0, empty_array_layout: 0, empty_array_payload: 0, empty_array_proto: 0,
                ascii_unit_strings: 0,
                armed_array_proofs: quench_runtime::tier_surface::armed_proofs_address(),
                array_chain_index_free_address: quench_runtime::tier_surface::index_free_chain_link_address(),
                plain_depth: 0, plain_depth_limit: 0, body_table: 0, activation_count: 0, body_top: 0, native_table: 0,
                pop_observed_header: pop_observed_header_in_lane as *const () as usize,
            },
            program_id: ProgramId::MAIN, frame: usize::MAX, allow_inline_calls: false, start_pc: 0,
            #[cfg(feature = "native-execution")]
            stop_pc: JS_NO_STOP_PC,
            native_registers: std::ptr::null_mut(), register_count: 0,
            fixed_this_slot: std::ptr::null(),
            call_cache: 0, layout_seen: u64::MAX, bases_vm: 0, frameless: 0, call_targets: 0, proper_tail_calls: 0, element_get: 0,
            body: std::ptr::null(), inlined: 0, exit_line: 0,
            outcome: None,
        }
    }

    /// The VM stays in place throughout this entry. Derive the owner address
    /// from the same full-VM pointer as semantic callouts, without creating a
    /// shared borrow that later mutable callouts would invalidate. Rebind on
    /// every entry, including reuse of the thread-local lane frame by another VM.
    pub(super) fn bind_native_storage(&mut self, vm: *mut Vm) {
        let offset = Vm::PROPERTY_BUFFER_OFFSET;
        self.property_buffer = vm.cast::<u8>().wrapping_add(offset) as usize;
        self.frameless = frameless::general_frameless_admit as *const () as usize;
        // SAFETY: the VM outlives this entry; the eval flags hold through it (`function_matches_in_lane`).
        let vm_ref = unsafe { &*vm };
        self.bind_run_storage(vm_ref);
        self.proper_tail_calls = u64::from(vm_ref.host.proper_tail_calls());
        self.element_get = general_elements::general_element_get as *const () as usize;
    }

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
        let atoms = vm.method_cache_atoms.words();
        let (directory, pages) = vm.heap_reads().typed_view_directory();
        if self.bases_vm == (vm as *const Vm).addr() && self.layout_seen == layout
            && self.method_cache_atoms == atoms.as_ptr() as usize && self.method_cache_atom_words == atoms.len()
            && self.typed_view_directory == directory.addr() && self.typed_view_pages == pages
            && self.store_watch == vm.heap_reads().store_watch_word()
            && self.empty_string != Value::DELETED.to_bits() && self.ascii_unit_strings != 0
            && self.empty_object_proto == vm.realm_object_prototype(vm.realm.globals).to_bits()
            && self.empty_array_proto == vm.array_prototype_for_realm(vm.realm.globals).to_bits()
            && self.collection_record_base == vm.heap_reads().collection_record_base().map_or(0, |base| base as usize)
        {
            return;
        }
        self.reread_object_bases(vm);
        (self.layout_seen, self.bases_vm) = (layout, (vm as *const Vm).addr());
    }

    #[cold]
    #[inline(never)]
    pub(super) fn reread_object_bases(&mut self, vm: &Vm) {
        // The empty object's template is dropped with the bases: the next empty allocation's helper
        // makes an object again, which captures the template anew (`capture_empty_object`).
        self.empty_object_proto = vm.realm_object_prototype(vm.realm.globals).to_bits();
        (self.empty_object_layout, self.empty_object_payload) = (0, 0);
        self.object_cursor = vm.heap_reads().native_object_cursor();
        // The empty array's template is dropped with the bases, as the object's is (`capture_empty_array`).
        self.empty_array_proto = vm.array_prototype_for_realm(vm.realm.globals).to_bits();
        (self.empty_array_layout, self.empty_array_payload) = (0, 0);
        self.array_cursor = vm.heap_reads().native_array_cursor();
        self.object_record_base = vm.heap_reads().object_record_base().map_or(0, |base| base as usize);
        self.function_record_base = vm.heap_reads().function_record_base().map_or(0, |base| base as usize);
        self.array_record_base = vm.heap_reads().array_record_base().map_or(0, |base| base as usize);
        self.collection_record_base = vm.heap_reads().collection_record_base().map_or(0, |base| base as usize);
        self.string_record_base = vm.heap_reads().string_record_base().map_or(0, |base| base as usize);
        self.ascii_unit_strings = vm.heap_reads().ascii_unit_strings_base().map_or(0, |base| base as usize);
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
        self.empty_string = vm.empty_string_word().to_bits();
        self.store_watch = vm.heap_reads().store_watch_word();
        let atoms = vm.method_cache_atoms.words();
        (self.method_cache_atoms, self.method_cache_atom_words) = (atoms.as_ptr() as usize, atoms.len());
    }

    /// Records `object`, the empty object `Vm::object` just made for the current realm's prototype,
    /// as the template an inline empty allocation copies: its two record words and the prototype
    /// they were made for. The words depend on the prototype only (`Object::new`). Nothing is
    /// captured where allocation is profiled per record, which the inline path would skip.
    pub(super) fn capture_empty_object(&mut self, vm: &Vm, object: Value) {
        if cfg!(any(feature = "profile-memory", feature = "profile-aggregate")) {
            return;
        }
        let Some(record) = vm.heap_reads().object_record(object) else { return };
        let (payload, layout) = record.stored_words();
        self.empty_object_proto = vm.realm_object_prototype(vm.realm.globals).to_bits();
        (self.empty_object_payload, self.empty_object_layout) = (payload, u64::from(layout));
    }

    /// Records `array`, the zero-length array `Vm::hole_array(0)` just made for the current realm's
    /// Array prototype, as the template an inline empty array allocation copies. Its elements are
    /// the static empty header, so the record's two words depend on the prototype only
    /// (`ArrayObject::fresh`), as an empty object's do. Not captured under per-record profiling.
    pub(super) fn capture_empty_array(&mut self, vm: &Vm, array: Value) {
        if cfg!(any(feature = "profile-memory", feature = "profile-aggregate")) {
            return;
        }
        let Some(record) = vm.heap_reads().object(array) else { return };
        let (payload, layout) = record.stored_words();
        self.empty_array_proto = vm.array_prototype_for_realm(vm.realm.globals).to_bits();
        (self.empty_array_payload, self.empty_array_layout) = (payload, u64::from(layout));
    }

    /// Readies a region's parked dispatch (`CompiledOsrRegion::parked`) for a run of `program`
    /// above VM frame `frame`: the words `JsStepDispatch::with_function` and
    /// `bind_native_storage` bind, the run state the last run left reset to `idle`'s, and the
    /// bases refreshed (`refresh_heap_bases`), which reread only what moved since the last run.
    /// The words the run's binds set (`osr_lane`) are theirs.
    pub(super) fn rebind_region(&mut self, vm: &mut Vm, program_id: ProgramId, program: &ResidualProgram, frame: usize, registers: *mut Value) {
        self.bind_lane_storage(std::ptr::from_mut(vm));
        (self.program_id, self.frame) = (program_id, frame);
        // The window the capture view reads and writes is the run's own, which the parked dispatch
        // last ran in only where the activation is the same; set before the bases are refreshed.
        self.native_registers = registers;
        self.reset_region_run();
        self.refresh_heap_bases(vm, program);
    }

    /// The run state a region's run leaves, reset to `idle`'s.
    #[inline(always)]
    pub(super) fn reset_region_run(&mut self) {
        self.set_captures_word(0);
        (self.inlined, self.exit_line, self.returned_pc) = (0, 0, 0);
        (self.lane_values_top, self.lane_values_end, self.lane_activations_top, self.lane_frames_end) = (0, 0, 0, 0);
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
        vm.frameless.bind(self);
        self.field_entries = vm.program_field_entries(self.program_id).unwrap_or(0);
        self.stores_specialized = usize::from(vm.specialized && program_specialized);
    }

    /// Refresh the additional frame and array views read by native code.
    pub(super) fn refresh_heap_bases(&mut self, vm: &Vm, program: &ResidualProgram) {
        self.refresh_object_bases(vm);
        self.fixed_this_slot = vm.frames.get(self.frame)
            .filter(|frame| frame.fixed_this)
            .map_or(std::ptr::null(), |frame| &frame.this as *const Value);
        self.refresh_capture_view(vm);
        vm.frameless.bind(self);
        self.field_entries = vm.program_field_entries(self.program_id).unwrap_or(0);
        self.stores_specialized = usize::from(vm.specialized && program.specialized);
    }

    /// The window's captures word (`CONTEXT_BODY`): the frame's dense capture slots, which generated reads
    /// index (their address, count, and whether they admit every direct store), held in the window's header.
    pub(super) fn captures_word(&self) -> u64 {
        // SAFETY: `native_registers` is the bound window, whose header is its own.
        unsafe { frame_word(self.native_registers, CONTEXT_BODY) }
    }

    pub(super) fn set_captures_word(&self, word: u64) {
        // SAFETY: as `captures_word`; the dispatch owns the header of the window it runs in.
        unsafe { set_frame_word(self.native_registers, CONTEXT_BODY, word) }
    }

    /// The frame's dense capture slots, which generated reads index (the window's captures word): none
    /// while its slot memo is missing or stale, or its storage is not dense, and a read then
    /// leaves at its record.
    pub(super) fn refresh_capture_view(&mut self, vm: &Vm) {
        let held = self.captures_word();
        let (values, len) = vm.frames.get(self.frame)
            .and_then(|_| vm.current_capture_slots(self.frame))
            .and_then(|(slots, root)| {
                if root.is_some() { return None; }
                // SAFETY: the frame's current memo owns these slots through this
                // collection epoch. Only dense, non-projected storage is admitted.
                unsafe { &*slots }.native_dense_view()
            })
            .unwrap_or((std::ptr::null(), 0));
        // The stores bit holds only while the slots are the ones it was admitted for.
        let stores = quench_bjit::shared_words::capture_stores(held) != 0 && values.addr() as u64 == quench_bjit::shared_words::capture_values(held);
        self.set_captures_word(entry_cell::capture_word(values, len, stores));
    }

    /// Binds the frame's capture slots once per activation. Only a lane entry makes the slot
    /// memo, so an AOT activation walks to its environment here (`Vm::cached_direct_capture`
    /// keeps the walk) and views the slots; later refreshes keep the view while the memo is
    /// current, and a collection that retires it leaves reads to the per-PC fallback.
    #[cfg(feature = "native-execution")]
    pub(super) fn bind_captures(&mut self, vm: &mut Vm) {
        vm.cached_direct_capture(self.frame, 0, 0);
        self.refresh_capture_view(vm);
    }
}
