//! The lane stack: the interpreter's one stack of lane frames, its lifecycle across programs, collections and parked lanes.

use super::*;

/// The generator slots kept by `LaneStack::last_generator`.
const LAST_GENERATOR_SLOTS: usize = 2;

/// Activations a lane runs without VM frames, innermost last, over the
/// bottom VM frame of the lane run. They exist only while the lane runs:
/// every exit makes them VM frames with pending calls, exactly as frame
/// pushes would have, so the general loop, traps and collection see the
/// usual frame stack. The register storage grows only between activations,
/// so register windows stay put while any exists.
pub struct LaneStack {
    /// Per call record (by its `call_link`'s address), the callees it resolved or memoized,
    /// in the order first seen, up to `tier_policy::POLYMORPHISM` (`note_site_callee`): the targets a region
    /// inlines as a guarded switch (`lane_unit::unit`). A link's slot may hold another site's
    /// callee since; this record alone names the site's own. A collection drops the callees it
    /// swept (`forget_dead_callees`).
    pub call_sites: std::cell::RefCell<
        rustc_hash::FxHashMap<usize, smallvec::SmallVec<[CallTarget; INLINE_SITE_TARGETS]>>,
    >, // AUDIT(TOD-2538 #48) open work order (do it, then delete this comment; never delete it unfixed): replace this address-keyed map and the noted/linked memos with flat inline targets indexed by a slot assigned at link time.
    /// Pairs of a call record's link address and a callee its `call_sites` record holds, direct-mapped
    /// (`noted_slot`): a polymorphic site's steady state re-notes the callees it alternates between, and
    /// a hit here skips the map. Any callee leaving a record empties it.
    pub noted: Box<[std::cell::Cell<Option<(usize, CallTarget)>>; NOTED_SITE_CALLEES]>,
    /// `noted` for the script-target entries a link resolved (`Vm::note_linked_callee`): a link address and
    /// the callee its record holds as `CalleeBinding::Identity`, by link address and entry index.
    pub linked: Box<[std::cell::Cell<(usize, Value)>; NOTED_SITE_CALLEES]>,
    pub values: LaneValues,
    /// The activation records. Read and written only through `activations` and
    /// `activations_mut` (call protocol v2 stage C): a plain activation keeps its frame header
    /// in the value stack and becomes a record only when something reads the records.
    pub activation_records: std::cell::UnsafeCell<LaneActivations>,
    /// The plain activations above the innermost record, whose headers the value stack holds.
    pub plain: PlainFrames,
    /// The side records, innermost last, one per frame that has one (one-frame-one-call.md F4):
    /// each plain header whose packed word carries a side flag (`frame::SIDE_FLAGS`), and each
    /// record whose completion carries a payload (`LaneStack::record_sided`). A side record is
    /// tagged by its header's flags and holds what a record would beyond the header, and what
    /// the frame's completion carries (`SidePayload`: a skipped forwarder, a
    /// settling promise, a Wasm caller, a trap's invariants), so it pushes and pops with its
    /// frame. Written through `&mut self` and by `spill_plain`, which makes its frames records.
    pub sides: std::cell::UnsafeCell<Vec<Side>>,
    /// The plain headers each record pushed over them sealed (`PlainSegment`),
    /// innermost last: a record's push saves the `plain` words instead of spilling the headers,
    /// and its pop restores them (`LaneStack::seal_plain`, `unseal_plain`).
    pub segments: std::cell::UnsafeCell<Vec<PlainSegment>>,
    /// The headers the segments hold, which `activation_count` counts.
    pub sealed: std::cell::Cell<usize>,
    /// The admission bound emitted code checks native headers against (`JsStepDispatch::plain_depth_limit`):
    /// the activation limit while the frames are bound, else 0. Rust's frame
    /// changes void it (`frames_changed`), so emitted calls take the helper row until the next binding.
    pub plain_depth_limit: Box<std::cell::Cell<usize>>,
    /// The frames below the plain headers, records and sealed alike (`frames_below_plain`), as of the last
    /// binding: emitted pushes index their tables by it plus the plain depth, which is `activation_count()`.
    pub frames_below: Box<std::cell::Cell<usize>>,
    /// The total frame count emitted native pushes index their body and descriptor tables by
    /// (`JsStepDispatch::body_top`): `activation_count()` as of the last binding, then moved by emitted
    /// pushes and pops. Indexing by the total count, not the plain depth, keeps a record's push from
    /// reusing the entry of a frame it sealed (one-frame-one-call.md F5).
    pub body_top: Box<std::cell::Cell<usize>>,
    /// The running body (`LaneMethod`) of each native header, by its total frame index (`body_table`).
    pub body_table: ZeroedWords,
    /// The descriptor (`DirectCallee`) of each native header, by its total frame index (`native_table`).
    pub native_table: ZeroedWords,
    /// The return trampoline of the native callbacks pushed as plain activations
    /// (`CallbackTrampoline`), at an address their headers name.
    pub callback_return: Box<CallbackTrampoline>,
    /// Wasm activation payload represented by `values` before lane materialization.
    pub wasm_storage_bytes: usize,
    /// The call targets and memos resolved once and read at each later call (`ResolvedCalls`).
    pub resolved: ResolvedCalls,
    /// Constructors' plans (`initialize_fields_in_lane`, `planned_receiver_in_lane`).
    pub construct_plans: Box<[ConstructPlan; CONSTRUCT_PLANS]>,
    /// Per plan, the one dependency its proof is (`watch_construct_plan`): published while
    /// every object the plan read keeps its values and layout, and the chains above them their
    /// layouts.
    pub construct_watches: Box<[Option<crate::heap::PrototypeValueWatch>; CONSTRUCT_PLANS]>,
    /// The store sites a general store called a setter at (`setters::met_setter`), one bit per
    /// cache index modulo `SETTER_SITE_BITS`; empty until the first such call, so a
    /// VM that never meets a setter holds none of it. Only a filter: a clear bit sends the
    /// store to the general path, which calls the setter and sets it.
    pub setter_sites: Vec<u64>,
    /// The stack bounds the lane's native calls are checked against (`Vm::call_native_from_lane`),
    /// read at each lane entry (`enter_generation`), under the guard that entry holds.
    pub native_stack: crate::stack::StackLimit,
    /// The array iterations of the `Completion::ArrayStep` activations, innermost last; each
    /// activation's frame takes its own when it materializes (`CallCompletion::ArrayStep`).
    /// Not a side record: an iteration outlives each of its callback's frames, which it pushes
    /// again per element (`step_header_again_in_lane`), and a trampoline's header names its entry
    /// by index (one-frame-one-call.md F4 (3)).
    pub steps: Vec<LaneArrayStep>,
    /// The iterators the activations' `for-of` loops would close, each with the index of
    /// the activation whose loop pushed it (`IteratorCleanupPush`), innermost last: a
    /// frame's `active_iterators`, which the activation's frame takes when it materializes.
    /// A completion drops its activation's entries, as a frame's pop drops its list.
    pub iterators: Vec<(usize, crate::vm::ActiveIterator)>,
    /// The callees the lane last looked up and a collection forgets (`CalleeLookups`).
    pub callees: CalleeLookups,
    /// The `with` objects of the activations' scope chains (`with_scopes`), each with the index of
    /// the activation that owns it, innermost last: a frame's `with_objects`, which the
    /// activation's frame takes when it materializes. A completion drops its activation's
    /// entries, as a frame's pop truncates the VM's scope stack.
    pub with_objects: Vec<(usize, Value)>,
    /// The records ordinary activations made for a direct eval (`lane_eval`), each with the
    /// index of the activation that owns it, innermost last; the activation names it
    /// (`ScriptActivation::record`). A completion drops its activation's, and a materialization
    /// its frame's own state takes over: the environment the eval promoted.
    pub records: Vec<(usize, Box<crate::vm::activation::FrameRecord>)>,
    /// The forwarding constructor bodies call targets name (`ScriptCallTarget::forwarded_method`),
    /// each once: a program's bodies are fixed, so the table only grows with distinct ones.
    pub forwarded_methods: Vec<crate::bytecode::ForwardedThisMethod>,
    /// The activation count at which a JavaScript lane call leaves for
    /// `script_call_frame_in_lane`: the activations' capacity, the guest calls the thread still
    /// admits (the activations hold no guards; their frames take them when they materialize,
    /// which `call_native_in_lane` does before any guest code runs), or none while a collection
    /// is due (`note_allocation`). One comparison stands for the three.
    pub activation_limit: std::cell::Cell<usize>,
    /// Names the collection epoch and realm of the running lane, which no lane instruction
    /// changes: a target resolved under another generation is stale. Lane runs move between
    /// programs far more often than either changes, so each target names its program instead.
    pub generation: ScriptGeneration,
    /// `generation` and the running program (`Vm::active_program`), which a cached target's
    /// own admission must equal.
    pub admission: Admission,
    /// `Admission::REFUSED` once no cached call may run (`refuse_cached_calls`), else 0.
    pub refused: u64,
    /// The epoch and realm `generation` names.
    pub generation_key: (u64, Value),
    /// The boundary below a deferred native's callback while it runs (`NativeBoundary`).
    pub native_boundary: Option<NativeBoundary>,
    /// The frames the boundary's caller activations became, once a materialization made them.
    pub boundary_frames: Option<usize>,
    /// The window plans last derived for frames that made no environment of their own
    /// (`generator_windows::cached_window_plan`), one slot per function index modulo
    /// `SHARED_PLANS`: every new activation of the same function under the same environment,
    /// as each call of an async function is, shares it.
    pub last_window_plan: [Option<(ProgramId, u32, WindowPlan)>; SHARED_PLANS],
    /// The records of the two generators last looked up, the last first, each under the
    /// collection epoch it was found in (`Vm::generator_record_mut`): a step, and a delegate's
    /// step alternating with its delegating generator's, finds them without a heap lookup. A
    /// collection, the only way a generator's cell is freed and its index reused, retires them.
    pub last_generator:
        [(Value, u64, *mut crate::vm::activation::GeneratorRecord); LAST_GENERATOR_SLOTS],
}

