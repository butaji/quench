//! Walking the lane stack: frames, generations, roots and the walk over them.

use super::*;

mod walk;
pub use walk::{Walk, Walked};

/// The plain activations (call protocol v2 stage C): each keeps its frame header in the
/// context words below its window (`Registers::write_plain_header`) and pushes no record.
/// They are always the innermost activations; `LaneStack::activations` makes them records
/// before anything reads the records. Emitted code reads these words at fixed offsets.
#[repr(C)]
pub struct PlainFrames {
    /// How many plain activations sit above the innermost record (offset 0).
    pub depth: std::cell::Cell<usize>,
    /// The innermost plain activation's registers (offset 8).
    pub registers: std::cell::Cell<*mut Value>,
    /// The program the innermost plain activation's caller runs (offset 16), which each push
    /// writes. A header without a side record never crosses, so it runs that program too; a
    /// crossing one's side record keeps its own caller program, which its pop writes back
    /// (`lane_frames::pop_plain_frame`; one-frame-one-call.md F4).
    pub program: std::cell::Cell<ProgramId>,
    /// The activation limit and the values' end as one address (offset 24): a proved call
    /// admits one more plain activation where its window's room ends at or below it
    /// (`LaneStack::plain_room`), one compare for both stacks. With `floor` the values' top at
    /// the first plain activation's push over the records and `allowed = activation_limit -
    /// records`, it is `min(values end, floor + (allowed - 1) * CONTEXT words)`, or 0 where
    /// `allowed` is 0 or nothing refreshed it since the records changed. Each plain window
    /// takes at least `CONTEXT` words above `floor` (`fill_window_in_lane`), so
    /// `depth * CONTEXT <= top - floor`, and `top + room <= bound` gives `depth < allowed`:
    /// never past the limit, though it may refuse below it, where the exact test decides
    /// (`plain_room_exact`). Any change of the records or a move of the values clears it
    /// (`activations_mut`, `spill_plain`), as a change of the limit does
    /// (`refresh_activation_limit`, a due collection); a push at depth 0 refreshes it
    /// (`refresh_plain_bound`). See link-proofs.md.
    pub bound: std::cell::Cell<usize>,
}

impl Default for PlainFrames {
    /// A lane with no plain activation: depth 0, the main program, no registers and no bound.
    fn default() -> Self {
        Self {
            depth: std::cell::Cell::new(0),
            registers: std::cell::Cell::new(std::ptr::null_mut()),
            program: std::cell::Cell::new(ProgramId::MAIN),
            bound: std::cell::Cell::new(0),
        }
    }
}

/// A walk from environment `env`, `DELETED` for none, `depth` layers out to the dense slots
/// `slots`. An environment's chain is fixed and its storage stays put while no collection
/// runs, so the walk holds while the running activation's environment is `env`; a re-entry
/// after the general path, which may collect, forgets it.
#[derive(Clone, Copy)]
pub struct OuterWalk {
    pub env: Value,
    pub depth: u16,
    pub slots: *const usize,
}

/// The words of an innermost activation's state that a parked lane keeps: its receiver and its environment.
pub const INNERMOST_STATE_LEN: usize = 2;

impl LaneStack {
    #[inline]
    pub fn forget_noted(&self) {
        self.noted.iter().for_each(|noted| noted.set(None)); // AUDIT(TOD-2538 #48) open work order (do it, then delete this comment; never delete it unfixed): delete the noted/linked memo clearing; link-time slots make the per-collection forget unnecessary.
        self.linked
            .iter()
            .for_each(|linked| linked.set((0, Value::UNDEFINED)));
    }

    /// Sets condition `bit` of the lane's admission. A condition that starts to hold retires every link, which
    /// compares its callee alone; one that stops holding retires nothing, as no target resolves while it holds.
    #[inline(always)]
    pub fn set_condition(&mut self, bit: u64, holds: bool) {
        let starts = holds && self.refused & bit == 0;
        let ends_diagnosed = !holds && bit == Admission::DIAGNOSED && self.refused & bit != 0;
        if starts || ends_diagnosed {
            self.clear_script_targets();
        }
        self.refused = self.refused & !bit | if holds { bit } else { 0 };
        self.admission = Admission(self.admission.0 & !Admission::LANE_BITS | self.refused);
    }

    /// Requickens every read memo's site to its full row and empties the table: the event that
    /// makes every memo stale (a generation change, a condition that refuses cached calls).
    #[inline(never)]
    #[cold]
    pub fn retire_memos(&mut self) {
        crate::vm::engine_calls::retire_read_memos(&mut self.resolved.read_memos);
    }

