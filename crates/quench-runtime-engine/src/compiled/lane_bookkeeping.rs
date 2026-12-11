//! Bookkeeping a lane body runs with: field reads and leaves, nested lane runs, window adoption, direct-call rearming and region base refresh.

use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;

/// The caller's lane frame, saved by a nested entry (`enter_nested_entry`) and handed back by `leave_nested_entry`.
struct NestedEntry {
    frame: *mut BodyRunContext,
    saved: LaneEntry,
    admits_frames: bool,
    moved_from: u64,
    binding: ContextBinding,
}

#[quench_macros::ext(CompiledVm3)]
impl Vm {
    /// The value a global read of `atom` through cache `site` takes as the lane's own read
    /// does (`dispatch_fast::global_name_refresh_miss`): its global lexical binding's, else
    /// the global object's own data property or cached field; none for a binding in its TDZ or a miss.
    pub(crate) fn global_read_in_lane(
        &mut self,
        code: &ResidualProgram,
        atom: Atom,
        site: u16,
    ) -> Option<Value> {
        match self.global_name_read(code, atom, site) {
            quench_runtime::vm::field_cache::GlobalNameRead::Value(value, _) => Some(value),
            quench_runtime::vm::field_cache::GlobalNameRead::Uninitialized
            | quench_runtime::vm::field_cache::GlobalNameRead::Miss => None,
        }
    }

    /// The field cache sites `unit` reads or writes, each with the exact shapes and slots its
    /// entries prove now: a read's own or prototype-held (`Vm::native_field_read_descriptors`),
    /// a store's own (`Vm::native_field_load_descriptors`); a nested lookup names one site
    /// per read of its chain, and its sink's store.
    /// The field cache sites `instruction` reads (`true`) or stores through (`false`).
    /// Counts a run of a lane body that left at the instruction `pc` of `function`, on each
    /// field site it has: the leave path's one write of a site's instability.
    pub(crate) fn note_field_leave(&mut self, program: &ResidualProgram, function: u32, pc: usize) {
        let Some(instruction) = program
            .function_get(function as usize)
            .and_then(|body| body.instructions().nth(pc))
        else {
            return;
        };
        for (site, _) in Self::instruction_field_sites(program, &instruction) {
            self.record_field_leave(self.field_cache_index(site));
        }
    }

    fn instruction_field_sites(
        program: &ResidualProgram,
        instruction: &WideInstruction,
    ) -> quench_runtime::staged::FieldCacheSites {
        quench_runtime::staged::Operation::<u64, ()>::field_cache_sites(
            *instruction,
            &program.field_sites,
        )
    }

    /// The proved shapes and slots of `unit`'s field sites, but those of the instructions at
    /// `generic`, where a previous body left on its runs: their proofs did not hold for the
    /// values they met (a function's own field, read through a plain object's proof), so
    /// they take the VM's cached read, which answers them (`lane_region::field_probe`).
    /// `view` is the lane view of `function`, whose own instructions' records hold the own-field
    /// hints (`LaneView::own_field_hint`); each own read's hint becomes its loads' `formed` layout
    /// id, which a load names only where it is the load's shape (`lane_region::field_plans`). An
    /// inlined instruction's record belongs to another body's view, so it takes no hint.
    fn unit_fields_in_lane(
        &self,
        program: &ResidualProgram,
        unit: &lane_unit::Unit,
        generic: &[usize],
        view: Option<&crate::dispatch_fast::LaneView>,
    ) -> Vec<Option<Vec<NativeFieldLoad>>> {
        let generic = Self::generic_field_sites(program, unit, generic);
        let functions = self.heap_reads().function_shapes();
        // Base regions read the live cache, whose entries name no form (`loop_tier::native_field_loads`).
        let view = view.filter(|_| false);
        let sites = unit
            .instructions
            .iter()
            .enumerate()
            .flat_map(|(pc, instruction)| {
                Self::instruction_field_sites(program, instruction)
                    .into_iter()
                    .map(move |(site, read)| (pc, site, read))
            })
            .filter(|(_, site, _)| !generic.contains(site))
            .map(|(pc, site, read)| {
                (
                    site,
                    self.site_field_loads(unit, pc, site, read, view, &functions),
                )
            })
            .filter(|(site, shapes)| self.site_speculates(*site, shapes))
            .map(|(site, shapes)| (usize::from(site), shapes));
        region_facts::flat_table(sites)
    }

