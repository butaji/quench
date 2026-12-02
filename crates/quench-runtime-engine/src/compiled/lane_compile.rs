//! A lane body's two halves: planning, which reads the VM (call targets, field proofs, direct
//! callees) and lowers the unit, and code generation, which reads nothing of it. The plan
//! keeps everything the method holds but its code, so code generation may run on the code
//! generator's thread (`jit_backend::OffThread`) while the program runs on.

use super::*;
#[path = "lane_compile/helpers.rs"]
mod helpers;

#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::vm::program_store::lane_publication::LaneKey;

type LaneCode = Result<image::LaneImage, super::jit_backend::NativeCompileRejection>;
pub(crate) use super::lane_method::{LaneMethodFacts, finish_lane_method};
#[path = "lane_compile/image.rs"]
pub(crate) mod image;

/// A lowered lane body: the method it becomes once its code exists.
pub(crate) struct LanePlan {
    pub(crate) unit: lane_unit::Unit,
    pub(crate) lowered: lane_region::LoweredLane,
    pub(crate) fields: Vec<Option<Vec<NativeFieldLoad>>>,
    pub(crate) direct: Box<[DirectCallee]>,
    /// Whether every call of it that has run is inlined or direct (`LaneMethod::closed`).
    pub(crate) closed: bool,
    pub(crate) function: u32,
    /// The word its publication sets when one of its Stable facts changes.
    pub(crate) invalidation: quench_runtime::code_dependencies::Invalidation,
    /// The callee instructions its unit inlined at most (`lane_unit::with_budget`).
    pub(crate) budget: usize,
    /// The thresholds of the VM that planned it, which its publication reads (`amortizes_entry`).
    pub(crate) tiers: &'static Tiers,
}

/// The VM's facts a lane body's lowering may ask (`OnlineFacts`), answered when it is planned for
/// the identities, shapes and naming sites its unit names: the constructors its global reads
/// and frames name (`Vm::instanceof_fact`), the shapes its field loads prove
/// (`Vm::shape_is_stable`), and its `SetFunctionName` sites (`Vm::native_function_name`). A
/// question outside them answers that no fact holds, which folds less and stays exact.
#[derive(Clone, Default, PartialEq)]
pub(crate) struct FactTables {
    instanceofs: std::collections::BTreeMap<u64, quench_runtime::code_dependencies::InstanceofFact>,
    stable_shapes: std::collections::BTreeSet<u32>,
    names: std::collections::BTreeMap<
        (u16, Atom),
        (quench_runtime::staged::add_plan::Transition, u64),
    >,
    /// The own members of constant-marked objects the VM holds, by atom (`Vm::own_constants`).
    own_constants: std::collections::BTreeMap<Atom, OwnConstant>,
    /// By (function, PC) of each construction of the unit, the scalar plan its callee builds by
    /// (`OnlineFacts::construct_plans`).
    construct_plans: std::collections::BTreeMap<(u32, u32), ScalarConstructPlan>,
    /// The capture reads of the unit's own instructions that reach the program root's environment
    /// at a slot the root writes once, by PC, with the function each holds now (`root_constants`).
    root_constants: std::collections::BTreeMap<usize, Value>,
    /// The program those root constants belong to: the active one (`Vm::root_slot_written_once`).
    root_program: quench_runtime::vm::program_store::ProgramId,
}

/// The program a lowering reads: the running one, on the program's thread, or a copy of it that
/// shares nothing with it (`ResidualProgram::detached`), on the code generator's.
pub(crate) enum LoweringProgram<'p> {
    #[cfg_attr(not(test), allow(dead_code))]
    Running(&'p ResidualProgram),
    Detached(quench_runtime::bytecode::DetachedProgram),
}

impl std::ops::Deref for LoweringProgram<'_> {
    type Target = ResidualProgram;
    fn deref(&self) -> &ResidualProgram {
        match self {
            Self::Running(program) => program,
            Self::Detached(program) => program,
        }
    }
}

/// Everything a lane body's lowering reads, owned: it reads nothing of the VM, so it runs where
/// its program does (`LoweringProgram`), on the program's thread or the code generator's.
pub(crate) struct LoweringJob<'p> {
    program: LoweringProgram<'p>,
    function: u32,
    unit: lane_unit::Unit,
    fields: Vec<Option<Vec<NativeFieldLoad>>>,
    global_reads: quench_runtime::vm::global_facts::GlobalReads,
    /// Its direct calls, by unit PC: pointers into the plan's `direct`, which its code names
    /// as descriptors, so the plan outlives the job (`PendingLaneMethod`'s drop waits for it).
    direct_sites: lane_region::DirectSites,
    frame_captures: Vec<(usize, usize)>,
    helpers: LaneHelpers,
    /// The VM's static facts (`Vm::vm_facts`); its online ones are the fields below.
    facts: VmFacts<'static>,
    method_cache_atoms: quench_runtime::vm::method_cache::AtomBits,
    invalidation: usize,
    constants: Vec<Value>,
    tables: FactTables,
    leaves: Vec<usize>,
    number_reads: Vec<super::facts::ObservedRead>,
    entry: Option<usize>,
    views: quench_runtime::vm::engine_types::ElementViews, // Its loop arrays' view (`body_views`).
}

