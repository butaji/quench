//! On-stack replacement: compiled OSR regions, their facts, exits, resume tables and diagnostics.

use super::*;

/// Where a body lives: its region and its byte offset there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    pub region: u32,
    pub offset: u32,
}

/// One step of a run: the entry of a register into the bank, a record's staged row, or the
/// computation of a record no staged row answers. A step that may leave names its record (`at`,
/// from the run's first) and the registers boxed first.
#[derive(Clone, Copy)]
pub enum Step {
    Unbox {
        register: u16,
        at: u32,
        leave: Leave,
    },
    /// The staged row `rows[op]` of the record `at`.
    Row { op: u32, at: u32, leave: Leave },
    /// A SIMD operator with an i32 result, which no staged row answers: its kernel's bits.
    Lanes {
        kernel: &'static SimdKernel,
        lane: u8,
        a: u16,
        b: Place,
        c: Option<Place>,
    },
    /// A whole-vector copy of a bank register, which no staged row answers.
    VectorMove { a: u16, b: u16 },
    /// A constant written to its register's slot where a slot read or liveness needs it.
    Constant { a: u16, value: Value },
    /// A v128 constant, which no staged row answers.
    VectorConstant { a: u16, bits: u128 },
    /// A v128 load of the memory in `address`, which no staged row answers.
    Load {
        a: u16,
        address: u16,
        at: u32,
        leave: Leave,
    },
    /// A v128 store to the memory in `address`, which no staged row answers.
    Store {
        value: u16,
        address: u16,
        at: u32,
        leave: Leave,
    },
}

/// A record's staged operation, decoded once when the region is built (`Operation::decode`).
pub type Row = crate::staged::Operation<u64, ()>;

/// The registers boxed where the run leaves its record: a range of `VectorRegion::spills`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Leave {
    pub start: u32,
    pub end: u32,
}

/// An array a region indexes, by its register; `written` when the region stores into it.
/// The array is the register's value at entry, or, with `field`, the value of that cached
/// field (`LoopRegion::fields`), which the field's one `GetField` in the region writes to
/// the register.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArrayUse {
    pub register: Register,
    pub written: bool,
    pub field: Option<usize>,
}

/// How a leave inside a function-bound frame recovers: restart the call, which ran no
/// effect yet, or materialize the callee's exact activation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallRecovery {
    RestartCall,
    Materialize,
}

/// A native OSR region published by the shared compiler. Its lowerer is private to this
/// module; lanes only ask the region to run and inspect its exact-PC widening result.
pub struct CompiledOsrRegion {
    pub code: CodeMemory,
    pub entry: BodyEntry,
    pub facts: OsrFacts,
    pub crossing: Crossing,
    /// Where a run may re-enter the code mid-region (stencil regions only).
    pub resumes: ResumeTable,
    /// What its code owns of its calls: the callees it runs as their own rows, whose registers
    /// follow the activation's (`CallCode`).
    pub calls: CallCode,
    /// The dispatch the region's runs reuse (`Crossing::General`): its last run's, put back as the
    /// run returns, so an entry rebinds the words that change between runs instead of building
    /// the dispatch again (`JsStepDispatch::rebind_region`). A run entered while another of the
    /// region runs finds none here and builds its own.
    pub parked: std::cell::Cell<Option<Box<JsStepDispatch>>>,
    /// Whether the region has parked its dispatch (`parked`).
    pub made: std::cell::Cell<bool>,
    /// Whether the region's instructions call, which decides how its captures bind
    /// (`osr_lane::bind_captures`): found at its first run, not rescanned at each.
    pub region_calls: std::cell::OnceCell<bool>,
    /// The dense capture copy a run of a region that reads its captures from the entry points
    /// the dispatch at (`osr_lane::bind_captures`), kept between runs so an entry fills it in
    /// place instead of allocating it. A run entered while another runs takes an empty one.
    pub dense: std::cell::Cell<Vec<crate::Value>>,
    /// What the parked dispatch was last fully bound for (`EntryStamp`): an entry that finds
    /// the same rebinds only the words a run changes (`JsStepDispatch::rewarm_region`).
    pub stamp: std::cell::Cell<Option<EntryStamp>>,
}

/// What a leave is and the values it stores (`Lowering::inlined_stores`, the emitter's own
/// query, which a leave inside an inlined frame stores and no other).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ExitSig {
    pub kind: ExitKind,
    pub live: Box<[LiveValue]>,
}

