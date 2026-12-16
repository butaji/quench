//! Activation and completion state of the lane: activation words, the script activation and the completion record.

use super::*;

const _: () = assert!(KIND_OFFSET == quench_runtime::staged::frame::ACTIVATION_KIND_OFFSET);

const _: () =
    assert!(std::mem::size_of::<Activation>() == quench_runtime::staged::frame::ACTIVATION_BYTES);

const _: () = {
    use quench_runtime::staged::frame;
    assert!(std::mem::offset_of!(Activation, callee) == frame::CALLEE);
    assert!(std::mem::offset_of!(Activation, this) == frame::THIS);
    assert!(std::mem::offset_of!(Activation, body) == frame::BODY);
    assert!(std::mem::offset_of!(Activation, window) == frame::WINDOW);
    assert!(frame::WINDOW + std::mem::size_of::<usize>() == frame::PREFIX_BYTES);
    assert!(std::mem::size_of::<Activation>().is_power_of_two());
};

const _: () = {
    assert!(KIND_OFFSET.is_multiple_of(std::mem::size_of::<u64>()));
};

#[quench_macros::ext(ActivationOps1)]
impl Activation {
    /// The pc of the call record this activation was entered from, in its caller's body
    /// (`caller_base`); `None` for a native frame, which keeps no link state.
    fn caller_pc(&self) -> Option<usize> {
        // SAFETY: a linked activation's call record lies in its caller's body.
        (!matches!(self.kind, ActivationKind::Native))
            .then(|| unsafe { pc_in_view(self.caller_base, self.call) })
    }

    /// The memory view its caller runs with: a JavaScript activation's caller is JavaScript,
    /// whose view carries the context (`MemoryView::script`).
    fn caller_memory(&self, cx: *mut LaneContext) -> MemoryView {
        match self.kind {
            ActivationKind::Native
            | ActivationKind::Script(_)
            | ActivationKind::WasmEntry { .. } => MemoryView::script(cx),
            ActivationKind::Wasm { memory, .. } => memory,
        }
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn frame_storage_bytes(&self) -> usize {
        match self.kind {
            ActivationKind::Native | ActivationKind::Script(_) => 0,
            ActivationKind::Wasm {
                frame_storage_bytes,
                ..
            }
            | ActivationKind::WasmEntry {
                frame_storage_bytes,
                ..
            } => frame_storage_bytes,
        }
    }
}

/// The activation record's one access path (call protocol v2 step 3,
/// `/mnt/project-files/calls-frames/call-protocol-v2.md`): every reader and writer outside
/// this block goes through these methods, so the record's layout (and, next, where a plain
/// activation's header lives: the value stack) changes here alone.
#[quench_macros::ext(ActivationOps2)]
impl Activation {
    /// An activation of `kind` with no frame prefix: no callee, receiver or body, and no window yet.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn of_parts(
        function: u32,
        call: Ip,
        caller_base: Ip,
        caller_registers: Registers,
        caller_program: ProgramId,
        kind: ActivationKind,
    ) -> Self {
        Self {
            callee: std::ptr::null(),
            this: 0,
            body: 0,
            window: 0,
            function,
            call,
            caller_base,
            caller_registers,
            caller_program,
            kind,
        }
    }
    #[inline]
    fn kind_mut(&mut self) -> &mut ActivationKind {
        &mut self.kind
    }
}

/// A JavaScript activation's own receiver and environment, which it does not store
/// (`ScriptActivation`).
#[derive(Clone, Copy)]
pub(super) struct ActivationState {
    pub(super) this: Value,
    pub(super) env: Value,
    /// The program it runs.
    pub(super) program: ProgramId,
}

#[quench_macros::ext(ActivationOps3)]
impl Activation {
    /// The address of this activation's first register: its prefix's WINDOW word without its
    /// mark (`HEAP_WINDOW`), which names the lane stack's values by default and any other
    /// register file (a generator's) alike.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn window_ptr(&self) -> *mut Value {
        (self.window & !HEAP_WINDOW) as *mut Value
    }

    /// The prefix's WINDOW word as it stands, which a return hands the lane stack's values to
    /// free the window if the stack holds it (`LaneValues::release_window`).
    #[inline]
    pub(crate) fn window_word(&self) -> usize {
        self.window
    }

    /// The first `len` values from the window: its registers, and what follows them
    /// (`ScriptActivation::forwards`, `environment`).
    ///
    /// # Safety
    /// The window holds `len` initialized values, which nothing else writes while the slice lives.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    unsafe fn window(&self, len: usize) -> &[Value] {
        unsafe { std::slice::from_raw_parts(self.window_ptr(), len) }
    }
}