impl LoweringJob<'_> {
    /// The lowered body, `None` where it does not lower.
    pub(crate) fn run(&self) -> Option<lane_region::LoweredLane> {
        let instanceofs = |constructor: Value| self.tables.instanceof(constructor);
        let names = |site: u16, atom| self.tables.name(site, atom);
        let shape_stable = |shape: u32| self.tables.shape_stable(shape);
        let own_constant = |atom: Atom| self.tables.own_constant(atom);
        let root_constant = |pc: usize| self.tables.root_constant(pc);
        let construct_plans = |function: u32, pc: u32| self.tables.construct_plan(function, pc);
        let facts = VmFacts {
            online: Some(OnlineFacts {
                method_cache_atoms: &self.method_cache_atoms,
                invalidation: self.invalidation,
                constants: &self.constants,
                instanceofs: &instanceofs,
                shape_stable: &shape_stable,
                names: Some(&names),
                own_constant: &own_constant,
                root_constant: &root_constant,
            }),
            construct_plans: Some(&construct_plans),
            ..self.facts
        };
        let admitted = self.admit_body()?;
        lane_region::lower_body(lane_region::BodyRequest {
            program: &self.program,
            function_id: self.function,
            unit: &self.unit,
            helpers: self.helpers,
            fields: &self.fields,
            global_reads: &self.global_reads,
            vm: facts,
            generic: &self.leaves,
            direct: &self.direct_sites,
            frame_captures: &self.frame_captures,
            entry: self.entry,
            number_reads: &self.number_reads,
            views: self.views,
            admitted,
        })
    }
}

/// A plan whose code compiles on the code generator's thread. It holds while the facts it
/// took hold, under the lifecycle the published method has: `watch` subscribes to its slot
/// types and Stable facts from the plan on, a collection that frees a callee it names
/// retires it (`ProgramStore::note_pending_native_calls`), and so does a shape compaction
/// where it names shapes (`retire_named_shapes`). A collection alone leaves it valid: an
/// allocation-heavy loop collects more often than a body compiles.
pub(crate) struct PendingLaneMethod {
    /// Its lowering and code, on the code generator's thread; a drop waits for the lowering,
    /// which reads the plan's direct callees by pointer (`LoweringJob::direct_sites`). First,
    /// so it drops before the plan.
    pub code: super::jit_backend::OffThread<Lowered>,
    pub plan: LanePlan,
    /// The leaves it was planned from (`LaneBodyWork::Start`), which a plan again reuses.
    pub generic: Vec<LaneExit>,
    pub watch: Rc<quench_runtime::code_dependencies::PublishedCode<()>>,
    /// What it compiles from (`LanePlan::key`).
    pub key: LaneKey,
    /// The site its planned size is noted for (`ProgramStore::note_planned_lane_ir`).
    pub site: (u32, u32, Option<u32>),
    /// What the plan took from the VM, which must still hold when its code arrives.
    pub taken: Box<TakenFacts>,
}

/// What a lowering and its code generation came to.
pub(crate) enum Lowered {
    /// Nothing of the unit lowers natively.
    Nothing,
    /// Its IR would make more code than a body may take (`LANE_BODY_MAX_CODE_BYTES`).
    Oversized,
    Compiled {
        lowered: lane_region::LoweredLane,
        ir: usize,
        code: LaneCode,
    },
}

impl Lowered {
    /// Lowers `job` and compiles its code, reporting it under `census`; a plan that may inline
    /// less (`replans`) is not compiled where its IR is oversized.
    fn of(
        job: &LoweringJob<'_>,
        census: Option<Census>,
        replans: bool,
        level: super::jit_backend::CompileLevel,
    ) -> Self {
        let Some(mut lowered) = job.run().filter(|lowered| lowered.region.native != 0) else {
            return Self::Nothing;
        };
        let native = std::mem::replace(&mut lowered.region.function, ir::Function::new());
        let ir = native.dfg.num_insts();
        super::lane_facts::note_lane_compile(
            super::lane_facts::Lowers::Body,
            job.unit.instructions.len(),
            ir,
        );
        if replans
            && ir * lane_region::LANE_BODY_CODE_BYTES_PER_IR
                > crate::compiled::tier_policy::LANE_BODY_MAX_CODE_BYTES
        {
            return Self::Oversized;
        }
        let started = std::time::Instant::now();
        let code = image::compile(native, lowered.scalar.take(), lowered.proven.take(), level);
        if let Some(census) = census {
            eprintln!(
                "{}",
                Census { ir, ..census }.report(
                    started.elapsed(),
                    code.as_ref().map_or(0, |image| image.code.len())
                )
            );
        }
        Self::Compiled { lowered, ir, code }
    }
}

/// What `prepare_lane_plan` read from the VM for a plan.
struct LanePrepared {
    unit: lane_unit::Unit,
    fields: Vec<Option<Vec<NativeFieldLoad>>>,
    global_reads: quench_runtime::vm::global_facts::GlobalReads,
    direct: Box<[DirectCallee]>,
    direct_sites: lane_region::DirectSites,
    closed: bool,
    entry: Option<usize>,
    entry_left: bool,
    left_at: Vec<usize>,
}

/// The VM state a plan lowered under, which its code is published under only where the VM
/// answers the same when the code arrives (`Vm::lowering_holds`): the facts it asked, its global
/// reads, its inlined frames' captures and the leaves its field proofs were read for.
struct TakenFacts {
    tables: FactTables,
    global_reads: quench_runtime::vm::global_facts::GlobalReads,
    frame_captures: Vec<(usize, usize)>,
    left_at: Vec<usize>,
    /// Which direct callees had a summary to type their calls' results by (`DirectCallee::summary`), in `LanePlan::direct`'s order.
    callee_summaries: Vec<bool>,
}

