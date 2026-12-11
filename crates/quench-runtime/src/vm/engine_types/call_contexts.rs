//! Call contexts: the context a native or lane call runs in, its roots and window scope.

use super::*;

/// What a lookup reads of the window activation making it, which it reads as it reads a frame
/// (`CallerView`), and the registers and locals its steps read and write.
pub struct WindowScope {
    pub function: u32,
    pub program: ProgramId,
    /// The activation's receiver as the lane holds it.
    pub this: Value,
    /// The activation's environment: its own once a closure made one (`captured`), else the
    /// closure's.
    pub env: Value,
    pub captured: bool,
    /// The activation's record, null for an ordinary function's: it holds no dynamic bindings,
    /// which only a frame's direct eval makes.
    pub record: *mut FrameRecord,
    /// The resume pc of the binding site the access is at (`Frame::binding_site_pc`), if it is
    /// at one.
    pub site: Option<u32>,
    /// The `with` objects of the activation's scope chain (`LaneStack::with_chain`), outermost
    /// first, which no `with` statement has entered while none is (`Vm::with_scope_entered`).
    pub chain: WithChain,
    /// The activation's register file, which its environment window follows.
    pub registers: Registers,
    /// The first of the window's locals, which the activation's `Function::locals` fill.
    pub locals: *mut Value,
    pub local_count: usize,
    /// The values the activation kept after its locals (an environment window's `argc`), which the
    /// `arguments` marker answers from; 0 where none is kept.
    pub kept: u16,
}

/// The state every compiled function receives. Field offsets are the ABI
/// compiled code loads from.
#[repr(C)]
pub struct CallContext {
    /// Every field compiled code loads, at its `CallContextHead` offset (`CALL_CONTEXT_ADAPTER_PAYLOAD`).
    pub head: CallContextFields,
    // Fields below are the VM's, never read by the stencils; the last one, `wasm_gc_records`, is read by the
    // u-jit's emitted code at its `offset_of!`, and is last so the offsets above stay where the stencils hold them.
    /// Borrowed only during a running entry; a non-reentrant region may prove unique ownership.
    pub interrupt_owner: *const crate::ExecutionInterrupt,
    /// The record of the instance this context is in (`InstanceContext`), whose words the fields
    /// it shares by name hold (`SWITCHED`): what a mirror row's instance is compared with.
    pub instance: *const InstanceContext,
    /// The VM's roots for the instances native code enters beyond this one.
    pub native_roots: *mut NativeRoots,
    /// The VM's `memory_grow_callout`: (context, pages) -> the size before in pages, or -1.
    /// A stitched `memory.grow` row calls it (`CONTEXT_MEMORY_GROW`).
    pub memory_grow: usize,
    /// The base of the Wasm GC record range (`Heap::wasm_gc_record_base`), zero until it is reserved. The
    /// u-jit's array reads take an element's slot from the record at `base + id * record size`, and call
    /// the `field_slot` callout where it is zero. Read by the u-jit's emitted code, not the stencils.
    pub wasm_gc_records: usize,
}

/// The values native code keeps alive across a call that can collect: the environments of the
/// instances it is running in beyond its own (`wasm_instance_switch`), and the reference registers
/// of the compiled frames it runs (`wasm_roots`), which no frame or table need hold.
///
/// The slots are a heap buffer of `capacity` values, owned by the record and freed with it. Code
/// reads the buffer's base from `SLOTS` and the depth from `DEPTH`, and checks `CAPACITY` before it
/// pushes.
#[repr(C)]
pub struct NativeRoots {
    pub depth: u64,
    pub capacity: u64,
    pub slots: *mut Value,
}

/// The ABI prefix of a call context, with the runtime's own field types (`staged::record_heads`).
pub type CallContextFields = CallContextHead<
    Value,
    CompiledProgram,
    crate::heap::TableWords,
    ReferenceCallSiteDiagnostics,
    ProgramId,
    Option<Raised>,
>;

