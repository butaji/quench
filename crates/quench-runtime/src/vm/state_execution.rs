//! Job queue, frame stack and lane execution state of a Vm.

use super::*;

/// The job queue's running state: its microtask admission, await continuations and kept objects.
#[quench_macros::test_visible]
pub struct JobQueue {
    /// VM-wide running-job admission for native microtask checkpoints.
    pub(super) native_microtask_running: bool,
    /// The async function a microtask drain resumed whose activation the running lane run is
    /// rooted in (`Vm::resume_job`), else undefined: its `await` of a settled value continues in
    /// place when no other job is queued (`await_miss`).
    pub queue_resumed: Value,
    /// Whether the innermost running job queue has entered the host's context for unobserved
    /// Promise jobs (`Host::enter_unobserved_job`): its consecutive jobs share that entry.
    pub(super) unobserved_jobs_entered: bool,
    /// The native whose fast in-place body a dispatcher tried and declined on the call that is
    /// about to reach its general native, so that native skips that body (the one-shot flag is
    /// taken at each such native's entry, and cleared at each dispatcher attempt).
    pub declined_fast: Option<Native>,
    /// The index a declined `indexOf` or `includes` dense walk stopped at (`Err(Some(index))` of
    /// `dense_search_resume`), recorded with `declined_fast` naming that native and taken with it
    /// by the general native, which resumes its steps there instead of rescanning the prefix.
    pub declined_resume: Option<usize>,
    /// The programs the running job queues return to, innermost last (`Vm::run_job_queue`):
    /// an await's job leaves its function's program active for the queue's next jobs, so a
    /// collection keeps each of these, which the queue makes active again when it ends.
    pub(super) job_queue_programs: Vec<ProgramId>,
    /// Whether the innermost running job queue drains with no stopping condition
    /// (`Vm::run_job_queue`), so an await's job it runs may chain the queue's next ones in its
    /// lane run (`Vm::chain_next_job`).
    pub(super) queue_chains: bool,
    /// Whether the running job is an unobserved Promise job of a queue that chains
    /// (`Vm::run_promise_job`), until the await resumption it runs takes it
    /// (`Vm::resume_queued_await`).
    pub(super) chainable_job: bool,
    pub(super) shared_async_waiters: Vec<atomics::SharedAsyncWaiter>,
    /// ECMAScript [[KeptAlive]] targets, held until the host ends a job turn.
    /// The roots `keep_alive` holds until the job ends, by the kept value's bits: one lookup per
    /// `new WeakRef`, where a scan of the list made N of them in one job cost O(N²).
    pub(super) kept_alive: rustc_hash::FxHashMap<u64, RootId>,
}

impl JobQueue {
    pub(super) fn new() -> Self {
        Self {
            native_microtask_running: false,
            queue_resumed: Value::UNDEFINED,
            unobserved_jobs_entered: false,
            declined_fast: None,
            declined_resume: None,
            job_queue_programs: Vec::new(),
            queue_chains: false,
            chainable_job: false,
            shared_async_waiters: Vec::new(),
            kept_alive: rustc_hash::FxHashMap::default(),
        }
    }
}