/// A lane stack a nested run parked (`Vm::nested_lane_run`) with the receiver and environment of
/// its innermost activation, which the lane's context held.
pub struct ParkedLane {
    pub stack: Box<LaneStack>,
    pub innermost: [Value; 2],
}

/// A lane native call made beside the lane's activations (`Vm::runs_beside_activations`):
/// the lane's context and the call's record, whose frames the first observer of the frame
/// stack makes (`Vm::materialize_deferred_lane`).
#[derive(Clone, Copy)]
pub struct DeferredLaneCall {
    /// The lane's `LaneContext`, of the VM's host.
    pub cx: *mut (),
    pub call_pc: usize,
    /// The frame count the native runs at, below its caller's activations.
    pub frames: usize,
}

/// The call targets a lane resolves once and reads at each later call, and the memos and
/// callee identities its reads and native rows keep (`LaneStack::resolved`).
pub struct ResolvedCalls {
    /// Resolved targets of lane `Call` records (`Vm::script_call_entry`) of callees of the
    /// running program.
    pub script_targets: ScriptTargets,
    /// Resolved targets of callees of another program than the calling one, which those
    /// calls only activate (`Vm::resolve_script_call_target`): one per callee serves every
    /// other program, apart from the target its own program's calls use.
    pub cross_targets: ScriptTargets,
    /// The last target resolved for a closure of each function (`FUNCTION_TARGETS`), under
    /// its generation and program: every field but the closure's own (`callee`, `env`,
    /// `capture`, an arrow's `lexical_this`) depends on the function alone.
    pub function_targets: Box<[ScriptCallTarget; FUNCTION_TARGETS]>,
    /// `function_targets` of other programs' callees (`cross_targets`), whose closures a
    /// program's code makes afresh as often as its own.
    pub cross_function_targets: Box<[ScriptCallTarget; FUNCTION_TARGETS]>,
    /// The reads call sites answered (`ReadMemo`), each in the slot its record names
    /// (`CallOperand::memo`).
    pub read_memos: Vec<ReadMemo>,
    /// The callee each in-place native row admits in this generation (`NativeIdentities`).
    pub native_identities: NativeIdentities,
}

