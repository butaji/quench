//! The lane stack: its entry, storage and word layouts.

use super::*;

pub(crate) const PLAIN_DEPTH_OFFSET: usize = std::mem::offset_of!(PlainFrames, depth);

pub(crate) const PLAIN_REGISTERS_OFFSET: usize = std::mem::offset_of!(PlainFrames, registers);

const _: () = {
    use quench_runtime::staged::frame;
    assert!(
        PLAIN_DEPTH_OFFSET == frame::PLAIN_DEPTH_AT
            && PLAIN_REGISTERS_OFFSET == frame::PLAIN_REGISTERS_AT
    );
    assert!(std::mem::offset_of!(PlainFrames, program) == frame::PLAIN_PROGRAM_AT);
};

/// The words of a lane run's direct calls that change per entry (`Vm::stack_entry_in_lane`): the end of
/// the frames the run may nest above the activations' top, and the end of the values' capacity, which
/// a reallocation of the values moves (`LaneStack::reserve_values`) during a run.
#[derive(Clone, Copy)]
pub(crate) struct LaneStackEntry {
    pub(crate) frames_end: usize,
    pub(crate) values_end: usize,
}

/// The addresses a lane run's direct calls push through (`Vm::stack_storage_in_lane`), bound once per run
/// (`BodyRunContext::bind_run`). Each names a field of the `LaneStack` the `Vm` owns, or a table mapped
/// once for the stack, so none moves while the run's `LaneStack` stands: a reallocation changes the
/// values' or the records' buffer, never their top words.
#[derive(Clone, Copy)]
pub(crate) struct LaneStackStorage {
    pub(crate) values_top: usize,
    pub(crate) activations_top: usize,
    /// The plain frames' words (`PlainFrames`), and the cells of the native header bound, the frames
    /// below the plain headers, and the body top (`LaneStack::plain_depth_limit` and the rest). Their
    /// values change per entry; these addresses do not.
    pub(crate) plain_depth: usize,
    pub(crate) plain_depth_limit: usize,
    pub(crate) activation_count: usize,
    pub(crate) body_table: usize,
    pub(crate) body_top: usize,
    pub(crate) native_table: usize,
}

/// The words a lane run's direct calls push onto, bound together (`Vm::stack_words_in_lane`).
#[derive(Clone, Copy)]
pub(crate) struct LaneStackWords {
    pub(crate) entry: LaneStackEntry,
    pub(crate) storage: LaneStackStorage,
}

#[quench_macros::ext(LaneStackOps1)]
impl LaneStack {
    /// The activation records, every frame among them (call protocol v2 stage C,
    /// `/mnt/project-files/calls-frames/call-protocol-v2.md`).
    #[inline(always)]
    pub(crate) fn activations(&self) -> &LaneActivations {
        if self.has_plain_frames() {
            self.spill_plain();
        }
        // SAFETY: only `spill_plain` writes through a shared reference, and never while a
        // reference it returned lives: plain activations are pushed through `&mut self` only.
        unsafe { &*self.activation_records.get() }
    }
    /// `activations` for writing.
    #[inline(always)]
    pub(crate) fn activations_mut(&mut self) -> &mut LaneActivations {
        if self.has_plain_frames() {
            self.spill_plain();
        }
        // The records may change, or the values move (`reserve_values`): the proved calls'
        // bound (`PlainFrames::bound`) names neither any more.
        self.plain.bound.set(0);
        self.activation_records.get_mut()
    }

    /// Whether any frame is a plain header, innermost or sealed below a record.
    #[inline(always)]
    pub(crate) fn has_plain_frames(&self) -> bool {
        self.plain.depth.get() != 0 || self.sealed.get() != 0
    }

    /// The innermost activation's function, read from its header where it is plain, so the
    /// read makes no record.
    #[inline(always)]
    pub(crate) fn innermost_function(&self) -> Option<u32> {
        if self.plain.depth.get() != 0 {
            return Some(Registers(self.plain.registers.get()).plain_callee().0);
        }
        // SAFETY: no plain activation remains, so the records are every activation.
        unsafe { &*self.activation_records.get() }
            .last()
            .map(|activation| activation.function())
    }