/// What a pending body's compile came to.
enum LaneCompile {
    /// Its code needed more memory than a body may take: plan again from its feedback,
    /// inlining half its budget.
    Replan(Vec<LaneExit>, usize),
    /// Its body lowered (to IR of the size given) and its code compiled; it publishes where
    /// what it took from the VM still holds (`Vm::lowering_holds`).
    Lowered(
        Box<PendingLaneMethod>,
        lane_region::LoweredLane,
        usize,
        image::LaneImage,
    ),
    Done(Option<LaneMethod>),
}

/// What a function's lane body asks of the VM at an entry past its warm-up.
pub(crate) enum LaneBodyWork<'a> {
    /// Plan a body from a predecessor's leaves (`generic`) and start compiling its code, its
    /// inlining budget halved `shrinks` times (`PendingLaneMethod::shrinks`).
    Start {
        generic: &'a [LaneExit],
        shrinks: u8,
        observed: Option<u32>,
        called: bool,
        caller: &'a crate::dispatch_fast::LaneView,
        /// A loop's body: the loop's span and the iterations it has taken, which weigh its
        /// compile (`loop_model::body_taken`) as `observed` entries weigh a function's.
        looped: Option<(u64, u64)>,
        /// The activation's array parameters sampled at entry, with their element type (`loop_tier::sample_array`).
        arrays: &'a [(
            quench_runtime::bytecode::Register,
            quench_runtime::typed_ir::Type,
        )],
    },
    /// Look for the code of the body compiling, for the view that started it (a plan again
    /// after its code was too large starts from it).
    Poll(Box<dyn std::any::Any>, &'a crate::dispatch_fast::LaneView),
}

/// Why a body did not start compiling.
enum Unstarted {
    /// A body published under the same key still holds.
    Installed(Rc<PublishedLaneMethod>),
    /// Not yet worth compiling.
    Unpaid,
    /// A b-jit body serves it better than a u-jit body ever would.
    Base,
    /// Too short for its entries to amortize (`amortizes_entry`), and no body calls it.
    Short,
    Declined,
}

/// Whether a plan goes on to its lowering, from its unit, field proofs and direct callees
/// alone; one that does not records why where the gate's owner reads it.
type PlanGate<'a> =
    dyn Fn(&Vm, &lane_unit::Unit, &dyn std::fmt::Debug, &[DirectCallee]) -> bool + 'a;

/// What the VM did for it.
pub(crate) enum LaneBodyOutcome {
    Compiling(Box<dyn std::any::Any>),
    Published(Rc<PublishedLaneMethod>),
    /// A collection ran while its code compiled: its proofs no longer hold, and it warms again.
    Stale,
    /// Its function has not run long enough to pay for the compile, or callees it would call
    /// directly still warm toward their bodies: it counts on.
    Deferred,
    /// Its function's entries have not yet paid for the compile (`pays_compile`).
    Unpaid,
    /// A b-jit body serves its function better than a u-jit body ever would (`tier_model::Pick::Base`):
    /// the entry stitches one (`Vm::base_body_work`), which needs the entry's parameters.
    Base,
    /// Its unit is too short to amortize an entry and no body calls it: declined until a caller's
    /// compile meets a call to it (`LaneView::demand_body`).
    Short,
    Declined,
}

#[cfg_attr(not(feature = "jit"), allow(unused_imports))]
use crate::compiled::tier_policy::{LANE_BACKTRACKING_MAX_INSTS, REPLAN_BUDGET_DIVISOR};
#[cfg(test)]
#[path = "lane_compile/ahead.rs"]
pub(crate) mod ahead;
use super::admission::{Refusal, refuse};
#[cfg_attr(not(feature = "jit"), allow(unused_imports))]
use lane_facts::{
    Census, amortizes_entry, bind_callees, each_once, entry_pc, numeric_callee,
    numeric_restartable, pays_compile, plan_key, unit_closed, unit_direct_calls, unit_leaves,
};

/// The unit PCs a previous body left at, and whether it left at its entry. A leave at the first
/// instruction is a wrong entry speculation: the next body drops its entry contract
/// (`LaneExit::Entry`) and lowers the instruction as any other.
fn left_places(unit: &lane_unit::Unit, generic: &[LaneExit], first: usize) -> (Vec<usize>, bool) {
    let mut left_at = unit_leaves(unit, generic);
    let entry_left = left_at.contains(&first) || generic.contains(&LaneExit::Entry);
    left_at.retain(|pc| *pc != first);
    (left_at, entry_left)
}

/// A lane body's work (`body_work_in_lane`), the route `jit_routes` installs.
pub(crate) type BodyWork = fn(
    &mut Vm,
    &ResidualProgram,
    u32,
    &dyn Fn(u32, u32) -> Vec<CallTarget>,
    &dyn Fn(u32, u32) -> Option<u64>,
    &dyn Fn(Value) -> (usize, usize),
    &dyn Fn(&Vm) -> Vec<DirectCandidates>,
    LaneBodyWork<'_>,
    Option<u32>,
) -> LaneBodyOutcome;

#[path = "lane_compile/fact_tables.rs"]
mod fact_tables;

#[path = "lane_compile/pending.rs"]
mod pending;

