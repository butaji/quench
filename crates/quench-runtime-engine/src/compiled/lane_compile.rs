//! A lane body's two halves: planning, which reads the VM (call targets, field proofs, direct
//! callees) and lowers the unit, and code generation, which reads nothing of it. The plan
//! keeps everything the method holds but its code, so code generation may run on the code
//! generator's thread (`jit_backend::OffThread`) while the program runs on.

use super::*;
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
        let admitted = super::admission::specialize(super::admission::UnitRequest {
            kind: super::admission::UnitKind::Body,
            facts: Default::default(),
        })
        .compiled()?;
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
        // A plan costs the program's own time, as much as its compile and on its thread: what
        // decides against the compile after planning decides before it, charging the plan too.
        // A function whose compiles from this entry are spent plans nothing; one whose last plan
        // from it did not pay at its size is not planned again until its entries would pay for that size.
        let site = (self.active_program.raw(), function, entry);
        let tiers = self.programs.tiers();
        // Before its first plan, a body's size is at least its own bytecodes' (`ir_per_bytecode`
        // each, the loop region's measure): inlining only adds to it.
        let own_ir = |bytecodes: u64| super::lane_facts::unplanned_ir(&tiers.loops, bytecodes);
        let planned = self.programs.planned_lane_ir(&site);
        let estimated = planned.unwrap_or_else(|| {
            own_ir(
                program
                    .function_get(function as usize)
                    .map_or(0, |body| body.code.len()) as u64,
            )
        });
        // A quick body whose runs repaid the optimizing compile was priced at that (`LaneView::optimize_due`).
        let optimize = entry.is_none() && caller.optimize_due();
        // A function the loaded image gave a body was paid for ahead of time: a plan after that body
        // left (a fact it took weakened) respecializes at once, as the image's install did.
        let ahead = super::admission::ahead_unit(function).is_some()
            && self
                .programs
                .ahead_images(self.active_program, program)
                .is_some();
        // The pure reads phase A decides on: the pick the observed entries price, and the level the pick leaves.
        let mut level = super::jit_backend::CompileLevel::run_default();
        let mut pick = None;
        // A function the u-jit gave up on takes the tier below's body (`LaneBodyHistory::base_fallback`).
        if caller.tier().history.get().base_fallback {
            pick = Some(super::tier_model::Pick::Base);
        }
        // A function that calls itself back through other functions runs a call tree per entry,
        // as a loop does, before any of its calls is direct (`lane_facts::recursion_cycle`).
        let cycle = super::lane_facts::recursion_cycle(program, function, targets);
        let recursive = entry.is_none() && !cycle.is_empty();
        if let Some(entries) = observed
            && !optimize
            && !ahead
            && pick.is_none()
        {
            let ir = estimated;
            pick = Some(pays_compile(
                tiers,
                program,
                function,
                (entries, recursive),
                ir,
                caller,
                true,
                false,
            ));
            if level == super::jit_backend::CompileLevel::Optimized {
                level =
                    super::admission::compile_level(tiers, program, function, entries, ir, caller);
            }
        }
        let looped_taken = ahead
            || looped.is_none_or(|(span, taken)| {
                taken
                    >= super::loop_model::body_taken(
                        tiers,
                        span,
                        planned.unwrap_or_else(|| own_ir(span)),
                        true,
                    )
            });
        // Phase A: the compile bound, the pick and the looped iterations, in that order (`admission::LanePlan`).
        let compiles_left = self
            .programs
            .compiles_left_in_lane(&site, tiers.lane_body.compile_bound(entry.is_some()));
        let plan_unit = match super::admission::specialize(super::admission::UnitRequest {
            kind: super::admission::UnitKind::LanePlan,
            facts: super::admission::UnitFacts {
                compiles_left,
                pick,
                called_by_regions: caller.called_by_regions(),
                looped_taken,
                ..Default::default()
            },
        }) {
            super::admission::Decision::Compile(unit) => unit,
            super::admission::Decision::Declined => {
                refuse(self, Refusal::CompileBound);
                return Err(Unstarted::Declined);
            }
            super::admission::Decision::Base => return Err(Unstarted::Base),
            super::admission::Decision::Unpaid => return Err(Unstarted::Unpaid),
            super::admission::Decision::Short => return Err(Unstarted::Short),
        };
        // The effect the plan leaves: the level its body's compile takes, noted for the body (`LaneView::note_compile_level`).
        // A looped attempt has an entry, so this never notes for one whose looped check declines.
        if entry.is_none() {
            caller.note_compile_level(level == super::jit_backend::CompileLevel::Quick, estimated);
        }
        super::base_region::count(super::base_region::Event::BodyPlanned);
        let plan_started = std::time::Instant::now();
        let _mark = quench_runtime::trace::CompileMark::begin(
            "u-jit",
            "plan",
            function,
            entry.unwrap_or(0),
            || {
                program
                    .function_get(function as usize)
                    .map_or(0, |body| body.instructions().count())
            },
        );
        // A unit too short to amortize its entry, or whose key a published body holds, is known
        // before its lowering; the same tests after it stay, for the unit a smaller budget made.
        // A member of the cycle is called, not inlined: inlined, its call back to `function`
        // leaves the body (a direct call runs only from the body's own frame), while called it
        // is a direct call of its own body once one exists, as `function`'s self calls are.
        let others: Vec<u32> = cycle
            .iter()
            .copied()
            .filter(|member| *member != function)
            .collect();
        let cycle_targets = |caller: u32, pc: u32| -> Vec<CallTarget> {
            let mut linked = targets(caller, pc);
            linked.retain(|target| !others.contains(&target.function));
            linked
        };
        let targets: &dyn Fn(u32, u32) -> Vec<CallTarget> = if others.is_empty() {
            targets
        } else {
            &cycle_targets
        };
        let stopped: std::cell::RefCell<Option<Unstarted>> = std::cell::RefCell::new(None);
        let gate = |vm: &Self,
                    unit: &lane_unit::Unit,
                    fields: &dyn std::fmt::Debug,
                    direct: &[DirectCallee]| {
            // Phase B during planning: the entry gate, on the planned unit (`LaneEntry`). Its amortization is read only where the gate reads it.
            let entry_facts = super::admission::UnitFacts {
                entry_none: entry.is_none(),
                called_by_bodies: called,
                recursive,
                amortizes_entry: entry.is_some()
                    || called
                    || recursive
                    || amortizes_entry(tiers, unit, function, direct),
                ..Default::default()
            };
            if super::admission::specialize(super::admission::UnitRequest {
                kind: super::admission::UnitKind::LaneEntry(plan_unit),
                facts: entry_facts,
            })
            .compiled()
            .is_none()
            {
                *stopped.borrow_mut() = Some(Unstarted::Short);
                return false;
            }
            let key: LaneKey = (
                vm.active_program.raw(),
                function,
                entry,
                plan_key(unit, fields, direct.len(), generic, entry, budget, arrays),
            );
            if let Some(published) = vm.programs.installed_lane(&key) {
                *stopped.borrow_mut() = Some(Unstarted::Installed(published));
                return false;
            }
            true
        };
        // Planning reads the VM here; the lowering, the most of a plan's cost, reads only what the
        // plan took (`LoweringJob`) and runs with the code generation on the code generator's
        // thread, while the program runs on.
        self.host.before_native_compilation();
        let prepared = self.prepare_lane_plan(
            program,
            function,
            targets,
            trips,
            direct,
            generic,
            budget,
            entry,
            Some(caller),
            &gate,
        );
        self.host.after_native_compilation();
        match stopped.into_inner() {
            Some(Unstarted::Short) => {
                refuse(self, Refusal::NotAmortized);
                return Err(Unstarted::Short);
            }
            Some(stop) => return Err(stop),
            None => {}
        }
        let LanePrepared {
            unit,
            fields,
            global_reads,
            direct,
            direct_sites,
            closed,
            entry: entry_at,
            entry_left,
            left_at,
        } = prepared.ok_or(Unstarted::Declined)?;
        // A body that cannot amortize a lane entry would serve native callers only
        // (`LaneView::specialized`); the lane's warm-up is not one, so it declines here rather
        // than compile code no caller may ever run.
        // A recurrent compile (no observed entries to price) still repays only where one entry of
        // its unit amortizes it (`amortizes_entry`, the same test as above, inlined callees included).
        // Phase B after planning: the install gate on the plan's unit (`LaneInstall`). The callees bind, and the
        // installed and admission checks run, only with that unit.
        let install_facts = super::admission::UnitFacts {
            entry_none: entry.is_none(),
            called_by_regions: caller.called_by_regions(),
            observed_none: observed.is_none(),
            looped_none: looped.is_none(),
            recursive,
            amortizes_entry: entry.is_some()
                || recursive
                || amortizes_entry(tiers, &unit, function, &direct),
            ..Default::default()
        };
        let Some(_install) = super::admission::specialize(super::admission::UnitRequest {
            kind: super::admission::UnitKind::LaneInstall(plan_unit),
            facts: install_facts,
        })
        .compiled() else {
            refuse(self, Refusal::NotAmortized);
            return Err(Unstarted::Short);
        };
        bind_callees(&direct, caller);
        let key: LaneKey = (
            self.active_program.raw(),
            function,
            entry,
            plan_key(&unit, &fields, direct.len(), generic, entry, budget, arrays),
        );
        if let Some(published) = self.programs.installed_lane(&key) {
            return Err(Unstarted::Installed(published));
        }
        if !self
            .programs
            .admit_lane_compile(&key, tiers.lane_body.compile_bound(entry.is_some()))
        {
            refuse(self, Refusal::CompileBound);
            return Err(Unstarted::Declined);
        }
        let invalidation = quench_runtime::code_dependencies::Invalidation::default();
        // The functions the lowering reads: its own, its inlined callees' and its direct callees'.
        let functions: Vec<u32> = std::iter::once(function)
            .chain(unit.frames.iter().map(|frame| frame.target.function))
            .chain(direct.iter().map(|callee| callee.target.function))
            .collect();
        let construct = |function: u32, pc: u32| self.construct_plan_of(targets, function, pc);
        let job = self.lowering_job(
            LoweringProgram::Detached(program.detached(&functions)),
            function,
            &unit,
            &fields,
            global_reads.clone(),
            direct_sites,
            captures,
            invalidation.address(),
            (entry_at, entry_left, &left_at),
            arrays,
            &construct,
        );
        let callee_summaries = direct
            .iter()
            .map(|callee| callee.summary().is_some())
            .collect();
        let taken = TakenFacts {
            tables: job.tables.clone(),
            global_reads,
            frame_captures: job.frame_captures.clone(),
            left_at,
            callee_summaries,
        };
        let plan_us = u64::try_from(plan_started.elapsed().as_micros()).unwrap_or(u64::MAX);
        let census = self.programs.js_jit_diagnostics_enabled().then(|| Census {
            function,
            osr: entry.is_some(),
            unit: unit.instructions.len(),
            ir: 0,
            key: key.3,
            generic: generic.len(),
            direct: direct.len(),
            budget,
            observed,
            closed,
            plan_us,
        });
        let plan = LanePlan {
            unit,
            lowered: lane_region::LoweredLane::default(),
            fields,
            direct,
            closed,
            function,
            invalidation,
            budget,
            tiers,
        };
        let watch = Rc::new(quench_runtime::code_dependencies::PublishedCode::new(()));
        let replans = !plan.unit.frames.is_empty() && budget > 0;
        let code = super::jit_backend::OffThread::guarded(
            (
                job,
                census,
                replans,
                level,
                (function, entry.unwrap_or(0), plan.unit.instructions.len()),
            ),
            |(job, census, replans, level, (function, pc, bytecodes))| {
                let _mark = quench_runtime::trace::CompileMark::begin(
                    "u-jit",
                    "body",
                    function,
                    pc,
                    || bytecodes,
                );
                Lowered::of(&job, census, replans, level)
            },
        );
        self.programs
            .note_pending_native_calls(&watch, plan.callees());
        Ok(PendingLaneMethod {
            plan,
            generic: generic.to_vec(),
            watch,
            code,
            key,
            site,
            taken: Box::new(taken),
        })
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