impl Default for ResolvedCalls {
    fn default() -> Self {
        Self {
            script_targets: ScriptTargets::with_len(SCRIPT_CALL_TARGETS_INITIAL),
            cross_targets: ScriptTargets::with_len(SCRIPT_CALL_TARGETS_INITIAL),
            function_targets: Box::new([EMPTY_SCRIPT_CALL_TARGET; FUNCTION_TARGETS]),
            cross_function_targets: Box::new([EMPTY_SCRIPT_CALL_TARGET; FUNCTION_TARGETS]),
            read_memos: Vec::new(),
            native_identities: NativeIdentities::new(),
        }
    }
}

/// The callees a lane last looked up, which a collection forgets (`LaneStack::forget_dead_callees`).
#[derive(Default)]
pub struct CalleeLookups {
    /// The JavaScript-backed import a Wasm call last activated (`WasmActivation::activate_import` in `wasm_calls`),
    /// read off its wrapper once.
    pub js_import: Option<JsImportPlan>,
    /// The bound function of a user function a `function_call_miss` last forwarded through,
    /// with its target, bound receiver and list of bound arguments (`undefined` for none), which
    /// never change (`Vm::bound_function_words`): the next call of it reads no parts. Not roots:
    /// the bound function in the call's callee register keeps them, and a collection forgets
    /// them before any id is reused.
    pub bound_call: Option<(Value, Value, Value, Value)>,
    /// The exported Wasm function a JavaScript call last entered (`Vm::wasm_export_frame_call`),
    /// so the next call of it reads its closure and signature once.
    pub wasm_export: Option<crate::vm::wasm_js::WasmExportCall>,
}

