//! Bookkeeping a lane body runs with: field reads and leaves, nested lane runs, window adoption, direct-call rearming and region base refresh.

use super::*;
use super::lane_body_run::{EntryCall, EntryPath, EntrySite};

/// The caller's lane frame, saved by a nested entry (`enter_nested_entry`) and handed back by `leave_nested_entry`.
struct NestedEntry {
    frame: *mut BodyRunContext,
    saved: LaneEntry,
    admits_frames: bool,
    /// Valid while the field cache table has not moved since the entry (`Validity::until_field_table_moves`).
    table: std::rc::Rc<quench_runtime::code_dependencies::Validity>,
    binding: ContextBinding,
}

#[quench_macros::ext(CompiledVm3)]
impl Vm {

    /// Counts a run of a lane body that left at the instruction `pc` of `function`, on each
    /// field site it has: the leave path's one write of a site's instability.
    pub fn note_field_leave(&mut self, program: &ResidualProgram, function: u32, pc: usize) {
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

    /// Runs a lane body entered as `kind` at `site` by `call`; the PC the lane continues at, or that it returned.
    /// A nested entry (`EntryPath::Nested`) keeps the entry words of the body running around it, which it hands back.
    /// A native `Return` leaves at its own record, whose register already holds the result.
    pub fn run_lane_method(&mut self, kind: EntryPath, site: EntrySite<'_>, call: EntryCall) -> LaneExit {
        let nested = kind.rules().nests.then(|| self.enter_nested_entry());
        let (context, word) = (site.lane_context, site.method.invalidation.address());
        let outer = set_running_invalidation(context, word);
        let exit = self.run_lane_body(&BodyRun::enter(kind, site, call));
        set_running_invalidation(context, outer);
        if let Some(nested) = nested {
            // SAFETY: as `enter_nested_entry`.
            unsafe { self.leave_nested_entry(nested) };
        }
        exit
    }

    /// Points the lane frame's field cache entries at the table's current mapping, where the
    /// frame is this VM's: its payload word is what generated code reads, and it was bound
    /// before the table moved (`Vm::field_caches_moved`).
    pub fn rebind_lane_field_entries(&self) {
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

    /// Saves the caller's lane frame for a nested entry: the entry words it entered with, its frame admission,
    /// the field cache table's validity, and the context binding. A reentrant entry lends the TLS context, so the
    /// outer landing and its binding are kept first.
    fn enter_nested_entry(&self) -> NestedEntry {
        let frame = frame_in_lane();
        // SAFETY: as `run_lane_method`; the caller's entry made the frame.
        let (saved, admits_frames) =
            unsafe { (LaneEntry::of(&(*frame).dispatch), (*frame).admits_frames) };
        let table = quench_runtime::code_dependencies::Validity::until_field_table_moves();
        // SAFETY: as above.
        let binding = unsafe { context_binding(&(*frame).context) };
        NestedEntry {
            frame,
            saved,
            admits_frames,
            table,
            binding,
        }
    }

    /// Hands the lane frame back to the caller of a nested entry (`enter_nested_entry`): the entry words it found,
    /// its frame admission, the field cache entries if the table moved since the entry, and the context binding.
    ///
    /// # Safety
    /// `nested.frame` is the running frame (`frame_in_lane`), which no reference outlives.
    unsafe fn leave_nested_entry(&self, nested: NestedEntry) {
        let NestedEntry {
            frame,
            saved,
            admits_frames,
            table,
            binding,
        } = nested;
        // SAFETY: as the caller's.
        unsafe {
            let saved = entry_words_to_restore(saved, &(*frame).dispatch);
            saved.install(&mut (*frame).dispatch);
            (*frame).admits_frames = admits_frames;
            if !table.is_valid() {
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
    pub unsafe fn adopt_window_in_lane(registers: *const Value, from: usize, width: usize) {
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
    pub fn rearm_direct_calls(&mut self) {
        let lane = frame_in_lane();
        // SAFETY: as below.
        if !unsafe { (*lane).admits_frames } || self.lane_stack.headers.plain_depth_limit.get() != 0 {
            return;
        }
        let entry = crate::compiled::lane_interface::stack_entry_in_lane(self, SHADOW_FRAMES);
        // SAFETY: the frame lives for the thread; the running body's helper is the payload's only user.
        unsafe { entry.bind(&mut (*lane).dispatch) };
    }

    pub fn refresh_body_bases(&mut self) {
        let lane = frame_in_lane();
        // SAFETY: the frame lives for the thread; the running body's helper is the payload's only user.
        unsafe { (*lane).dispatch.refresh_object_bases(self) };
    }

    /// Updates the running body's and loop region's `environment_storage` after an in-place step
    /// promotes an environment window's slots.
    pub fn sync_environment_storage(
        &mut self,
        registers: *mut Value,
        region_payload: usize,
        storage: u64,
    ) {
        LANE_FRAME.with(|frame| {
            // SAFETY: the thread-local lane frame outlives the lane run; only this helper touches its payload here.
            if let Some(frame) = unsafe { &mut *frame.get() }.as_mut()
                && frame.dispatch.native_registers == registers
            {
                frame.dispatch.environment_storage = storage;
            }
        });
        // SAFETY: a region's payload lives for its run, which the helper that calls this is made from.
        if region_payload != 0
            && let Some(payload) = unsafe { (region_payload as *mut JsStepDispatch).as_mut() }
            && payload.native_registers == registers
        {
            payload.environment_storage = storage;
        }
    }

    /// Publishes `receiver`, a `this` the running body's frame has just bound (`InitializeThis`), in the
    /// window's header the body's rows read: the frame's own and the header's are written by the one step.
    pub fn publish_body_receiver(&self, receiver: Value) {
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
    /// (`region_lend::bind_stacks`, `entries` as the region was entered with).
    ///
    /// The stacks are rebound only where no plain frame stands above the region: the region's entry spilled
    /// every one below it (`region_lend::lend`), so a plain frame here is a direct call's still running (a
    /// stencil call row's push, whose pop restores the plain depth, window and body top it found). Binding
    /// spills it into a record that pop never removes: each such call that allocated left one record more,
    /// until the walk over them outgrew the activation limit (ai-astar under `--b-jit`).
    pub fn refresh_region_bases(&mut self, payload: usize, entries: region_lend::CalleeEntries) {
        // SAFETY: a region's payload lives for its run, which the helper that calls this is made from.
        if let Some(payload) = unsafe { (payload as *mut JsStepDispatch).as_mut() } {
            payload.refresh_object_bases(self);
            region_lend::bind_stacks(self, payload, entries);
        }
    }

    /// Hands `write` each of the `count` registers an inlined callee its lane body left
    /// inside held, as the body wrote them to the scratch window (`BodyRunContext::scratch`).
    pub fn scratch_in_lane(start: usize, count: usize, mut write: impl FnMut(u16, Value)) {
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
    std::ptr::NonNull<std::sync::atomic::AtomicBool>,
    *mut (),
    usize,
    usize,
    *const quench_runtime::ExecutionInterrupt,
);

/// The context words of `context` a nested entry lends its caller's frame (`run_lane_method`).
/// Sets the running body's invalidation word of the lane context `context` (`LaneContext::running_invalidation`),
/// returning the word it held: a body's entry sets its own and restores the caller's on return.
fn set_running_invalidation(context: *mut (), word: usize) -> usize {
    let context = context.cast::<quench_runtime::vm::engine_types::LaneContext>();
    // SAFETY: a body runs in the lane context its entry names, which outlives the run.
    unsafe { std::mem::replace(&mut (*context).running_invalidation, word) }
}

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