impl ActivationState {
    /// Each activation's state, innermost from the context, each other's from the caller
    /// state the next script activation above it saved. A Wasm activation changes neither
    /// receiver nor environment; every activation names its caller's program.
    pub(super) fn of(activations: &[Activation], cx: *mut LaneContext) -> Vec<Self> {
        let mut current = unsafe {
            Self {
                this: Value::UNDEFINED,
                env: (*cx).registers.env(),
                program: (*cx).program,
            }
        };
        let mut states = vec![current; activations.len()];
        for (state, activation) in states.iter_mut().zip(activations).rev() {
            *state = current;
            current.program = activation.caller_program();
        }
        // Each script activation's receiver is its window's context word; a Wasm activation
        // runs with its caller's, the frame's below the first.
        let first = activations.first().map(|first| first.caller_registers());
        let mut this = first.map_or(Value::UNDEFINED, Registers::this);
        let mut env = first.map_or(Value::DELETED, Registers::env);
        for (state, activation) in states.iter_mut().zip(activations) {
            if activation.script().is_some() {
                let window = Registers(activation.window_ptr());
                (this, env) = (window.this(), window.env());
            }
            (state.this, state.env) = (this, env);
        }
        states
    }
}

pub(crate) const JS_IMPORT_I32: u8 = 0;

pub(crate) const JS_IMPORT_F32: u8 = 1;

pub(crate) const JS_IMPORT_F64: u8 = 2;

#[quench_macros::ext(CompletionOps1)]
impl Completion {
    /// The completion of an activation a `new` made or not, of the caller's program or not,
    /// of a target whose return settles its call's promise or not. Only a plain call of the
    /// caller's program settles one (`script_call_settles_miss`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn of(constructs: bool, cross: bool, settles: bool) -> Self {
        debug_assert!(
            !settles || !constructs && !cross,
            "only a plain call of its own program settles"
        );
        match (constructs, cross, settles) {
            (false, false, true) => Self::SettlesPromise,
            (false, false, false) => Self::Plain,
            (false, true, _) => Self::Cross,
            (true, false, _) => Self::Constructs,
            (true, true, _) => Self::CrossConstructs,
        }
    }

    /// Whether a `new` (or a `super(...)` the lane runs as one) made the activation, whose completion
    /// substitutes its receiver for a non-object result.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn constructs(self) -> bool {
        matches!(
            self,
            Self::Constructs | Self::CrossConstructs | Self::SuperConstructs
        )
    }

    /// Whether the activation runs a generator over its record's register file.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn is_generator(self) -> bool {
        matches!(
            self,
            Self::Generates | Self::Delegates | Self::Steps | Self::StepReads(_)
        )
    }

    /// Whether a generator's step yields this realm's reused iterator result, which only the
    /// step's own reads observe: a delegate's step makes it fresh, as `Steps` returns it fresh.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn reuses_result(self) -> bool {
        matches!(self, Self::Generates | Self::StepReads(_))
    }

    /// Whether the activation runs over the register file of a heap record's frame, a
    /// generator's or a job's, which names its owner as its callee.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn is_windowed(self) -> bool {
        self.is_generator() || matches!(self, Self::ResumesJob | Self::AsyncRequest)
    }

    /// Whether the activation's return makes the caller's program the lane's again.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn crosses(self) -> bool {
        matches!(self, Self::Cross | Self::CrossConstructs)
    }

    /// Whether a header of this completion carries the completion side flag
    /// (`frame::COMPLETION_FLAG`): every completion past `Plain` and `Cross`, which a return
    /// completes by the header's side record rather than the plain pop.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn needs_completion_flag(self) -> bool {
        !matches!(self, Self::Plain | Self::Cross)
    }
}

/// Where a lane activation's arguments come from: a window of the caller's registers, or
/// values a forwarding activation or frame kept (`f.apply(this, arguments)`).
#[derive(Clone, Copy)]
pub(super) enum ActivationArguments {
    Window(Register),
    Kept(*const Value, usize),
}