/// `LaneStack::last_generator` of a fresh lane: no generator record under any epoch.
const NO_GENERATOR_MEMOS: [(Value, u64, *mut crate::vm::activation::GeneratorRecord);
    LAST_GENERATOR_SLOTS] =
    [(Value::UNDEFINED, u64::MAX, std::ptr::null_mut()); LAST_GENERATOR_SLOTS];

/// The activation records of a fresh lane, reserved once with room for `LANE_STACK_ACTIVATIONS`.
fn initial_activation_records() -> std::cell::UnsafeCell<LaneActivations> {
    std::cell::UnsafeCell::new(LaneActivations::with_capacity(LANE_STACK_ACTIVATIONS))
}

/// The `linked` table of a fresh lane: no link holds a callee.
fn unlinked_site_callees() -> Box<[std::cell::Cell<(usize, Value)>; NOTED_SITE_CALLEES]> {
    Box::new([const { std::cell::Cell::new((0, Value::UNDEFINED)) }; NOTED_SITE_CALLEES])
}

impl Default for LaneStack {
    fn default() -> Self {
        Self {
            values: LaneValues::with_capacity(LANE_STACK_VALUES),
            activation_records: initial_activation_records(),
            plain: PlainFrames::default(),
            sides: std::cell::UnsafeCell::new(Vec::new()),
            segments: std::cell::UnsafeCell::new(Vec::new()),
            sealed: std::cell::Cell::new(0),
            plain_depth_limit: Box::new(std::cell::Cell::new(0)),
            frames_below: Box::new(std::cell::Cell::new(0)),
            body_top: Box::new(std::cell::Cell::new(0)),
            body_table: ZeroedWords::new(LANE_STACK_ACTIVATIONS),
            native_table: ZeroedWords::new(LANE_STACK_ACTIVATIONS),
            callback_return: Box::new(CallbackTrampoline::new()),
            wasm_storage_bytes: 0,
            call_sites: std::cell::RefCell::default(),
            noted: Box::new([const { std::cell::Cell::new(None) }; NOTED_SITE_CALLEES]),
            linked: unlinked_site_callees(),
            resolved: ResolvedCalls::default(),
            construct_plans: Box::new([EMPTY_CONSTRUCT_PLAN; CONSTRUCT_PLANS]),
            construct_watches: Box::new([const { None }; CONSTRUCT_PLANS]),
            setter_sites: Vec::new(),
            native_stack: crate::stack::StackLimit::CLOSED,
            steps: Vec::new(),
            iterators: Vec::new(),
            callees: CalleeLookups::default(),
            with_objects: Vec::new(),
            records: Vec::new(),
            forwarded_methods: Vec::new(),
            activation_limit: std::cell::Cell::new(0),
            generation: NO_SCRIPT_GENERATION,
            admission: Admission::new(NO_SCRIPT_GENERATION, ProgramId::MAIN),
            refused: 0,
            generation_key: (0, Value::UNDEFINED),
            native_boundary: None,
            boundary_frames: None,
            last_window_plan: [None; SHARED_PLANS],
            last_generator: NO_GENERATOR_MEMOS,
        }
    }
}