#[path = "lane_compile/planning.rs"]
mod planning;
pub use pending::PendingLaneMethodOps1;
pub use planning::CompiledLanePlanningVm;

use super::admission::CompiledUnit;
#[cfg(feature = "jit")]
use super::jit_backend::CompileLevel;
#[cfg(feature = "jit")]
use super::tier_model::Pick;

/// The arguments of one lane method start (`Vm::start_lane_method_compiled`).
#[cfg(feature = "jit")]
struct LaneInputs<'a> {
    program: &'a ResidualProgram,
    function: u32,
    targets: &'a dyn Fn(u32, u32) -> Vec<CallTarget>,
    trips: &'a dyn Fn(u32, u32) -> Option<u64>,
    captures: &'a dyn Fn(Value) -> (usize, usize),
    direct: &'a [DirectCandidates],
    generic: &'a [LaneExit],
    budget: usize,
    entry: Option<u32>,
    observed: Option<u32>,
    looped: Option<(u64, u64)>,
    called: bool,
    caller: &'a crate::dispatch_fast::LaneView,
    arrays: &'a [(
        quench_runtime::bytecode::Register,
        quench_runtime::typed_ir::Type,
    )],
}

/// The values a lane method start reads before it plans its unit: the site, the body's size,
/// the pick the observed entries price and whether the looped check passes.
#[cfg(feature = "jit")]
struct LaneStart<'a> {
    inputs: LaneInputs<'a>,
    site: (u32, u32, Option<u32>),
    tiers: &'static Tiers,
    estimated: usize,
    recursive: bool,
    others: Vec<u32>,
    pick: Option<Pick>,
    level: CompileLevel,
    looped_taken: bool,
}

/// A body's size before its first plan: `ir_per_bytecode` each, the loop region's measure.
#[cfg(feature = "jit")]
fn own_ir(tiers: &Tiers, bytecodes: u64) -> usize {
    super::lane_facts::unplanned_ir(&tiers.loops, bytecodes)
}

/// The body's size a start plans from: the planned size, else its own bytecodes' (`own_ir`).
#[cfg(feature = "jit")]
fn method_estimate(tiers: &Tiers, inputs: &LaneInputs<'_>, planned: Option<usize>) -> usize {
    // Before its first plan, a body's size is at least its own bytecodes' (`ir_per_bytecode`
    // each, the loop region's measure): inlining only adds to it.
    planned.unwrap_or_else(|| {
        own_ir(
            tiers,
            inputs
                .program
                .function_get(inputs.function as usize)
                .map_or(0, |body| body.code.len()) as u64,
        )
    })
}

/// The pick and the compile level a start's observed entries price (`pays_compile`, `compile_level`).
#[cfg(feature = "jit")]
// HAND-WRITTEN [branches per tier]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
fn method_pick(
    inputs: &LaneInputs<'_>,
    tiers: &Tiers,
    estimated: usize,
    recursive: bool,
    optimize: bool,
    ahead: bool,
) -> (Option<Pick>, CompileLevel) {
    // A function the u-jit gave up on takes the tier below's body (`LaneBodyHistory::base_fallback`).
    let pick = inputs
        .caller
        .tier()
        .history
        .get()
        .base_fallback
        .then_some(Pick::Base);
    match inputs.observed {
        Some(entries) if !optimize && !ahead && pick.is_none() => {
            method_priced(inputs, tiers, entries, estimated, recursive)
        }
        _ => (pick, CompileLevel::run_default()),
    }
}

/// The pick the observed entries price, and the level the pick leaves.
#[cfg(feature = "jit")]
// HAND-WRITTEN [branches per tier]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
fn method_priced(
    inputs: &LaneInputs<'_>,
    tiers: &Tiers,
    entries: u32,
    estimated: usize,
    recursive: bool,
) -> (Option<Pick>, CompileLevel) {
    let ir = estimated;
    let pick = pays_compile(
        tiers,
        inputs.program,
        inputs.function,
        (entries, recursive),
        ir,
        inputs.caller,
        true,
        false,
    );
    let mut level = CompileLevel::run_default();
    if level == CompileLevel::Optimized {
        level = super::admission::compile_level(
            tiers,
            inputs.program,
            inputs.function,
            entries,
            ir,
            inputs.caller,
        );
    }
    (Some(pick), level)
}

/// Whether the looped check passes: a looped attempt's unit is priced by its loop's span.
#[cfg(feature = "jit")]
fn method_looped_taken(
    inputs: &LaneInputs<'_>,
    tiers: &Tiers,
    planned: Option<usize>,
    ahead: bool,
) -> bool {
    ahead
        || inputs.looped.is_none_or(|(span, taken)| {
            taken
                >= super::loop_model::body_taken(
                    tiers,
                    span,
                    planned.unwrap_or_else(|| own_ir(tiers, span)),
                    true,
                )
        })
}

/// The targets a cycle's members do not call into: a member of the cycle is called, not inlined.
#[cfg(feature = "jit")]
fn method_call_targets(start: &LaneStart<'_>, caller: u32, pc: u32) -> Vec<CallTarget> {
    let mut linked = (start.inputs.targets)(caller, pc);
    if !start.others.is_empty() {
        linked.retain(|target| !start.others.contains(&target.function));
    }
    linked
}