    /// The address of the plain activations' words (`PlainFrames`).
    #[inline(always)]
    pub(crate) fn plain_frames_word(&self) -> usize {
        self.frames_changed();
        (&raw const self.plain).expose_provenance()
    }

    /// Records that Rust changed the frames: the emitted native push's bound is void until the next
    /// binding (`Vm::stack_words_in_lane`), so emitted calls take the helper row meanwhile.
    #[inline(always)]
    pub(crate) fn frames_changed(&self) {
        self.plain_depth_limit.set(0);
    }

    /// Make every frame a record, outermost first, as their pushes would have: the plain
    /// headers, innermost and sealed alike, each the record the frame view reads it as
    /// (`lane_frames::plain_frame`, `ActivationView::record`), side record included. Only emitted code's entry
    /// (`Vm::stack_words_in_lane`, step F5) and a deferred native's callback (whose trampoline
    /// header must be the only one) still need it: every other reader walks the frames where
    /// they are (one-frame-one-call.md F4 (3)).
    #[cold]
    #[inline(never)]
    fn spill_plain(&self) {
        // The records change: the proved calls' bound no longer holds.
        self.plain.bound.set(0);
        // Innermost first, the frames above the records floor alone (`frames_to_spill`); each
        // record keeps its side record where its completion carries a payload (`record_sided`),
        // which a header's carries exactly then.
        // Filled in place and read by reference: a spill moves a few frames, and a frame view is
        // large, so neither a returned nor a consumed vector is copied whole.
        let mut frames = frame_walk::SpilledFrames::new();
        let (floor, sides_below) = self.frames_to_spill(&mut frames);
        // SAFETY: the walk above ended; no reference into the records or side records lives.
        let (records, sides) =
            unsafe { (&mut *self.activation_records.get(), &mut *self.sides.get()) };
        debug_assert!(
            floor + frames.len() <= records.capacity(),
            "the activation limit counts plain activations"
        );
        sides.truncate(sides_below);
        // SAFETY: records hold no drop glue; the activation limit keeps every frame within the
        // capacity, so each push has its slot.
        unsafe { records.set_len(floor) };
        for frame in frames.iter().rev() {
            let activation = frame.record();
            if Self::record_sided(&activation) {
                sides.push(Self::record_side(&activation, frame.payload()));
            }
            // SAFETY: as above.
            unsafe { records.push_unchecked(activation) };
        }
        self.frames_changed();
        self.plain.depth.set(0);
        // SAFETY: as above; `spill_plain` alone writes the seals through a shared reference.
        unsafe { self.clear_segments() };
    }

    /// Set `PlainFrames::bound` for plain activations pushed over the records from `floor`, the
    /// address the first one's window starts at (the values' top before its fill): `min(values
    /// end, floor + (limit - records - 1) * CONTEXT words)`, or 0 where the limit admits none.
    /// Only at plain depth 0, where `floor` is below every plain window to come; above it the
    /// bound is cleared, so the exact test decides until the depth is 0 again.
    #[inline(always)]
    fn refresh_plain_bound(&self, floor: usize) {
        let records = self.frames_below_plain();
        let allowed = self.activation_limit.get().saturating_sub(records);
        let bound = if allowed == 0 || self.plain.depth.get() != 0 {
            0
        } else {
            let word = std::mem::size_of::<Value>();
            let end = self
                .values
                .top()
                .addr()
                .wrapping_add(self.values.room() * word);
            floor
                .saturating_add((allowed - 1).saturating_mul(lane_values::CONTEXT * word))
                .min(end)
        };
        self.plain.bound.set(bound);
    }

    /// Whether a proved plain call (`plain_call_activation`) may push one more plain activation
    /// over `depth`, the plain depth it loaded, with `room` values for its window: the activation
    /// limit (`activation_count() < activation_limit`) and the values' room
    /// (`activation_room_in_lane`), the same answer. Both are one compare of the window's end
    /// against `PlainFrames::bound`, which never admits past either; where it refuses, the
    /// exact test decides (`plain_room_exact`). It makes no call on the fast path.
    #[inline(always)]
    fn plain_room(&self, depth: usize, room: u16) -> bool {
        let end = self
            .values
            .top()
            .addr()
            .wrapping_add(usize::from(room) * std::mem::size_of::<Value>());
        end <= self.plain.bound.get() || self.plain_room_exact(depth, room)
    }