    /// The field sites the instructions at `generic` read or store through, which a previous body's
    /// runs left to the cached reads.
    fn generic_field_sites(
        program: &ResidualProgram,
        unit: &lane_unit::Unit,
        generic: &[usize],
    ) -> Vec<u16> {
        generic
            .iter()
            .flat_map(|pc| Self::instruction_field_sites(program, &unit.instructions[*pc]))
            .map(|(site, _)| site)
            .collect()
    }

    /// The loads of field site `site`, read (`read`) or stored through by the instruction at `pc`: each
    /// names whether its receiver shape is a function's (`functions`) and the own-field hint of the
    /// instruction's record in the lane `view` (`formed`).
    fn site_field_loads(
        &self,
        unit: &lane_unit::Unit,
        pc: usize,
        site: u16,
        read: bool,
        view: Option<&crate::dispatch_fast::LaneView>,
        functions: &quench_runtime::bitset::BitSet,
    ) -> Vec<NativeFieldLoad> {
        let formed = match (read, view, unit.origins.get(pc)) {
            (true, Some(view), Some(lane_unit::Origin::Caller(caller))) => {
                view.own_field_hint(*caller as usize)
            }
            _ => None,
        };
        let loads = if read {
            self.native_field_read_descriptors(site)
        } else {
            self.native_field_load_descriptors(site)
        };
        loads
            .into_iter()
            .map(|load| NativeFieldLoad {
                function_shape: functions.contains(load.shape as usize),
                formed,
                ..load
            })
            .collect()
    }

    /// Whether field site `site` speculates on its `shapes` loads, by its evidence (`site_posterior`).
    fn site_speculates(&self, site: u16, shapes: &[NativeFieldLoad]) -> bool {
        !shapes.is_empty()
            && site_posterior::SiteEvidence::of(
                self.programs.tiers(),
                self.field_site_leaves(self.field_cache_index(site)),
                shapes.len(),
            )
            .speculates()
    }