/// One leave of a unit: its sig, its place, its dense site id, the first unit PC that leaves there, and its missing fact.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExitSite {
    /// The leave's word (`LaneExit::word`, read back by `decode`), the table's key; not a `LaneExit`, three words wide.
    pub word: u64,
    pub sig: u32,
    pub id: u32,
    pub unit_pc: u32,
    pub fact: ExitFact,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldStore {
    /// `this`, or a register the region never writes.
    pub receiver: FieldReceiver,
    pub atom: crate::bytecode::Atom,
    pub cache_site: u16,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ForOfTest {
    /// `JumpFalse` to the `value` read, past a `Jump` out of the loop.
    Emitted,
    /// `JumpTrue` out of the loop, the `value` read after it.
    Threaded,
}

#[derive(Clone, Copy)]
pub struct IdentityBranch {
    pub register: Register,
}

/// A scalar or vector operand of a lane operator.
#[derive(Clone, Copy, Debug)]
pub enum Place {
    Bank(u16),
    I32(u16),
}

/// Where a region's code can be re-entered: the resume thunk and, sorted by PC, each stub.
pub struct ResumeTable {
    pub thunk: u32,
    pub pcs: Box<[u32]>,
    pub offsets: Box<[u32]>,
}

/// What a run of a region builds around its code.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Crossing {
    /// A loop region's activation, dispatch and views.
    General,
    /// A stencil region that reads the heap: the activation and dispatch, without the views.
    Lean,
    /// A stencil region that reads no heap row: a payload of the entry record's address only (`run_bare`).
    Bare,
}

/// The registers the interpreter may read resuming at each row, one set per row, flat.
pub struct Live {
    pub words: usize,
    pub bits: Vec<u64>,
}

/// What a region's code relies on beyond its entry guards: the exits that widen a value,
/// and the facts its own-field descriptors embed, which retire it when they change.
pub struct OsrFacts {
    /// Shape IDs the code embeds, the receiver's included. Shape compaction retires this code
    /// through its lane view before execution can resume with remapped IDs.
    pub shape_dependencies: Vec<u32>,
    /// Holder shapes: their layout is read without the receiver-shape guard, so their
    /// departure discards the compile.
    pub departure_shapes: Vec<u32>,
    pub slot_dependencies: Vec<crate::code_dependencies::SlotDependency>,
    /// The heap identities the code names (a call's callee), which its publication keeps alive.
    pub roots: crate::folded_roots::FoldedRoots,
    /// The Stable facts a BaseJIT region folded: atoms its stores run in place for, which no method
    /// cache names (a cache naming one retires it, `MethodCacheAtoms::name`), and the global cells
    /// that hold the callees it inlines.
    pub stable: StableFacts,
    /// What the callees its calls name depend on (`LaneDependencies::of`).
    pub calls: LaneDependencies,
}

/// Where an inlining region's PC comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The caller's instruction at this PC.
    Caller(u32),
    /// The instruction at `pc` of `frame`'s callee.
    Inlined { frame: u16, pc: u32 },
    /// No instruction: a jump leaving the region, which the caller continues at this PC.
    Leave(u32),
}

/// One operand of a word node: an earlier word node's words (its position), a scalar, or a
/// column another operation wrote.
#[derive(Clone, Copy)]
pub enum WordSource {
    Word(usize),
    Scalar(u8),
    Column(u16),
}

/// A value a leave stores: its unit register and where the leave stores it. Every stored
/// value is stored tagged, so no representation is recorded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LiveValue {
    pub slot: u16,
    pub source: Source,
}

/// Where a live value is when its leave happens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    /// An inlined callee's register, which the leave stores to this slot of the entry's
    /// scratch window (`BodyRunContext::scratch`).
    Scratch(u16),
}