    /// Requickens every linked call record to its unlinked row and empties the list: the event that
    /// makes every link's facts stale (`clear_script_targets`).
    #[inline(never)]
    #[cold]
    pub fn retire_linked_calls(&mut self) {
        crate::vm::engine_calls::retire_linked_calls(&mut self.resolved.linked_calls);
    }

    /// The frames below the innermost plain headers: the records and the headers they sealed.
    #[inline(always)]
    pub fn frames_below_plain(&self) -> usize {
        // SAFETY: reads the length alone.
        unsafe { (*self.activation_records.get()).len() + self.sealed.get() }
    }

    /// Every activation, outermost first, as `activations().iter()` would yield them once
    /// spilled, without spilling: the walk's frames (`walk_innermost`), reversed. The walk reads
    /// no record a spill could write during it: a reader calls no `activations` while it walks.
    #[inline]
    pub fn frames(&self) -> impl Iterator<Item = ActivationView> + '_ {
        let mut frames: Vec<ActivationView> = self.frames_innermost().collect();
        frames.reverse();
        frames.into_iter()
    }

    /// The values the side records keep alive: the skipped forwarders' callees and environments.
    #[inline]
    pub fn side_roots(&self) -> impl Iterator<Item = Value> + '_ {
        // SAFETY: a root walk changes nothing.
        unsafe { &*self.sides.get() }
            .iter()
            .filter_map(|side| side.payload.forwarder())
            .flat_map(|forwarder| [forwarder.callee, forwarder.env])
    }

    /// Every object a chain holds, which the collector keeps alive.
    #[inline]
    pub fn with_object_roots(&self) -> impl Iterator<Item = Value> + '_ {
        self.with_objects.iter().map(|(_, object)| *object)
    }

    /// The generation of a lane run under `globals`: the current one while they hold, else
    /// a new one, which retires every target resolved before.
    #[inline]
    pub fn enter_generation(&mut self, globals: Value) {
        // The bounds this run's native calls are checked against (`Vm::call_native_activated`).
        self.native_stack = crate::stack::StackLimit::here();
        if self.generation == NO_SCRIPT_GENERATION || self.generation_key != globals {
            self.generation_key = globals;
            self.advance_generation();
        }
    }

    /// The function of the environment window activation at `depth` and where its entries start.
    #[inline]
    pub fn window_at<'a>(
        &self,
        code: &'a ResidualProgram,
        depth: usize,
    ) -> Option<(&'a Function, *mut Value)> {
        let activation = self.frame(depth)?;
        activation.script().filter(|script| script.environment)?;
        let body = code.function_get(activation.function() as usize)?;
        // SAFETY: an environment activation's window holds its entries after its registers.
        Some((body, unsafe {
            activation.window_ptr().add(usize::from(body.registers))
        }))
    }

    /// The values of the windows on the stack's own values: each script activation's registers,
    /// up to the next window's context words (`lane_values::CONTEXT`, which end every span, the
    /// top's included), with its own receiver and environment words, and each Wasm activation's
    /// live registers. The capture word is an address, not a value, and is never traced. A
    /// window of another register file (`HEAP_WINDOW`) belongs to the record that owns it,
    /// which its callee keeps alive.
    pub fn extend_window_roots(&self, programs: &ProgramStore, out: &mut Vec<Value>) {
        let (span, top) = (self.values.span(), self.values.top().addr());
        let mut windows = self
            .frames()
            .enumerate()
            .filter(|(_, activation)| span.contains(&activation.window_word()))
            .peekable();
        while let Some((depth, activation)) = windows.next() {
            let end = windows.peek().map_or(top, |(_, next)| next.window_word());
            let len = end.wrapping_sub(activation.window_word()) / std::mem::size_of::<Value>()
                - lane_values::CONTEXT;
            // SAFETY: the values `base..top` are initialized, and the span lies within them.
            let window = unsafe { std::slice::from_raw_parts(activation.window_ptr(), len) };
            match activation.kind() {
                ActivationKind::Script(_) => {
                    let registers = Registers(activation.window_ptr());
                    extend_this_env_roots(out, registers.this(), registers.env());
                    out.extend_from_slice(window);
                }
                ActivationKind::Wasm { .. } => self.extend_wasm_roots(programs, depth, window, out),
                // An export's activation also holds the instance environment it runs over.
                ActivationKind::WasmEntry { instance, .. } => {
                    out.push(instance);
                    self.extend_wasm_roots(programs, depth, window, out);
                }
                ActivationKind::Native => {}
            }
        }
    }
}