    /// Run a lane body on an activation's `registers`; the PC the lane continues at. A
    /// native `Return` leaves at its own record, whose register already holds the result.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn run_lane_method(
        &mut self,
        method: &LaneMethod,
        direct_calls: bool,
        program: ProgramId,
        residual: &ResidualProgram,
        registers: *mut Value,
        receiver: Value,
        captures: *const usize,
        lane_context: *mut (),
    ) -> LaneExit {
        self.run_lane_body(&BodyRun {
            method,
            direct_calls,
            program,
            residual,
            registers,
            receiver,
            captures,
            lane_context,
            pending: NO_PENDING_ACTIVATIONS,
            bases_stand: false,
            locals: None,
        })
    }

    /// Points the lane frame's field cache entries at the table's current mapping, where the
    /// frame is this VM's: its payload word is what generated code reads, and it was bound
    /// before the table moved (`Vm::field_caches_moved`).
    pub(crate) fn rebind_lane_field_entries(&self) {
        // SAFETY: the frame is reached only through this pointer, on its thread; the table
        // moves in the VM's own code, never inside a payload access.
        let frame = unsafe { &mut *LANE_FRAME.with(std::cell::UnsafeCell::get) };
        if let Some(frame) = frame
            .as_mut()
            .filter(|frame| frame.dispatch.vm == std::ptr::from_ref(self).addr())
        {
            frame.dispatch.field_entries = self
                .program_field_entries(frame.dispatch.program_id)
                .unwrap_or(0);
        }
    }

    /// `run_lane_method` from inside a running body (`dispatch_fast::body_call_helper`): the
    /// caller's body continues with the per-entry words it entered with. Its callee runs in
    /// the same program (`crosses_in_lane`) and allocates nothing, so the program's bases stand.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn run_nested_lane_method(
        &mut self,
        method: &LaneMethod,
        program: ProgramId,
        residual: &ResidualProgram,
        registers: *mut Value,
        receiver: Value,
        captures: *const usize,
        lane_context: *mut (),
    ) -> LaneExit {
        let nested = self.enter_nested_entry();
        // The callee runs in the caller's program, whose bases its helper left standing (`bases_stand`).
        let exit = self.run_lane_body(&BodyRun {
            method,
            direct_calls: true,
            program,
            residual,
            registers,
            receiver,
            captures,
            lane_context,
            // An entry from outside any body (`saved.residual == 0`) checks them as any entry does.
            pending: NO_PENDING_ACTIVATIONS,
            bases_stand: nested.saved.residual != 0,
            locals: None,
        });
        // SAFETY: as `enter_nested_entry`.
        unsafe { self.leave_nested_entry(nested) };
        exit
    }

    /// Saves the caller's lane frame for a nested entry: the entry words it entered with, its frame admission,
    /// the field cache table's epoch, and the context binding. A reentrant entry lends the TLS context, so the
    /// outer landing and its binding are kept first.
    fn enter_nested_entry(&self) -> NestedEntry {
        let frame = frame_in_lane();
        // SAFETY: as `run_lane_method`; the caller's entry made the frame.
        let (saved, admits_frames) =
            unsafe { (LaneEntry::of(&(*frame).dispatch), (*frame).admits_frames) };
        let moved_from = self.cache_epochs.field_entries;
        // SAFETY: as above.
        let binding = unsafe { context_binding(&(*frame).context) };
        NestedEntry {
            frame,
            saved,
            admits_frames,
            moved_from,
            binding,
        }
    }

    /// Hands the lane frame back to the caller of a nested entry (`enter_nested_entry`): the entry words it found,
    /// its frame admission, the field cache entries if the table moved since `moved_from`, and the context binding.
    ///
    /// # Safety
    /// `nested.frame` is the running frame (`frame_in_lane`), which no reference outlives.
    unsafe fn leave_nested_entry(&self, nested: NestedEntry) {
        let NestedEntry {
            frame,
            saved,
            admits_frames,
            moved_from,
            binding,
        } = nested;
        // SAFETY: as the caller's.
        unsafe {
            let saved = entry_words_to_restore(saved, &(*frame).dispatch);
            saved.install(&mut (*frame).dispatch);
            (*frame).admits_frames = admits_frames;
            if self.cache_epochs.field_entries != moved_from {
                self.rebind_lane_field_entries();
            }
            restore_context_binding(&mut (*frame).context, binding);
        }
    }

    /// Copies the registers that follow the first `from` of the activation at `registers`, where a
    /// stitched body kept its inlined callees' (`LaneMethod::framed`), into the scratch window a
    /// leave inside one reads (`scratch_in_lane`), before the activations it makes overwrite them.
    ///
    /// # Safety
    ///
    /// `registers` must address the activation's live registers, with `from + width` of them in place.
    pub(crate) unsafe fn adopt_window_in_lane(registers: *const Value, from: usize, width: usize) {
        let frame = frame_in_lane();
        // SAFETY: as `stack_words_in_lane`; the body's admission proved the room past the
        // activation's registers (`LaneRecoverySpace`), and no lane body runs while the lane reads it.
        unsafe {
            for (at, slot) in (*frame).scratch.iter_mut().take(width).enumerate() {
                *slot = registers.add(from + at).read();
            }
        }
    }

    /// Reloads the heap bases a running body's rows read through the payload
    /// (`JsStepDispatch::refresh_object_bases`): a helper that allocated or ran guest code may
    /// have moved the record tables or the barrier's mark blocks. Every call, construct and step
    /// helper ends with it, so a row after one reads current bases and checks none.
    /// Binds the running body's direct-call stack words again (`stack_entry_in_lane`) after a helper's call that
    /// completed: the call's frames pushed and popped through the general loop (`LaneStack::frames_changed`), which
    /// zeroed the plain depth limit, and without a new binding every later direct call of the run would refuse to
    /// the helper row too. Only for a run whose body names direct calls (`admits_frames`), whether or not it entered
    /// as a leaf: the helper's call materialized the leaf (`materialize_running_leaf_in_lane`).
    pub(crate) fn rearm_direct_calls(&mut self) {
        let lane = frame_in_lane();
        // SAFETY: as below.
        if !unsafe { (*lane).admits_frames } || self.lane_stack.plain_depth_limit.get() != 0 {
            return;
        }
        let entry = self.stack_entry_in_lane(SHADOW_FRAMES);
        // SAFETY: the frame lives for the thread; the running body's helper is the payload's only user.
        unsafe { entry.bind(&mut (*lane).dispatch) };
    }

    pub(crate) fn refresh_body_bases(&mut self) {
        let lane = frame_in_lane();
        // SAFETY: the frame lives for the thread; the running body's helper is the payload's only user.
        unsafe { (*lane).dispatch.refresh_object_bases(self) };
    }

    /// Publishes `receiver`, a `this` the running body's frame has just bound (`InitializeThis`), in the
    /// window's header the body's rows read: the frame's own and the header's are written by the one step.
    pub(crate) fn publish_body_receiver(&self, receiver: Value) {
        let frame = frame_in_lane();
        // SAFETY: as `refresh_body_bases`; the running body's window is the dispatch's registers.
        unsafe {
            set_frame_word(
                (*frame).dispatch.native_registers,
                CONTEXT_THIS,
                receiver.to_bits(),
            )
        }
    }

    /// Reloads the heap bases of the payload of the native loop region the lane entered, whose address the
    /// lane context holds (`dispatch_fast::region_payload_in_lane`; zero where none runs), as
    /// `refresh_body_bases` does the body frame's, and the lane stack's room the call may have moved
    /// (`region_lend::bind_stacks`, `direct_calls` as the region was entered with).
    ///
    /// The stacks are rebound only where no plain frame stands above the region: the region's entry spilled
    /// every one below it (`region_lend::lend`), so a plain frame here is a direct call's still running (a
    /// stencil call row's push, whose pop restores the plain depth, window and body top it found). Binding
    /// spills it into a record that pop never removes: each such call that allocated left one record more,
    /// until the walk over them outgrew the activation limit (ai-astar under `--b-jit`).
    pub(crate) fn refresh_region_bases(&mut self, payload: usize, direct_calls: bool) {
        // SAFETY: a region's payload lives for its run, which the helper that calls this is made from.
        if let Some(payload) = unsafe { (payload as *mut JsStepDispatch).as_mut() } {
            payload.refresh_object_bases(self);
            region_lend::bind_stacks(self, payload, direct_calls);
        }
    }

    /// Hands `write` each of the `count` registers an inlined callee its lane body left
    /// inside held, as the body wrote them to the scratch window (`BodyRunContext::scratch`).
    pub(crate) fn scratch_in_lane(start: usize, count: usize, mut write: impl FnMut(u16, Value)) {
        LANE_FRAME.with(|frame| {
            // SAFETY: as in `run_lane_method`; no lane body runs while the lane reads it.
            let Some(frame) = (unsafe { &*frame.get() }).as_ref() else {
                return;
            };
            for (register, value) in frame.scratch[start..start + count].iter().enumerate() {
                write(register as u16, *value);
            }
        });
    }
}