/// The functions a lowering reads: its own, its inlined callees' and its direct callees'.
#[cfg(feature = "jit")]
fn lowered_functions(function: u32, unit: &lane_unit::Unit, direct: &[DirectCallee]) -> Vec<u32> {
    std::iter::once(function)
        .chain(unit.frames.iter().map(|frame| frame.target.function))
        .chain(direct.iter().map(|callee| callee.target.function))
        .collect()
}

/// A lowered plan's unit, fields and direct callees (`LanePlan`'s own parts).
#[cfg(feature = "jit")]
struct LaneUnitParts {
    unit: lane_unit::Unit,
    fields: Vec<Option<Vec<NativeFieldLoad>>>,
    direct: Box<[DirectCallee]>,
}

/// The facts a plan takes from its lowering job (`TakenFacts`).
#[cfg(feature = "jit")]
fn method_taken(
    job: &LoweringJob<'_>,
    global_reads: quench_runtime::vm::global_facts::GlobalReads,
    left_at: Vec<usize>,
    direct: &[DirectCallee],
) -> TakenFacts {
    let callee_summaries = direct
        .iter()
        .map(|callee| callee.summary().is_some())
        .collect();
    TakenFacts {
        tables: job.tables.clone(),
        global_reads,
        frame_captures: job.frame_captures.clone(),
        left_at,
        callee_summaries,
    }
}

/// The census of a planned unit, where diagnostics are on.
#[cfg(feature = "jit")]
fn method_census(
    start: &LaneStart<'_>,
    key: &LaneKey,
    unit: &lane_unit::Unit,
    direct: &[DirectCallee],
    closed: bool,
    plan_us: u64,
) -> Census {
    let inputs = &start.inputs;
    Census {
        function: inputs.function,
        osr: inputs.entry.is_some(),
        unit: unit.instructions.len(),
        ir: 0,
        key: key.3,
        generic: inputs.generic.len(),
        direct: direct.len(),
        budget: inputs.budget,
        observed: inputs.observed,
        closed,
        plan_us,
    }
}

/// The plan's compile trace mark (`quench_runtime::trace::CompileMark`), begun before its planning.
#[cfg(feature = "jit")]
fn method_plan_mark(start: &LaneStart<'_>) -> quench_runtime::trace::CompileMark {
    let inputs = &start.inputs;
    quench_runtime::trace::CompileMark::begin(
        "u-jit",
        "plan",
        inputs.function,
        inputs.entry.unwrap_or(0),
        || {
            inputs
                .program
                .function_get(inputs.function as usize)
                .map_or(0, |body| body.instructions().count())
        },
    )
}

/// The body's code, lowered on the code generator's thread (`OffThread::guarded`).
#[cfg(feature = "jit")]
fn lower_body_code(
    (job, census, replans, level, (function, pc, bytecodes)): (
        LoweringJob<'static>,
        Option<Census>,
        bool,
        CompileLevel,
        (u32, u32, usize),
    ),
) -> Lowered {
    let _mark =
        quench_runtime::trace::CompileMark::begin("u-jit", "body", function, pc, || bytecodes);
    Lowered::of(&job, census, replans, level)
}

#[quench_macros::ext(CompiledLaneCompileVm)]
impl Vm {
    #[cfg(feature = "jit")]
    #[allow(clippy::too_many_arguments)]
    fn start_lane_method_compiled(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        targets: &dyn Fn(u32, u32) -> Vec<CallTarget>,
        trips: &dyn Fn(u32, u32) -> Option<u64>,
        captures: &dyn Fn(Value) -> (usize, usize),
        direct: &[DirectCandidates],
        generic: &[LaneExit],
        budget: usize,
        entry: Option<u32>,
        (observed, looped): (Option<u32>, Option<(u64, u64)>),
        called: bool,
        caller: &crate::dispatch_fast::LaneView,
        arrays: &[(
            quench_runtime::bytecode::Register,
            quench_runtime::typed_ir::Type,
        )],
    ) -> Result<PendingLaneMethod, Unstarted> {
        let start = self.method_start(LaneInputs {
            program,
            function,
            targets,
            trips,
            captures,
            direct,
            generic,
            budget,
            entry,
            observed,
            looped,
            called,
            caller,
            arrays,
        });
        let (plan_unit, plan_started, _mark, prepared) = self.method_plan(&start)?;
        self.method_admit(&start, &plan_unit, prepared, plan_started)
    }