/// Lane state that handlers read rarely; the hot state travels in handler
/// arguments so it stays in machine registers across dispatches. Its fields keep their
/// declared order: a plain call saves and restores `this`, `env` and `capture` together
/// (`LanePlainEntry`), so they stay adjacent, and the Wasm tier's rarely read counters
/// come last.
#[repr(C)]
pub struct LaneContext {
    pub binding: LaneBinding,
    pub vm: *mut Vm,
    /// The executing program, which every inline call stays within.
    pub code: *const ResidualProgram,
    pub program: ProgramId,
    /// What the run starts from: the VM frame it runs, or a job's frame in its record
    /// (`LaneRoot`). The registers and the view of the function the lane runs follow.
    pub root: LaneRoot,
    pub registers: Registers,
    pub base: Ip,
    /// The general loop's pending inline calls, which lane calls extend and
    /// lane returns complete exactly as the general loop would.
    pub pending: *mut Vec<PendingGeneralCall>,
    /// The general loop's executing program, which a materialized call into another
    /// program sets aside in its pending call as the loop's own push does.
    pub executing: *mut crate::vm::dispatch_frame::ExecutingProgram,
    /// The program's lane views by function, which a call reads when its
    /// callee's view is derived.
    pub views: *const [crate::vm::program_store::LaneViewCell],
    /// The program's constants, which constant operands index. A program's lane views are
    /// derived from its constants and replaced with them, so they hold for the run.
    pub constants: *const [Value],
    /// Lane calls and returns manage activations: the interpreter runs a
    /// Wasm program in a loop that allows inline calls. A compiled callee
    /// runs from the general path, which raises its traps.
    pub inline_calls: bool,
    /// The view handlers start from when the lane loop dispatches.
    pub memory: MemoryView,
    /// The last memory binding resolved in this lane run and its view. No
    /// lane instruction grows memory or runs host code, so a binding's view
    /// holds for the whole run; calls and returns within one instance reuse
    /// it instead of resolving the binding again.
    pub resolved: (Value, MemoryView),
    /// JavaScript calls may activate their callees without frames: the general loop
    /// would push them in place (`Vm::user_call_activation`).
    pub script_calls: bool,
    /// `new` may activate its callee without a frame too: the run's frame is an ordinary
    /// body, from which the general loop pushes constructions (`Vm::inline_construct_target`).
    pub script_constructs: bool,
    /// Whether a compiled tier may run (`Vm::tier_may_run`), decided once when the run starts: the
    /// execution mode, memory policy and JIT mode hold for the whole run, so a call reads this
    /// instead of asking the policy again.
    pub tiers_run: bool,
    /// Whether the run's program has a loaded ahead-of-time image, which is what a body call's rebind of
    /// an image record serves (`proven_callees::rebind_body_call`). Decided once when the run starts: a
    /// program with no image has no record to rebind, so its calls skip the rebind.
    pub ahead_rebinds: bool,
    /// Whether a return completes a script frame the run entered from a Wasm export
    /// (`lane_return_script_frame`): script calls on and inline calls off, kept by
    /// `lane_set_script_calls`, which every switch of the two makes after setting
    /// `inline_calls`. A return reads this one flag.
    pub returns_script_frame: bool,
    /// The running activation's `this`, or `DELETED` when the frame's binding decides
    /// it (`Vm::current_this`).
    /// The instance environment of the Wasm activations above a JavaScript call of an export
    /// (`ActivationKind::WasmEntry`), or `DELETED` where the frame's environment is the
    /// instance's (`instance_env_in_lane`).
    pub instance: Value,
    /// Where this run found the environment storage its reads go through (`LaneWalks`).
    pub walks: LaneWalks,
    /// The Wasm table and signature state this run found (`WasmRunTable`).
    pub wasm_table: WasmRunTable,
    /// Backward jumps left before the running Wasm function is credited with an
    /// interpreter entry's worth of loop work (`TIERS.wasm.backedges_per_entry`), or `None`
    /// when this run's code earns none (`Vm::credits_backedges_in_lane`). A crediting run keeps
    /// its floor raised, so every backward jump reaches `safepoint_at`, which counts: the
    /// handlers stay as they are.
    pub backedges_left: Option<u32>,
    /// The accumulator the lane loop dispatches its next record with: the one a safepoint
    /// jump carried to its target (`safepoint_at`), else none.
    pub resumed_acc: Slot<Value>,
    /// Where a lane body's call left the lane and how it continues (`CalleeLeave`).
    pub callee: CalleeLeave,
    /// What this run proved about the storage of the arrays its loops index
    /// (`ArrayStorageProofs`), which the proved element records read
    /// (`specialize_proved_arrays`). The heap retires them at any change that could falsify
    /// one; a nested run retires them on entry, and they end with the run.
    pub proofs: crate::heap::ArrayStorageProofs,
    /// The run's floor cell (`lane_floor`), which a JavaScript safepoint reads from here
    /// (`script_below_floor`).
    pub floor: *const std::sync::atomic::AtomicUsize,
    /// Backward jumps left before one reaches `safepoint_at` (`script_fuel_out`), which
    /// credits the work clock and refills it; zero while the floor is raised at entry or a
    /// collection is due (`note_allocation`), so every backward jump reaches it.
    pub fuel: u32,
    /// Whether that callee left the lane because it has no body yet and is still warming
    /// toward one (`body_activate_in_lane`): its caller's leave says nothing of the caller's own
    /// specialization (`leave_counts_in_lane`).
    pub callee_warming: bool,
    /// The leaf call whose records run (`script_call_leaf_prove_miss`), which holds what its
    /// activation would until its return or materialization; `NO_LEAF_CALL` for none.
    pub leaf: LeafCall,
    /// The dispatch payload of the native loop region running on this activation, zero for none
    /// (`region_payload_in_lane`): the heap bases a call it makes may move are reloaded there too
    /// (`region_call_in_lane`).
    pub region_payload: usize,
    /// The `CallCode` of the native loop region running on this activation, zero for none: a call its
    /// direct row missed rebinds the row's record there (`rebind_region_call`).
    pub region_calls: usize,
}