#[derive(Debug, Default)]
pub struct OsrDiagnostics {
    pub plain_backward_jump_sites: usize,
    pub admitted_sites: usize,
    pub promotion_only_sites: usize,
    pub compile_attempts: u64,
    pub compile_successes: u64,
    pub currently_compiled_sites: usize,
    pub native_entry_attempts: u64,
    pub native_region_runs: u64,
    pub tier_ups: u64,
    pub body_runs: u64,
    pub entry_guard_misses: u64,
    pub exits: u64,
    pub widenings: u64,
    /// The attempts that entered no region code, by why, over all sites.
    pub declines: [u64; RegionDecline::COUNT],
    pub analysis_rejections: Vec<(RegionRejection, usize)>,
    pub sites: Vec<OsrSiteDiagnostics>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OsrSiteDiagnostics {
    pub header_pc: u32,
    pub backedge_pc: u32,
    pub status: OsrSiteStatus,
    pub failure: Option<RegionAnalysisFailure>,
    pub admitted: bool,
    pub deferred_call: bool,
    pub tier_threshold_reached: bool,
    pub lane_backedge_count: u64,
    pub analysis_rejection: Option<RegionRejection>,
    pub call_boundary_pcs: Vec<u32>,
    pub compile_attempts: u64,
    pub compile_successes: u64,
    pub native_entry_attempts: u64,
    pub native_region_runs: u64,
    pub entry_guard_misses: u64,
    pub exits: u64,
    pub widenings: u64,
    /// The attempts that entered no region code, by why.
    pub declines: [u64; RegionDecline::COUNT],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OsrSiteStatus {
    Admitted,
    CallBoundary,
    PromotionOnly,
    Rejected,
}

/// How a job's lane run ended (`Vm::run_lane_job`).
pub enum JobEnd {
    /// The activation returned the value: its owner is finished.
    Returned(Value),
    /// The activation awaited the value in the lane, its owner holding the frame and the
    /// await's reactions the job's to attach, or a sync generator's root yielded it, its record
    /// suspended.
    Suspended(Value),
    /// An async generator's root yielded the value in the lane: its frame parked in its record,
    /// the yield awaits the value before it settles the request (`Vm::async_generator_yield`).
    Yielded(Value),
    /// The activation raised an exception no handler of it covers, which ended it in its owner
    /// (`raised_windows`): the promise or request the job settles rejects with the error.
    Threw(JsError),
    /// The lane left the activation to the general path, or did not lay its function out as a
    /// window (`Vm::run_job`), which ran the VM frame the activation became: the bottom one
    /// stays on the frame stack, with this outcome.
    Frames(Result<FrameOutcome, JsError>),
}

impl OsrFacts {
    /// Releases the capacity its vectors hold past their length, before the region is published.
    #[inline]
    pub fn trim(&mut self) {
        self.shape_dependencies.shrink_to_fit();
        self.departure_shapes.shrink_to_fit();
        self.slot_dependencies.shrink_to_fit();
        self.calls.trim();
    }

    /// Subscribes `code` to the facts; whether all hold. A receiver shape is guarded at each
    /// field use, so only a holder shape's departure discards it; a receiver shape ID still
    /// retires it at compaction (`shape_dependencies`).
    #[inline]
    pub fn subscribe(
        &self,
        code: &Rc<dyn crate::code_dependencies::DependentCode>,
        facts: &mut crate::vm::tier_queries::FactWatch<'_>,
    ) -> bool {
        self.departure_shapes
            .iter()
            .all(|shape| facts.subscribe_shape(*shape, code))
            && self
                .slot_dependencies
                .iter()
                .all(|dependency| facts.subscribe_slot_observation(*dependency, code))
            && self.calls.subscribe(&self.stable, code, facts)
    }

    /// The programs whose root constants the region's calls fold (`LaneDependencies::root_programs`),
    /// which its code subscribes to (`ProgramStore::subscribe_root_constants`).
    #[inline]
    pub fn root_programs(&self) -> Vec<crate::vm::program_store::ProgramId> {
        self.calls.root_programs(&self.stable)
    }
}

/// The images of each program stored while recording (`start_recording`); the entry may run
/// on a worker thread, so this is process-wide. It holds the lowered images alone: a linked
/// image belongs to the VM (and thread) that loaded it.
pub static RECORDED: std::sync::Mutex<Option<Recording>> = std::sync::Mutex::new(None);

/// A recording: the lowering that started it, which only a build links, and its images.
pub struct Recording {
    pub lower: fn(&ResidualProgram) -> Result<AheadImages, String>,
    /// The lowering of a Wasm program, from its module's binding types.
    pub lower_wasm: fn(
        &Vm,
        ProgramId,
        &ResidualProgram,
        &[crate::WasmBindingType],
    ) -> Result<AheadImages, String>,
    pub images: Vec<AotImage>,
}

pub fn recorded() -> std::sync::MutexGuard<'static, Option<Recording>> {
    RECORDED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The halves of a cell's counters word.
pub const EVIDENCE: Evidence = Evidence {
    half_bits: u32::BITS,
};

/// The layout of the counters word: `half_bits` wide leaves, then completions.
pub struct Evidence {
    pub half_bits: u32,
}

impl Evidence {
    #[inline]
    pub const fn half_mask(&self) -> u64 {
        (1 << self.half_bits) - 1
    }
}

/// The recovery space the stub's cell names: no body, nothing to recover.
pub static NO_RECOVERY: LaneRecoverySpace = LaneRecoverySpace {
    values: 0,
    activations: 0,
};