impl LaneStack {
    /// Every frame, innermost first, where it is (`walk_innermost`). A reader calls no
    /// `activations` while it walks.
    #[inline(always)]
    pub fn frames_innermost(&self) -> impl Iterator<Item = ActivationView> + '_ {
        walk::Frames(self.walk_innermost())
    }

    /// The activation `depth` above the outermost, as `activations()[depth]` would read it once
    /// spilled; `None` past the innermost.
    #[inline]
    pub fn frame(&self, depth: usize) -> Option<ActivationView> {
        let above = self.activation_count().checked_sub(depth + 1)?;
        self.frames_innermost().nth(above)
    }

    /// Takes a new generation, which retires every target and memo resolved before
    /// (`enter_generation`, `Vm::enter_with_scope`).
    pub fn advance_generation(&mut self) {
        // Targets are matched by callee alone (`script_call_holds`), so the generation's entries go with it.
        self.clear_script_targets();
        self.generation = self.generation.wrapping_add(1);
        // An in-place native row's admitted callee names a target of the generation retired here.
        self.resolved.native_identities.forget();
        if self.generation == NO_SCRIPT_GENERATION {
            self.generation = NO_SCRIPT_GENERATION + 1;
        }
        self.admission =
            Admission(Admission::new(self.generation, self.admission.program()).0 | self.refused);
    }

    /// The registers of the Wasm activation at `depth` that `window` holds and the function's
    /// liveness keeps at the record it is at: the record its callee resumes at, or, for the
    /// innermost activation or one whose callee is native, the record it last noted
    /// (`note_wasm_pc`). Its registers hold Wasm values the collector reads as it reads a frame's.
    /// A function with no masks has its whole window scanned, so its window is initialized whole.
    pub fn extend_wasm_roots(
        &self,
        programs: &ProgramStore,
        depth: usize,
        window: &[Value],
        out: &mut Vec<Value>,
    ) {
        let Some(activation) = self.frame(depth) else {
            return out.extend_from_slice(window);
        };
        let (program, noted) = match activation.kind() {
            ActivationKind::Wasm { program, pc, .. }
            | ActivationKind::WasmEntry { program, pc, .. } => (program, pc as usize),
            ActivationKind::Native | ActivationKind::Script(_) => {
                return out.extend_from_slice(window);
            }
        };
        let call_pc = self
            .frame(depth + 1)
            .and_then(|above| above.caller_pc())
            .unwrap_or(noted);
        let masks = programs
            .residual(program)
            .and_then(|program| program.register_root_masks(activation.function()));
        let raw = programs.raw_register_masks(program, activation.function());
        match masks {
            Some(masks) => masks.extend_live_except(call_pc, raw.as_deref(), window, out),
            None => out.extend_from_slice(window),
        }
    }
}

impl LaneStack {
    /// Every frame innermost first, where it is (`Walk`). The side records, seals and
    /// records change only through `&mut self` and `spill_plain`, which no walk calls: a reader
    /// calls no `activations` while it walks.
    #[inline(always)]
    pub fn walk_innermost(&self) -> Walk<'_> {
        // SAFETY: the walk's contract above.
        let (records, sides, segments) = unsafe {
            (
                &self.records_unspilled()[..],
                (&*self.sides.get()).as_slice(),
                (&*self.segments.get()).as_slice(),
            )
        };
        Walk {
            stack: self,
            records,
            sides,
            segments,
            left: sides.len(),
            headers: self.plain.depth.get(),
            window: Registers(self.plain.registers.get()),
            program: self.plain.program.get(),
            next_record: records.len(),
            next_segment: segments.len(),
        }
    }
}

impl LaneStack {
    /// The records alone, read without spilling.
    ///
    /// # Safety
    /// No `activations` call (which may spill through a shared reference) happens while the
    /// returned reference lives.
    #[inline(always)]
    pub unsafe fn records_unspilled(&self) -> &LaneActivations {
        // SAFETY: the caller's contract; only `spill_plain` writes through a shared reference.
        unsafe { &*self.activation_records.get() }
    }
}