/// Where a lane run found the environment storage its reads go through, each found once
/// per run and reused while it holds.
#[repr(C)]
pub struct LaneWalks {
    /// The last outer capture walk an activation read through (`Reads::of_captures`).
    /// One walk measured better than one per depth parity on closure-heavy code.
    pub outer: OuterWalk,
    /// The last walk a root binding read took (`lane_root_slots`): from the running
    /// activation's environment word, or its frame's, out to the root environment's slots.
    pub root_walk: OuterWalk,
    /// The storage of the environment a frame run's captured locals live in, once a local
    /// access found it (`frame_storage_in_lane`).
    pub frame_storage: FrameStorage,
    /// The instance environment the run's Wasm bindings last read and its dense slot storage
    /// (`wasm_instance_slot`), found this run as `frame_storage` is.
    pub instance_slots: (Value, *const usize),
    /// The last outer capture a store wrote through (`outer_capture_store`): the slots of a
    /// function environment that admits every direct store, whose barrier the store took once.
    pub outer_store: OuterWalk,
}

/// The Wasm table and signature state a lane run found for its running instance.
#[repr(C)]
pub struct WasmRunTable {
    /// The row of the last indirect target the lane made (`IndirectSlot`), which the reference
    /// call right after it reads its callee from.
    pub indirect: IndirectSlot,
    /// The running instance's record address, cached for the environment (its bits) and program
    /// it was found for (`wasm_calls::running_instance_address`); 0 where the environment has no record.
    pub instance_address: (u64, ProgramId, usize),
    /// The running program's Wasm signature pool, shared with the program, for the program it is
    /// held for (`lane_signatures`): an indirect target reads its expected canonical from it.
    pub signatures: (ProgramId, Option<std::rc::Rc<crate::wasm::WasmSignatures>>),
}

/// Where a lane body's call left the lane, and the record and accumulator it continues with.
#[repr(C)]
pub struct CalleeLeave {
    /// The record a lane body's native call left the lane to continue at, one of the callee's
    /// records in the activation it made (`body_call_helper`), and the accumulator that record reads.
    pub callee_resume: Ip,
    /// The record the lane driver enters the callee at, where a lane body's call leaves to the driver: the
    /// activation's own entry (`view.start()`, its tier prologue, for a plain call), which an interpreted
    /// call continues at. A loop region's leave continues at `callee_resume` instead.
    pub callee_entry: Ip,
    pub callee_acc: Value,
    /// The call a lane body's helper decoded last (`BodyCall::at`): its program, function, record and
    /// form, which the run's code fixes, so a loop's repeated call or construction decodes
    /// its instruction once per run.
    pub body_site: Option<(*const ResidualProgram, u32, u64, crate::staged::Invocation)>,
    /// The call record whose caller's late calls last counted past the threshold
    /// (`lane_note_late_call`), which counts nothing more for it in this run.
    pub late_settled: Ip,
}

impl CallerView for WindowScope {
    fn program(&self) -> ProgramId {
        self.program
    }

    fn function(&self) -> u32 {
        self.function
    }

    fn this(&self) -> Value {
        self.this
    }

    fn environment(&self) -> Value {
        self.env
    }

    fn owns_environment(&self) -> bool {
        self.captured
    }

    fn binding_site(&self) -> Option<u32> {
        self.site
    }

    fn held_bindings(&self) -> &[(Atom, Value)] {
        self.record_bindings().unwrap_or(&[])
    }

    fn scope_chain<'a>(&'a self, _entered: &'a [Value]) -> &'a [Value] {
        &self.chain
    }
}