/// The frame stack and the GC roots of running calls and the general loop.
#[quench_macros::test_visible]
pub struct CallStack {
    // Boxed: frames move between this stack, `frame_pool` and suspended generators by pointer.
    #[allow(clippy::vec_box)]
    pub frames: Vec<Box<Frame>>,
    pub(super) native_stack_frames: Vec<(usize, String)>,
    /// Emptied root lists of finished native calls, reused by the next `NativeContext`.
    pub(crate) native_root_lists: Vec<Vec<RootId>>,
    /// Owners with out-of-cell edges at the previous collection, which sizes the next index.
    pub(super) gc_owned_root_count: usize,
    // Boxed: pooled frames are reused as the `Box<Frame>` the stack and generators hold.
    #[allow(clippy::vec_box)]
    pub(super) frame_pool: Vec<Box<Frame>>,
    /// Emptied call stacks of finished general loops, one per nesting level reached: a loop
    /// takes one on entry, so running a job allocates no stack of its own.
    pub pending_call_stacks: Vec<Vec<dispatch_frame::PendingGeneralCall>>,
    /// Idle JS entry contexts, one per nesting level reached: an entry takes one and a
    /// reentrant entry under it another, so nested native calls allocate none.
    #[allow(clippy::vec_box)]
    #[cfg_attr(not(feature = "native-execution"), allow(dead_code))]
    pub(super) js_native_contexts: Vec<Box<crate::vm::engine_types::CallContext>>,
    /// The environments native Wasm code holds across its calls into other instances.
    pub native_roots: Box<crate::vm::engine_types::NativeRoots>,
    pub active_call_roots: Vec<Value>,
    /// The frame index of each root activation this Vm's entry points are running (`call_root`,
    /// `call_eval_closure`), innermost last. Global var paths walk them rather than every frame.
    pub(super) active_roots: Vec<usize>,
    /// The roots of prepared callbacks' proofs (`CallbackProof::Lane`): each proof's callee,
    /// receiver and argument slots, innermost proof last. Apart from `active_call_roots`, so a
    /// native's own nested call roots (`with_call_roots`) neither drop nor displace them.
    pub(super) prepared_roots: Vec<Value>,
    pub with_stack: Vec<Value>,
    /// Set by the first `with` entry and never cleared: `Native::WithEnter` is
    /// the only source of with objects, so until it runs no environment
    /// carries any.
    pub with_scope_entered: bool,
    /// The register file of the frame the general loop dispatches; see `run_general_loop`.
    pub active_registers: *mut Value,
    /// The staged row the general loop's fast prelude decoded for the instruction it dispatches and
    /// found the frame left: the arm that runs next takes it as declined, rather than decode and try it again.
    pub(super) pending_row: Option<crate::staged::Operation<u64, ()>>,
    /// The step result a staged row stopped the general loop's run with (a return, a raise or a
    /// suspension); the fast prelude takes it as the instruction's step result.
    pub(super) row_stop: Option<Result<StepResult, JsError>>,
    /// The step natives an iteration proved (`Vm::proved_step_native`), one per `StepNative`.
    pub(super) step_native_proofs: [iterators::StepNativeProof; iterators::STEP_NATIVES],
}

impl CallStack {
    pub(super) fn new() -> Self {
        Self {
            frames: vec![],
            native_stack_frames: vec![],
            native_root_lists: vec![],
            gc_owned_root_count: 0,
            frame_pool: vec![],
            pending_call_stacks: vec![],
            js_native_contexts: Vec::new(),
            native_roots: crate::vm::engine_types::NativeRoots::new(),
            active_call_roots: vec![],
            active_roots: vec![],
            prepared_roots: vec![],
            with_stack: vec![],
            with_scope_entered: false,
            active_registers: std::ptr::null_mut(),
            pending_row: None,
            row_stop: None,
            step_native_proofs: Default::default(),
        }
    }
}