impl LaneStack {
    /// The frame of the plain activation whose window is `window` (`ActivationView`), read from its
    /// header and `side`, its side record where its header carries one (`header_sided`), and
    /// `program`, the program its caller runs where it carries none: the innermost's is
    /// `PlainFrames::program`, each other's the caller program of the frame above it. No record
    /// is built. A native's callback (`CallbackTrampoline`), always the outermost plain
    /// activation, reads the call record and caller registers its trampoline holds, as
    /// `PreparedShape::of`'s record names them. An in-lane array step's callback
    /// (`steps_return`), whose caller base word is its step's index, reads as the
    /// `Completion::ArrayStep` record pushed before, with the call
    /// record, caller registers and base its step holds. Its caller registers are the next
    /// plain activation's window where one remains below. The one definition the walk, the
    /// innermost's read, the pop and the spill share.
    #[inline(always)]
    pub fn plain_frame(
        &self,
        window: Registers,
        side: Option<Side>,
        program: ProgramId,
    ) -> ActivationView {
        let (call, caller_registers, caller_base, completion) = self.plain_completion(window, side);
        let (packed, callee) = Self::plain_header_words(window);
        let (callee_at, body) = self.native_callee(side);
        ActivationView {
            callee: callee_at,
            this: 0,
            body,
            window: window.0.addr(),
            function: packed as u32,
            call,
            caller_base,
            caller_registers,
            caller_program: side.map_or(program, |side| side.caller_program),
            kind: ActivationKind::Script(Self::plain_script_state(
                callee, packed, completion, side,
            )),
            payload: side.map_or(SidePayload::None, |side| side.payload),
        }
    }

    /// Whether `record` owns a side record: a script record whose completion carries a payload
    /// (`SidePayload`), but a native frame's skipped constructor, which its descriptor names
    /// until the lane continues in the frame (`native_frames::advance_into_frames`). A header
    /// spilled into a record carries a payload exactly then, so its side record stays its own.
    #[inline]
    pub fn record_sided(record: &Activation) -> bool {
        record.callee.is_null()
            && record
                .script()
                .is_some_and(|script| script.completion.carries_payload())
    }

    /// The packed word and the callee word of the plain header at `window`.
    #[inline]
    fn plain_header_words(window: Registers) -> (u64, Value) {
        // SAFETY: the window's header was written at its push (`push_plain`).
        unsafe {
            (
                *window.0.sub(CONTEXT_PACKED).cast::<u64>(),
                *window.0.sub(CONTEXT_CALLEE),
            )
        }
    }

    /// The call record, caller registers, caller base and completion of the plain frame at `window`,
    /// with its side record `side` where it has one.
    #[inline]
    fn plain_completion(
        &self,
        window: Registers,
        side: Option<Side>,
    ) -> (Ip, Registers, Ip, Completion) {
        let (call, caller_registers, caller_base) = window.plain_caller();
        match side {
            Some(side) => (call, caller_registers, caller_base, side.completion),
            None => self.unsided_completion(call, caller_registers, caller_base),
        }
    }

    /// The call, caller registers, caller base and completion of a plain frame with no side record:
    /// a callback trampoline's return, an array step's return, or a plain return.
    #[inline]
    fn unsided_completion(
        &self,
        call: Ip,
        caller_registers: Registers,
        caller_base: Ip,
    ) -> (Ip, Registers, Ip, Completion) {
        if let Some((call, registers)) = self.callback_return.returns(call) {
            (call, registers, caller_base, Completion::ReturnsToNative)
        } else if self.callback_return.steps_return(call) {
            let step = &self.steps[caller_base.addr()];
            let header = step
                .header
                .expect("an array step's plain callback has its header");
            (
                header.call,
                header.caller_registers,
                step.caller_base,
                Completion::ArrayStep,
            )
        } else {
            (call, caller_registers, caller_base, Completion::Plain)
        }
    }

    /// The JavaScript frame state of a plain header: its callee and packed word, its completion, and
    /// what its side record carries.
    #[inline]
    fn plain_script_state(
        callee: Value,
        packed: u64,
        completion: Completion,
        side: Option<Side>,
    ) -> ScriptActivation {
        let (forwards, kept, environment, record) = side
            .map_or((false, 0, false, std::ptr::null_mut()), |side| {
                (side.forwards, side.kept, side.environment, side.record)
            });
        ScriptActivation {
            callee,
            argc: (packed >> crate::staged::frame::ARGC_SHIFT) as u16,
            completion,
            forwards,
            kept,
            environment,
            record,
        }
    }

    /// The descriptor and body of the native callee a side record names, or null and 0 for none.
    #[inline]
    fn native_callee(&self, side: Option<Side>) -> (*const DirectCallee, usize) {
        match side {
            Some(side) if side.native != NO_NATIVE => (
                self.native_table[side.native] as *const DirectCallee,
                self.body_table[side.native],
            ),
            _ => (std::ptr::null(), 0),
        }
    }
}
