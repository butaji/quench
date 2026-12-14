//! Completions: what a JavaScript activation's return yields to the call it completes.

use super::*;

/// What a JavaScript activation's return yields to its call: one byte, so a plain return
/// tests it once.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Completion {
    /// The returned value.
    Plain,
    /// The returned value, from an activation of another program than its caller's, whose
    /// return makes the caller's program the lane's again (`enter_program_in_lane`).
    Cross,
    /// A `new` made it: `this` unless it returns an object.
    Constructs,
    /// A `new` of another program's constructor: `Constructs`, whose return makes the
    /// caller's program the lane's again as `Cross` does.
    CrossConstructs,
    /// It runs the method a forwarding constructor's body would have called
    /// (`ScriptCallTarget::forwarded_method`), whose frame its side record names
    /// (`SidePayload::Forwarder`): the construction yields `this`, the receiver, whatever it returns.
    Forwarder,
    /// A native's call of JavaScript run frameless from the lane that called the native
    /// (`Vm::native_callback_in_lane`): its return ends that run with the value, which the
    /// native receives. Made a frame, it is the entry frame of the general loop that finishes
    /// it, which no pending call names.
    ReturnsToNative,
    /// `Generates` of a for-of step whose `done` and `value` reads its records make
    /// (the general step): a yield or return writes them to those reads' registers and
    /// the caller goes on past them, the result object unmade. Made a frame, it is `Generates`.
    StepReads(ForOfTest),
    /// A plain call of a non-suspending async function of the caller's program
    /// (`CallEntry::Settles`): its return resolves the promise the call made, which its side
    /// record keeps (`SidePayload::Settles`), and the call yields that promise. Made a frame, its
    /// pending call settles it (`PendingGeneralCall::completion`).
    SettlesPromise,
    /// A store's setter (`AccessorCall::store_setter`): the assignment yields the value
    /// stored, which its record's register still holds, whatever the setter returns. Made a
    /// frame, its pending call yields it the same way (`CallCompletion::Assigned`).
    Assigns,
    /// A proxy `get` trap (`AccessorCall::read_get_trap`): the read's value, once the
    /// target's invariants have checked it (`SidePayload::Trapped`); a read the target's
    /// changed shape now constrains returns from the trap's frame, whose pending call checks
    /// it in full (`CallCompletion::Trapped`).
    ReadsTrapped,
    /// A proxy `set` trap (`AccessorCall::store_set_trap`): `Assigns` for a trap whose
    /// result the target and a strict store accept, checked as `ReadsTrapped` is.
    AssignsTrapped,
    /// An array callback method's callback the lane runs for one element
    /// (`begin_array_iteration_in_lane`): its return steps the iteration `LaneStack::steps`
    /// keeps (`step_array_iteration_in_lane`). Made a frame, its pending call finishes the
    /// iteration on the native's path (`CallCompletion::ArrayStep`).
    ArrayStep,
    /// A Wasm call of a JavaScript-backed import (`WasmActivation::activate_import` in `wasm_calls`), of
    /// another program than its Wasm caller's: its return gives the caller the value's Wasm
    /// form and runs the caller's program and instance again, as its side record keeps them
    /// (`SidePayload::ToWasm`, `lane_complete_to_wasm`). Made a frame, its pending call converts the value
    /// (`CallCompletion::ToWasm`).
    ToWasm,
    /// A generator the lane resumed over its suspended frame's register file
    /// (`generator_windows`): its `yield` suspends it back into the record and its return
    /// completes it, the call yielding the step's iterator result, which only a step's
    /// `done` and `value` reads observe (`Vm::reused_iterator_result`). The activation's
    /// callee is the generator. Made a frame, its pending call completes the step
    /// (`CallCompletion::Generator`).
    Generates,
    /// `Generates` for a `yield*` step of a delegate generator: the step's fresh result goes to
    /// the delegating record's state register, which that record, made again, reads
    /// (`yield_star_in_lane`).
    Delegates,
    /// The async function or async generator a promise job resumed over its suspended frame's
    /// register file, the root of its lane run (`LaneRoot::Job`, `Vm::run_lane_job`): its
    /// `await` suspends it back into its owner (`await_in_lane`) and its return ends the run with
    /// the value, which the job delivers. No call record is its caller's. Made a frame, it is
    /// the entry frame of the general loop that finishes it, which no pending call names. The
    /// activation's callee is its owner.
    ResumesJob,
    /// `Generates` for a `Call` of a generator's `next` (`generator_windows::resume_called_generator`):
    /// the step's fresh iterator result goes to the call's register, as the native's call returns it.
    /// Made a frame, its pending call completes the step with a fresh result
    /// (`CallCompletion::Generator`).
    Steps,
    /// An async generator a `next` call resumed over its record's register file
    /// (`async_requests`): its `await` or `yield` suspends it back into its record, which
    /// awaits, and its return completes it; the call yields the request's promise, which
    /// `LaneStack::settling` keeps. The activation's callee is the generator. Made a frame, its
    /// pending call settles the request (`CallCompletion::AsyncRequest`).
    AsyncRequest,
    /// The parent constructor a `super(...)` of the lane's activation runs: `Constructs`, its receiver the
    /// base parent's, whose return the caller binds as its `this`. Made a frame, its
    /// pending call is `CallCompletion::Constructor`, or `DerivedConstructor` where the parent is derived.
    SuperConstructs,
    /// The instance initializer a `super(...)` binding `this` runs (`InitializeThis`) in the lane: its
    /// result is discarded, and its caller resumes after the `InitializeThis` record it ran at. Made a
    /// frame, its pending call is `CallCompletion::Constructor` of the bound `this`.
    InitializesThis,
}

impl Completion {
    /// Whether an activation completing so carries a payload in its side record (`SidePayload`).
    #[inline]
    pub fn carries_payload(self) -> bool {
        matches!(
            self,
            Self::Forwarder
                | Self::SettlesPromise
                | Self::AsyncRequest
                | Self::ToWasm
                | Self::ReadsTrapped
                | Self::AssignsTrapped
        )
    }
}