/// The lane's activations, its completion and deferred calls, and the execution tiers it may run.
#[quench_macros::test_visible]
pub struct LaneState {
    /// Activations a running lane holds without frames, boxed so a nested run swaps pointers.
    pub lane_stack: Box<crate::vm::engine_types::LaneStack>,
    /// The lane stacks of the runs a nested lane run parked, outermost first (`Vm::nested_lane_run`).
    pub lane_roots: Vec<crate::vm::engine_types::ParkedLane>,
    /// Empty lane stacks a nested run returned, which the next one starts over
    /// (`Vm::nested_lane_run`): a fresh stack reserves its whole value and activation room and
    /// starts with no call target resolved.
    pub spare_lane_stacks: Vec<Box<crate::vm::engine_types::LaneStack>>,
    /// How the last lane run left its activation, for the code it exits to to take (`LaneCompletion`).
    pub lane_completion: LaneCompletion,
    /// Where a lane body's native `throw` raised the error in `lane_completion`
    /// (`compiled::raise_site`), which the lane gives it as its source location once it
    /// escapes the native frames (`dispatch_fast::raised_exit_in_lane`).
    pub lane_raise_site: u64,
    /// A lane native call running with its activations still frameless
    /// (`Native::runs_beside_activations`), which the first observer of the frame stack makes
    /// frames (`materialize_deferred_lane`).
    pub lane_deferred: Option<crate::vm::engine_types::DeferredLaneCall>,
    /// The scope `VarOwner::Window` names, read by `Vm::running_owner` while `lane_deferred` stands.
    pub running_window: Option<crate::vm::engine_types::WindowScope>,
    /// The native a lane call is running from its caller's frame (`dispatch_fast::call_native_in_lane`),
    /// whose calls of JavaScript run frameless in that lane (`Vm::native_callback_in_lane`).
    pub lane_native: Option<crate::vm::engine_types::LaneNativeCall>,
    /// Functions lowered from tier 0 whose unlowered copy the next full collection drops
    /// (`Vm::release_lowered_tier0`).
    /// By residual address, which the collection matches against the live programs'.
    pub(super) lowered_tier0: std::cell::RefCell<Vec<(usize, u32)>>,
    /// Functions proved to be the current realm's natives (`Vm::is_current_realm_native`).
    pub(super) realm_native_proofs: iterators::RealmNativeProofs,
    /// Whether Wasm functions with a compiled denotation run as native code.
    pub execution_mode: ExecutionMode,
    /// Whether any compiled tier may run under this execution mode and memory policy, decided at
    /// the first lane run after either changes (`Vm::lane_tiers_run`): none until then.
    pub lane_tiers_run: Option<bool>,
    pub native_execution_rejections: u64,
    /// Numeric function bodies whose compile runs on the code generator's thread (`Vm::js_tier_compile`).
    pub js_tier_pending: FxHashMap<
        (ProgramId, u32),
        jit_backend::OffThread<Option<crate::vm::engine_types::NumericImage>>,
    >,
    #[cfg(feature = "native-execution")]
    pub native_program_resolver: Option<Box<engine_types::NativeProgramResolver>>,
    pub execution_interrupt: crate::ExecutionInterrupt,
    /// Whether the lane's rows may trust every activation's `this` as a direct object
    /// (`dispatch_fast::note_lane_this`): 1 trusted from the start (every tier checks the `this` it binds
    /// once, `CallFrame::call_this_bound`, and the lane each frame it takes over), 2 retired for good.
    pub this_trust: std::cell::Cell<u8>,
    /// What lane reads of names past an eval's scope rely on (`name_scope`).
    pub scope_names: name_scope::DynamicScopeNames,
    pub frameless: crate::vm::engine_types::CalleeAdmissions,
    pub call_targets: lazy_table::LazyTable<InLoopCallTarget, CALL_TARGET_CACHE_SIZE>,
    pub(super) construct_targets: lazy_table::LazyEntries<ConstructTarget, CALL_TARGET_CACHE_SIZE>,
    pub construct_target: Option<ConstructionTarget>,
}

impl LaneState {
    pub(super) fn new(execution_interrupt: crate::ExecutionInterrupt) -> Self {
        Self {
            lane_stack: Default::default(),
            lane_roots: Vec::new(),
            spare_lane_stacks: Vec::new(),
            lane_completion: LaneCompletion::None,
            lane_raise_site: 0,
            lane_deferred: None,
            running_window: None,
            lane_native: None,
            lowered_tier0: Default::default(),
            realm_native_proofs: super::iterators::RealmNativeProofs::new(),
            execution_mode: ExecutionMode::default(),
            lane_tiers_run: None,
            native_execution_rejections: 0,
            js_tier_pending: FxHashMap::default(),
            #[cfg(feature = "native-execution")]
            native_program_resolver: None,
            execution_interrupt,
            this_trust: std::cell::Cell::new(1),
            scope_names: Default::default(),
            frameless: Default::default(),
            call_targets: lazy_table::LazyTable::new(&NO_CALL_TARGETS),
            construct_targets: lazy_table::LazyEntries::new(super::EMPTY_CONSTRUCT_TARGET),
            construct_target: None,
        }
    }
}