    /// The start's derived values. A plan costs the program's own time, as much as its compile
    /// and on its thread: what decides against the compile after planning decides before it,
    /// charging the plan too. A function whose compiles from this entry are spent plans nothing;
    /// one whose last plan from it did not pay at its size is not planned again until its
    /// entries would pay for that size.
    #[cfg(feature = "jit")]
    fn method_start<'a>(&self, inputs: LaneInputs<'a>) -> LaneStart<'a> {
        let site = (self.active_program.raw(), inputs.function, inputs.entry);
        let tiers = self.programs.tiers();
        let planned = self.programs.planned_lane_ir(&site);
        let estimated = method_estimate(tiers, &inputs, planned);
        // A quick body whose runs repaid the optimizing compile was priced at that (`LaneView::optimize_due`).
        let optimize = inputs.entry.is_none() && inputs.caller.optimize_due();
        let ahead = self.method_ahead(&inputs);
        // A function that calls itself back through other functions runs a call tree per entry,
        // as a loop does, before any of its calls is direct (`lane_facts::recursion_cycle`).
        let cycle =
            super::lane_facts::recursion_cycle(inputs.program, inputs.function, inputs.targets);
        let recursive = inputs.entry.is_none() && !cycle.is_empty();
        let (pick, level) = method_pick(&inputs, tiers, estimated, recursive, optimize, ahead);
        let looped_taken = method_looped_taken(&inputs, tiers, planned, ahead);
        let others = cycle
            .iter()
            .copied()
            .filter(|member| *member != inputs.function)
            .collect();
        LaneStart {
            inputs,
            site,
            tiers,
            estimated,
            recursive,
            others,
            pick,
            level,
            looped_taken,
        }
    }

    /// Whether the image the loaded program gave this function's body has a body to install
    /// ahead of time: a plan after that body left (a fact it took weakened) respecializes at once,
    /// as the image's install did.
    #[cfg(feature = "jit")]
    fn method_ahead(&self, inputs: &LaneInputs<'_>) -> bool {
        super::admission::ahead_unit(inputs.function).is_some()
            && self
                .programs
                .ahead_images(self.active_program, inputs.program)
                .is_some()
    }

    /// Phase A: the compile bound, the pick and the looped iterations decide the unit's compile.
    /// Then the plan's compile level is noted, its clock starts and its trace mark begins.
    #[cfg(feature = "jit")]
    fn method_plan(
        &mut self,
        start: &LaneStart<'_>,
    ) -> Result<
        (
            CompiledUnit,
            std::time::Instant,
            quench_runtime::trace::CompileMark,
            LanePrepared,
        ),
        Unstarted,
    > {
        let plan_unit = self.method_plan_unit(start)?;
        let plan_started = self.method_plan_begin(start);
        let mark = method_plan_mark(start);
        let prepared = self.method_prepare(start, &plan_unit)?;
        Ok((plan_unit, plan_started, mark, prepared))
    }

    /// Phase A's unit: the compile bound, the pick and the looped iterations, in that order.
    #[cfg(feature = "jit")]
    fn method_plan_unit(&self, start: &LaneStart<'_>) -> Result<CompiledUnit, Unstarted> {
        let tiers = start.tiers;
        let compiles_left = self.programs.compiles_left_in_lane(
            &start.site,
            tiers.lane_body.compile_bound(start.inputs.entry.is_some()),
        );
        match super::admission::specialize(super::admission::UnitRequest {
            kind: super::admission::UnitKind::LanePlan,
            facts: super::admission::UnitFacts {
                compiles_left,
                pick: start.pick,
                called_by_regions: start.inputs.caller.called_by_regions(),
                looped_taken: start.looped_taken,
                ..Default::default()
            },
        }) {
            super::admission::Decision::Compile(unit) => Ok(unit),
            super::admission::Decision::Declined => {
                refuse(self, Refusal::CompileBound);
                Err(Unstarted::Declined)
            }
            super::admission::Decision::Base => Err(Unstarted::Base),
            super::admission::Decision::Unpaid => Err(Unstarted::Unpaid),
            super::admission::Decision::Short => Err(Unstarted::Short),
        }
    }

    /// Notes the plan's compile level and starts its clock.
    #[cfg(feature = "jit")]
    // HAND-WRITTEN [branches per tier]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    fn method_plan_begin(&self, start: &LaneStart<'_>) -> std::time::Instant {
        // The effect the plan leaves: the level its body's compile takes, noted for the body (`LaneView::note_compile_level`).
        // A looped attempt has an entry, so this never notes for one whose looped check declines.
        if start.inputs.entry.is_none() {
            start
                .inputs
                .caller
                .note_compile_level(start.level == CompileLevel::Quick, start.estimated);
        }
        super::base_region::count(super::base_region::Event::BodyPlanned);
        std::time::Instant::now()
    }

    /// Planning: the entry gate on the planned unit, then the plan itself. Planning reads the VM
    /// here; the lowering, the most of a plan's cost, reads only what the plan took
    /// (`LoweringJob`) and runs with the code generation on the code generator's thread.
    #[cfg(feature = "jit")]
    fn method_prepare(
        &mut self,
        start: &LaneStart<'_>,
        plan_unit: &CompiledUnit,
    ) -> Result<LanePrepared, Unstarted> {
        let stopped: std::cell::RefCell<Option<Unstarted>> = std::cell::RefCell::new(None);
        let gate = |vm: &Self,
                    unit: &lane_unit::Unit,
                    fields: &dyn std::fmt::Debug,
                    direct: &[DirectCallee]| {
            vm.method_entry_gate(start, plan_unit, &stopped, unit, fields, direct)
        };
        let targets = |caller: u32, pc: u32| method_call_targets(start, caller, pc);
        let inputs = &start.inputs;
        self.host.before_native_compilation();
        let prepared = self.prepare_lane_plan(
            inputs.program,
            inputs.function,
            &targets,
            inputs.trips,
            inputs.direct,
            inputs.generic,
            inputs.budget,
            inputs.entry,
            Some(inputs.caller),
            &gate,
        );
        self.host.after_native_compilation();
        self.refuse_stopped(stopped)?;
        prepared.ok_or(Unstarted::Declined)
    }

    /// The outcome a planning gate left, if it stopped the start.
    #[cfg(feature = "jit")]
    fn refuse_stopped(
        &self,
        stopped: std::cell::RefCell<Option<Unstarted>>,
    ) -> Result<(), Unstarted> {
        match stopped.into_inner() {
            Some(Unstarted::Short) => {
                refuse(self, Refusal::NotAmortized);
                Err(Unstarted::Short)
            }
            Some(stop) => Err(stop),
            None => Ok(()),
        }
    }

    /// The entry gate of planning: the entry's amortization, then whether a published body holds.
    #[cfg(feature = "jit")]
    fn method_entry_gate(
        &self,
        start: &LaneStart<'_>,
        plan_unit: &CompiledUnit,
        stopped: &std::cell::RefCell<Option<Unstarted>>,
        unit: &lane_unit::Unit,
        fields: &dyn std::fmt::Debug,
        direct: &[DirectCallee],
    ) -> bool {
        let inputs = &start.inputs;
        // Its amortization is read only where the gate reads it.
        let entry_facts = super::admission::UnitFacts {
            entry_none: inputs.entry.is_none(),
            called_by_bodies: inputs.called,
            recursive: start.recursive,
            amortizes_entry: inputs.entry.is_some()
                || inputs.called
                || start.recursive
                || amortizes_entry(start.tiers, unit, direct),
            ..Default::default()
        };
        if super::admission::specialize(super::admission::UnitRequest {
            kind: super::admission::UnitKind::LaneEntry(*plan_unit),
            facts: entry_facts,
        })
        .compiled()
        .is_none()
        {
            *stopped.borrow_mut() = Some(Unstarted::Short);
            return false;
        }
        let key = self.method_key(start, unit, fields, direct.len());
        if let Some(published) = self.programs.installed_lane(&key) {
            *stopped.borrow_mut() = Some(Unstarted::Installed(published));
            return false;
        }
        true
    }

    /// The key a plan is published under.
    #[cfg(feature = "jit")]
    fn method_key(
        &self,
        start: &LaneStart<'_>,
        unit: &lane_unit::Unit,
        fields: &dyn std::fmt::Debug,
        direct: usize,
    ) -> LaneKey {
        let inputs = &start.inputs;
        (
            self.active_program.raw(),
            inputs.function,
            inputs.entry,
            plan_key(
                unit,
                fields,
                direct,
                inputs.generic,
                inputs.entry,
                inputs.budget,
                inputs.arrays,
            ),
        )
    }

    /// Phase B after planning: the install gate on the plan's unit (`LaneInstall`), then the
    /// plan's callees bind and its key is checked against the published and admitted bodies;
    /// a plan that passes is lowered and pending.
    #[cfg(feature = "jit")]
    fn method_admit(
        &self,
        start: &LaneStart<'_>,
        plan_unit: &CompiledUnit,
        prepared: LanePrepared,
        plan_started: std::time::Instant,
    ) -> Result<PendingLaneMethod, Unstarted> {
        self.method_install(start, plan_unit, &prepared)?;
        let inputs = &start.inputs;
        bind_callees(&prepared.direct, inputs.caller);
        let key = self.method_key(
            start,
            &prepared.unit,
            &prepared.fields,
            prepared.direct.len(),
        );
        if let Some(published) = self.programs.installed_lane(&key) {
            return Err(Unstarted::Installed(published));
        }
        if !self.programs.admit_lane_compile(
            &key,
            start.tiers.lane_body.compile_bound(inputs.entry.is_some()),
        ) {
            refuse(self, Refusal::CompileBound);
            return Err(Unstarted::Declined);
        }
        Ok(self.method_finish(start, prepared, plan_started, key))
    }

    /// The install gate of the plan's unit: a plan the amortization refuses does not install.
    #[cfg(feature = "jit")]
    fn method_install(
        &self,
        start: &LaneStart<'_>,
        plan_unit: &CompiledUnit,
        prepared: &LanePrepared,
    ) -> Result<CompiledUnit, Unstarted> {
        let inputs = &start.inputs;
        let install_facts = super::admission::UnitFacts {
            entry_none: inputs.entry.is_none(),
            called_by_regions: inputs.caller.called_by_regions(),
            observed_none: inputs.observed.is_none(),
            looped_none: inputs.looped.is_none(),
            recursive: start.recursive,
            amortizes_entry: inputs.entry.is_some()
                || start.recursive
                || amortizes_entry(start.tiers, &prepared.unit, &prepared.direct),
            ..Default::default()
        };
        match super::admission::specialize(super::admission::UnitRequest {
            kind: super::admission::UnitKind::LaneInstall(*plan_unit),
            facts: install_facts,
        })
        .compiled()
        {
            Some(install) => Ok(install),
            None => {
                refuse(self, Refusal::NotAmortized);
                Err(Unstarted::Short)
            }
        }
    }

    /// Lowers the job the plan's unit compiles from, and the facts the plan takes from it.
    #[cfg(feature = "jit")]
    fn method_job(
        &self,
        start: &LaneStart<'_>,
        targets: &dyn Fn(u32, u32) -> Vec<CallTarget>,
        prepared: LanePrepared,
        invalidation: &quench_runtime::code_dependencies::Invalidation,
    ) -> (LoweringJob<'static>, TakenFacts, (LaneUnitParts, bool)) {
        let function = start.inputs.function;
        let functions = lowered_functions(function, &prepared.unit, &prepared.direct);
        let construct = |function: u32, pc: u32| self.construct_plan_of(targets, function, pc);
        let job = self.lowering_job(
            LoweringProgram::Detached(start.inputs.program.detached(&functions)),
            function,
            &prepared.unit,
            &prepared.fields,
            prepared.global_reads.clone(),
            prepared.direct_sites,
            start.inputs.captures,
            invalidation.address(),
            (prepared.entry, prepared.entry_left, &prepared.left_at),
            start.inputs.arrays,
            &construct,
        );
        let taken = method_taken(
            &job,
            prepared.global_reads,
            prepared.left_at,
            &prepared.direct,
        );
        let parts = LaneUnitParts {
            unit: prepared.unit,
            fields: prepared.fields,
            direct: prepared.direct,
        };
        (job, taken, (parts, prepared.closed))
    }

    /// Lowers the unit: its job, the facts the plan takes, and the plan with its census.
    #[cfg(feature = "jit")]
    fn method_lower(
        &self,
        start: &LaneStart<'_>,
        prepared: LanePrepared,
        plan_started: std::time::Instant,
        key: &LaneKey,
    ) -> (LanePlan, LoweringJob<'static>, TakenFacts, Option<Census>) {
        let inputs = &start.inputs;
        let targets = |caller: u32, pc: u32| method_call_targets(start, caller, pc);
        let invalidation = quench_runtime::code_dependencies::Invalidation::default();
        let (job, taken, (parts, closed)) =
            self.method_job(start, &targets, prepared, &invalidation);
        let plan_us = u64::try_from(plan_started.elapsed().as_micros()).unwrap_or(u64::MAX);
        let census = self
            .programs
            .js_jit_diagnostics_enabled()
            .then(|| method_census(start, key, &parts.unit, &parts.direct, closed, plan_us));
        let plan = LanePlan {
            unit: parts.unit,
            lowered: lane_region::LoweredLane::default(),
            fields: parts.fields,
            direct: parts.direct,
            closed,
            function: inputs.function,
            invalidation,
            budget: inputs.budget,
            tiers: start.tiers,
        };
        (plan, job, taken, census)
    }

    /// The pending method: its lowering and code run on the code generator's thread.
    #[cfg(feature = "jit")]
    fn method_finish(
        &self,
        start: &LaneStart<'_>,
        prepared: LanePrepared,
        plan_started: std::time::Instant,
        key: LaneKey,
    ) -> PendingLaneMethod {
        let inputs = &start.inputs;
        let (plan, job, taken, census) = self.method_lower(start, prepared, plan_started, &key);
        let watch = Rc::new(quench_runtime::code_dependencies::PublishedCode::new(()));
        let replans = !plan.unit.frames.is_empty() && inputs.budget > 0;
        let code = super::jit_backend::OffThread::guarded(
            (
                job,
                census,
                replans,
                start.level,
                (
                    inputs.function,
                    inputs.entry.unwrap_or(0),
                    plan.unit.instructions.len(),
                ),
            ),
            lower_body_code,
        );
        self.programs
            .note_pending_native_calls(&watch, plan.callees());
        PendingLaneMethod {
            plan,
            generic: inputs.generic.to_vec(),
            watch,
            code,
            key,
            site: start.site,
            taken: Box::new(taken),
        }
    }
}