pub const LANE_STACK_ACTIVATIONS: usize = 1 << 16;

/// The capacity the lane stack reserves once (virtual until touched): values and activations
/// keep their addresses below it.
pub const LANE_STACK_VALUES: usize = 1 << 20;

impl LaneStack {
    /// Forget resolved call targets, as the general loop's call target cache is reset.
    #[inline]
    pub fn clear_script_targets(&mut self) {
        self.resolved.script_targets.clear();
        self.resolved.cross_targets.clear();
        *self.resolved.function_targets = [EMPTY_SCRIPT_CALL_TARGET; FUNCTION_TARGETS];
        *self.resolved.cross_function_targets = [EMPTY_SCRIPT_CALL_TARGET; FUNCTION_TARGETS];
        self.resolved.read_memos.clear();
    }

    /// Drops the callees a collection swept from the sites' records before any allocation
    /// reuses their records: a body inlining one would take another function for it.
    #[inline]
    pub fn forget_dead_callees(&mut self, live: impl Fn(Value) -> bool) {
        self.callees = CalleeLookups::default();
        self.forget_noted();
        self.call_sites.get_mut().retain(|_, targets| {
            targets.retain(|target| target.identity().is_none_or(&live));
            !targets.is_empty()
        });
    }

    /// Retires everything this stack resolved before the collection that ended under `key`
    /// (the new epoch and the realm): call targets, function targets and read memos name
    /// callees, environments and storages the collection may have swept, whose heap indices
    /// the next allocations reuse. The collector calls it, so a lane run that continues past
    /// any call out that collected (a native such as `gc()`, a host callback, an allocation
    /// that made a collection due) never admits a target of a swept closure whose index a
    /// new closure took: its depth-0 captures would read the dead closure's storage.
    #[inline]
    pub fn retire_after_collection(&mut self, key: (u64, Value)) {
        self.enter_generation(key);
    }

    /// Notes the program the lane now runs (`Vm::activate_program`).
    #[inline(always)]
    pub fn enter_program(&mut self, program: ProgramId) {
        self.admission = Admission(Admission::new(self.generation, program).0 | self.refused);
    }

    /// Whether no cached target or memo admits a call (`Admission::REFUSED`): while a
    /// construction's callee is pending (`Vm::construct_target`), under which a lane call leaves
    /// the lane, so the cached paths need not test it (`Vm::refresh_call_refusal`).
    #[inline]
    pub fn set_refused(&mut self, refused: bool) {
        self.set_condition(Admission::REFUSED, refused);
    }

    /// Every activation, the plain ones counted without making them records: what the
    /// activation limit bounds.
    #[inline(always)]
    pub fn activation_count(&self) -> usize {
        self.frames_below_plain() + self.plain.depth.get()
    }