/// The context words a nested lane entry rebinds: the stack limit, the entry stack, the interrupt
/// flag and its owner, the adapter payload and the poll page.
type ContextBinding = (
    usize,
    usize,
    *const std::sync::atomic::AtomicBool,
    *mut (),
    usize,
    usize,
    *const quench_runtime::ExecutionInterrupt,
);

/// The context words of `context` a nested entry lends its caller's frame (`run_nested_lane_method`).
fn context_binding(context: &CallContext) -> ContextBinding {
    (
        context.stack_limit,
        context.entry_stack,
        context.interrupt,
        context.adapter_payload,
        context.poll_start,
        context.poll_end,
        context.interrupt_owner,
    )
}

/// Writes the words `binding` saved back into `context`.
fn restore_context_binding(context: &mut CallContext, binding: ContextBinding) {
    (
        context.stack_limit,
        context.entry_stack,
        context.interrupt,
        context.adapter_payload,
        context.poll_start,
        context.poll_end,
        context.interrupt_owner,
    ) = binding;
}

/// The entry words a nested entry hands its frame back. An entry from outside any body (the
/// interpreter's call) found the run's words unbound: they stay bound to the run it made
/// (`BodyRunContext::bind_run`), and the per-entry words go back.
fn entry_words_to_restore(saved: LaneEntry, dispatch: &JsStepDispatch) -> LaneEntry {
    if saved.residual == 0 && saved.field_entries == 0 {
        saved.keeping_run_of(dispatch)
    } else {
        saved
    }
}