#[quench_macros::ext(CompiledLaneCompileVm2)]
impl Vm {
    /// Registers the writes a unit's raw stores may make (`lane_region::store_domains`) with
    /// the slots' observations; whether every slot already admitted them. A body's slot
    /// dependencies hold its slots at the admitted types, so its runs need not admit again.
    fn admit_lane_stores(
        &mut self,
        domains: Vec<(u32, u16, quench_runtime::typed_ir::Type, bool)>,
    ) -> bool {
        domains
            .into_iter()
            .fold(true, |admitted, (shape, slot, domain, raw)| {
                self.admit_slot_writes_as(shape, usize::from(slot), domain, raw) && admitted
            })
    }
}

#[path = "lane_compile/dependencies.rs"]
pub(crate) mod dependencies;
pub(crate) use dependencies::LaneDependencies;

#[cfg(test)]
#[path = "lane_compile/tests.rs"]
pub(crate) mod tests;

#[quench_macros::ext(LaneMethodOps4)]
impl LaneMethod {
    /// A leave as the next body's feedback (`LaneLeaves`): one at an inlined call whose
    /// callee was none of the alternatives it inlined is the leave of the caller's call that
    /// inlined its frame, which the next body then makes itself (`Vm::bindings_in_lane`), so its
    /// callees run in their own bodies instead of the whole caller's remainder in the lane.
    /// A leave at a construction inside an inlined frame is the same: a construction no plan
    /// makes is generic only at a caller record (`Lowering::construct`), so the callee that
    /// holds it keeps its own body.
    #[inline]
    // HAND-WRITTEN [Meaning Construct]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(crate) fn feedback(&self, exit: LaneExit, program: &ResidualProgram) -> LaneExit {
        let LaneExit::Inlined { frame, pc } = exit else {
            return exit;
        };
        let Some(inlined) = self.inlined.get(frame) else {
            return exit;
        };
        let calls_here = self
            .inlined
            .iter()
            .any(|call| call.parent == Some(frame) && call.call == pc);
        let constructs_here = program
            .function_get(inlined.target.function as usize)
            .and_then(|body| body.instructions().nth(pc as usize))
            .is_some_and(|instruction| {
                quench_runtime::staged::meaning::means(
                    instruction,
                    quench_runtime::staged::meaning::Meaning::Construct,
                )
            });
        if !calls_here && !constructs_here {
            return exit;
        }
        let mut root = inlined;
        while let Some(parent) = root.parent {
            root = &self.inlined[parent];
        }
        LaneExit::At(root.call as usize)
    }
}