    /// Every activation, records and plain headers alike (`activation_count`): whether any is.
    #[inline(always)]
    pub fn has_frames(&self) -> bool {
        self.activation_count() != 0
    }

    /// The chain of the activation at `depth`, the innermost, moved off the stack to the end
    /// of `record`'s, the suspending frame's (`FrameRecord::with_objects`); usually none.
    #[inline(always)]
    pub fn take_with_objects(
        &mut self,
        depth: usize,
        record: &mut crate::vm::activation::FrameRecord,
    ) {
        if self
            .with_objects
            .last()
            .is_some_and(|(owner, _)| *owner >= depth)
        {
            let first = self
                .with_objects
                .partition_point(|(owner, _)| *owner < depth);
            record
                .with_objects_mut()
                .extend(self.with_objects.drain(first..).map(|(_, object)| object));
        }
    }

    /// Leaves the `with` scopes of the activation at `depth`, the innermost, past the first
    /// `entered` of its chain: what a handler's entry unwinds (`Vm::unwind_handler_scopes`).
    #[inline]
    pub fn unwind_with_objects(&mut self, depth: usize, entered: usize) {
        let first = self
            .with_objects
            .partition_point(|(owner, _)| *owner < depth);
        self.with_objects.truncate(first + entered);
    }

    /// The iterators the activation at `depth`, the innermost, pushed (its entries, the last),
    /// moved to the end of `open`, the suspending frame's (`FrameRecord::active_iterators`).
    #[inline(always)]
    pub fn take_iterators(&mut self, depth: usize, open: &mut Vec<crate::vm::ActiveIterator>) {
        if self
            .iterators
            .last()
            .is_some_and(|(owner, _)| *owner >= depth)
        {
            let first = self.iterators.partition_point(|(owner, _)| *owner < depth);
            open.extend(self.iterators.drain(first..).map(|(_, iterator)| iterator));
        }
    }

    /// The home of parameter `slot` in the innermost window activation of `code` whose `arguments`
    /// binding holds `object`, where its parameters are.
    ///
    /// The object names its activation's depth (`Vm::record_window_owner`), so the lookup reads
    /// one activation; an object whose activation ended, or whose depth another activation took,
    /// fails the binding check.
    pub fn window_parameter(
        &self,
        heap: &crate::heap::Heap,
        code: &ResidualProgram,
        object: Value,
        slot: usize,
    ) -> Option<ParameterHome> {
        let (body, entries) = self.window_at(code, heap.object(object)?.window_depth()?)?;
        // SAFETY: an environment activation's window holds a local for each slot the function binds.
        let arguments =
            unsafe { ParameterHome::of(entries, body, usize::from(body.arguments_slot?)) }
                .read(crate::vm::tier_queries::HeapReads::of(heap));
        (arguments == object).then(|| unsafe { ParameterHome::of(entries, body, slot) })
    }

    /// Appends to `out` every value the stack's activations hold; `programs` hold the liveness
    /// of the Wasm activations' registers.
    #[inline]
    pub fn extend_roots(&self, programs: &ProgramStore, out: &mut Vec<Value>) {
        self.extend_window_roots(programs, out);
        out.extend(
            self.frames()
                .filter_map(|frame| frame.script())
                .map(|script| script.callee),
        );
        out.extend(self.with_object_roots());
        out.extend(self.side_roots());
        out.extend(self.steps.iter().flat_map(LaneArrayStep::roots));
        for (_, record) in &self.records {
            record.extend_roots(out);
        }
    }
}

impl ParkedLane {
    /// Appends to `out` every value the parked run holds.
    #[inline]
    pub fn extend_roots(
        &self,
        programs: &crate::vm::program_store::ProgramStore,
        out: &mut Vec<Value>,
    ) {
        self.stack.extend_roots(programs, out);
        let [this, env] = self.innermost;
        crate::vm::activation::extend_this_env_roots(out, this, env);
    }
}