impl NativeRoots {
    #[inline]
    pub fn new() -> Box<Self> {
        // Zeroed words, not `Value::UNDEFINED`, in a mapping of their own: untouched zero pages,
        // so the buffer costs memory only as deep as roots are ever pushed. (A zeroed allocation
        // below the allocator's mapping threshold is written zero byte by byte on a worker thread's
        // arena: 512 KiB set and faulted at every VM's start.) Only `..depth` is read, and every
        // slot there was written first.
        const _: () = assert!(
            size_of::<Value>() == size_of::<u64>() && align_of::<Value>() == align_of::<u64>()
        );
        let slots = super::site_table::storage::map_zeroed(NATIVE_ROOT_CAPACITY * size_of::<u64>());
        Box::new(Self {
            depth: 0,
            capacity: NATIVE_ROOT_CAPACITY as u64,
            slots: slots.as_ptr().cast::<Value>(),
        })
    }

    /// The environments held now: the roots of a collection.
    #[inline]
    pub fn live(&self) -> &[Value] {
        // SAFETY: `slots` is the buffer `new` leaked, of `capacity` values, and every push keeps
        // `depth` within it (`CAPACITY` checks).
        unsafe { std::slice::from_raw_parts(self.slots, self.depth as usize) }
    }
}

impl WindowScope {
    /// The dynamic bindings the activation's record holds, until a closure's environment takes
    /// them over (`captured`); none for an activation without a record.
    #[inline]
    pub fn record_bindings_mut(&mut self) -> Option<&mut Vec<(Atom, Value)>> {
        // SAFETY: the record is the running activation's own, which nothing else accesses.
        (!self.captured && !self.record.is_null())
            .then(|| unsafe { (*self.record).dynamic_bindings_mut() })
    }

    /// `record_bindings_mut`, read only.
    #[inline]
    pub fn record_bindings(&self) -> Option<&[(Atom, Value)]> {
        // SAFETY: as `record_bindings_mut`.
        (!self.captured && !self.record.is_null())
            .then(|| unsafe { (*self.record).dynamic_bindings() })
    }

    /// The window's locals.
    #[inline]
    pub fn locals(&self) -> &[Value] {
        // SAFETY: the window holds `Function::locals` locals after its entries, which nothing
        // else accesses while a step of the activation runs.
        unsafe { std::slice::from_raw_parts(self.locals, self.local_count) }
    }

    /// The window's locals, to write.
    #[inline]
    pub fn locals_mut(&mut self) -> &mut [Value] {
        // SAFETY: as `locals`.
        unsafe { std::slice::from_raw_parts_mut(self.locals, self.local_count) }
    }

    /// The register file's `register`.
    #[inline]
    pub fn register(&self, register: u16) -> Value {
        self.registers.get(register)
    }

    #[inline]
    pub fn set_register(&self, register: u16, value: Value) {
        self.registers.set(register, value);
    }

    /// Replaces the binding site the activation's accesses are at, which `site` names.
    #[inline]
    pub fn replace_site(&mut self, site: Option<u32>) -> Option<u32> {
        std::mem::replace(&mut self.site, site)
    }
}

/// How many roots native code may hold at once. A push past it traps `CallStackExhausted` (for a
/// compiled frame) or leaves through the VM (for an instance switch), which roots its own.
pub const NATIVE_ROOT_CAPACITY: usize = 65536;

impl std::ops::Deref for CallContext {
    type Target = CallContextFields;
    #[inline(always)]
    fn deref(&self) -> &CallContextFields {
        &self.head
    }
}

impl std::ops::DerefMut for CallContext {
    #[inline(always)]
    fn deref_mut(&mut self) -> &mut CallContextFields {
        &mut self.head
    }
}

impl Drop for NativeRoots {
    fn drop(&mut self) {
        // SAFETY: `slots` is the mapping `new` made, of `capacity` values, and nothing else owns it.
        unsafe {
            super::site_table::storage::unmap(
                std::ptr::NonNull::new_unchecked(self.slots.cast::<u8>()),
                self.capacity as usize * size_of::<u64>(),
            );
        }
    }
}

unsafe impl Send for NativeRoots {}

impl InstructionField {
    #[inline]
    pub const fn accumulator(self) -> u8 {
        match self {
            Self::A => ACC_A,
            Self::B => ACC_B,
            Self::C => ACC_C,
        }
    }
}

pub const WIDEST_DIRECT_ACCESS: usize = size_of::<u64>();

pub const ACC_A: u8 = 1;

pub const ACC_B: u8 = 2;

pub const ACC_C: u8 = 3;