    /// `plain_room` past its one compare: the records' count against the limit and the values'
    /// room, exactly as `activation_room_in_lane` tests them, so a recursion's `RangeError` comes at
    /// the same depth. At depth 0 it refreshes the bound for the pushes above.
    #[cold]
    #[inline(never)]
    fn plain_room_exact(&self, depth: usize, room: u16) -> bool {
        let records = self.frames_below_plain();
        if depth == 0 {
            self.refresh_plain_bound(self.values.top().addr());
        }
        records + depth < self.activation_limit.get()
            && quench_runtime::staged::call::concrete_fits(
                self.values.room() as u64,
                u64::from(room),
            )
    }

    /// The side-record flags of `activation` pushed as a header (one-frame-one-call.md F4,
    /// `lane_frames::Side::flags_of`): any script activation of the lane's own windows with an
    /// empty native prefix that promotes no record. `None` for every other (a native frame's,
    /// Wasm, a window over a heap register file), which stays a record.
    #[inline(always)]
    fn header_flags(activation: &Activation, window: *mut Value) -> Option<u64> {
        let ActivationKind::Script(script) = activation.kind() else {
            return None;
        };
        if script.record.is_null()
            && activation.callee.is_null()
            && activation.body == 0
            && activation.this == 0
            && window.addr() & lane_values::HEAP_WINDOW == 0
        {
            Some(lane_frames::Side::flags_of(script))
        } else {
            None
        }
    }

    /// Push a native's callback of `header` over the window at `window` as a plain activation
    /// whose header names the return trampoline (`CallbackTrampoline`): the trampoline's words
    /// take the callback's own call record and caller registers, which its return and a spill
    /// read. Every native callback is pushed over no plain activation (its native observed the
    /// records, `Vm::native_callback_in_lane`), so its header is the outermost plain one and the
    /// trampoline's words are its alone.
    ///
    /// # Safety
    /// The caller admitted the activation (`concrete_admit_callback`), whose window starts at
    /// `window`, the values' top.
    #[inline(always)]
    unsafe fn push_callback_header(&mut self, header: &CallbackHeader, window: *mut Value) {
        debug_assert_eq!(
            self.plain.depth.get(),
            0,
            "a native's callback runs over records alone"
        );
        self.callback_return.call.set(header.call);
        self.callback_return
            .caller_registers
            .set(header.caller_registers);
        // At depth 0, which the push need not load.
        unsafe { self.push_plain_header(header, window, 0) };
    }

    /// Push an in-lane array step's callback of `header` over the window at `window` as a plain
    /// activation (`array_steps::push_array_step_in_lane`): its header names the array steps'
    /// trampoline record (`CallbackTrampoline::step_call`) and, as its caller base word, its
    /// step's index; the step's entry holds its own call record, caller registers and base. A
    /// step nests over plain activations, so unlike `push_callback_header` it may push at any
    /// depth and writes no trampoline word.
    ///
    /// # Safety
    /// The caller admitted the activation (`admits_callback`), whose window starts at
    /// `window`, the values' top, and pushed its step's entry.
    #[inline(always)]
    unsafe fn push_step_header(&mut self, header: &CallbackHeader, window: *mut Value) {
        let depth = self.plain.depth.get();
        unsafe { self.push_plain_header(header, window, depth) };
    }

    /// The plain push both callback headers make (`push_callback_header`, `push_step_header`) at
    /// `depth`. A first plain activation over the records names their count to the proved calls
    /// above it (`plain_room`), from its window up; above one, the bound already counts this
    /// window, which starts at the values' top and takes at least `CONTEXT` words.
    ///
    /// # Safety
    /// As `push_step_header`; `depth` is the plain stack's depth.
    #[inline(always)]
    unsafe fn push_plain_header(
        &mut self,
        header: &CallbackHeader,
        window: *mut Value,
        depth: usize,
    ) {
        if depth == 0 {
            self.refresh_plain_bound(window.addr());
        }
        quench_runtime::staged::protocol::push_plain_at(
            &mut quench_runtime::staged::Concrete::new(std::ptr::null()),
            self.plain_frames_word() as u64,
            window.expose_provenance() as u64,
            header.plain,
            header.program,
            depth as u64,
        );
    }
}
