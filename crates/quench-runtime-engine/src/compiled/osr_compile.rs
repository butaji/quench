//! Loop-region code compiled beside the program: the loop runs in the lane while the code
//! generator's thread compiles, and the next look publishes the code.

use super::base_region::function::{Body, BodySpec, build_region};
use super::lane_compile::LaneDependencies;
use super::lane_region::StableFacts;
use super::tier_policy::{REGION_CODE_BUDGET, Tiers};
use super::{
    CompiledOsrRegion, DumpSite, LaneHelpers, LoopRegion, NativeCompileRejection, NativeFieldLoad,
    Observation, VmFacts, compile_native_function, dump_native_bytes, dump_native_code, lane_unit,
    names_length, native_dump_directory, osr_loop, publish_body,
};
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::code_dependencies::Invalidation;
mod loop_shapes;
use loop_shapes::*;

mod loop_job;
#[cfg(feature = "jit")]
use loop_job::*;

pub(crate) mod calls;
pub(crate) mod inlined_unit;
use super::{DirectCallee, DirectCandidates};
pub(crate) use calls::{CallCode, RegionCalls};
use inlined_unit::*;
use quench_runtime::bytecode::{FieldLookup, Function, Register, ResidualProgram, WideInstruction};
use quench_runtime::vm::global_facts::GlobalTable;
use quench_runtime::vm::specializer::Specializer;
use std::rc::Rc;

pub(crate) use quench_runtime::vm::engine_types::OsrFacts;

/// A loop region whose code compiles on the code generator's thread, as V8 compiles OSR code
/// concurrently: compiling on the loop's own thread stalled it 2 ms a region (Box2D --jit:
/// 34 ms of a 733 ms run). Its facts are the observation's at the start, to which `watch`
/// subscribes: a shape compaction or a slot widening meanwhile discards the code.
pub(crate) struct PendingOsrRegion {
    /// Its lowering and code on the code generator's thread; a drop waits for the lowering,
    /// which reads `directs` by pointer. First, so it drops before them.
    pub code: quench_runtime::vm::jit_backend::OffThread<Option<LoopLowered>>,
    pub watch: Rc<quench_runtime::code_dependencies::PublishedCode<()>>,
    pub header: u32,
    pub facts: OsrFacts,
    /// What a run of the code builds around it.
    pub crossing: super::Crossing,
    /// Where a run may re-enter the code mid-region.
    pub resumes: super::base_region::ResumeTable,
    /// What its code owns of its calls (`CallCode`): known at the start for a b-jit region, made
    /// from the plan the lowering took (`directs`) for a Cranelift one.
    pub calls: Option<CallCode>,
    /// Per plan the lowering may take (`LoopInput`), its direct callees, which its code names.
    pub directs: Vec<Box<[DirectCallee]>>,
    /// The caller's registers and invalidation word, which a Cranelift region's `CallCode` takes.
    pub call_frame: (u16, Invalidation),
    /// Per plan, where its lowering folded Stable facts (`OsrOnline`): its unit, global reads and
    /// the VM's answers it took, which must still hold where the code publishes (`poll`).
    pub taken: Vec<Option<TakenPlan>>,
    pub function: u32,
}

/// What a plan whose lowering folded Stable facts took from the VM (`PendingOsrRegion::taken`).
struct TakenPlan {
    unit: lane_unit::Unit,
    fields: Vec<Option<Vec<NativeFieldLoad>>>,
    global_reads: quench_runtime::vm::global_facts::GlobalReads,
    tables: super::lane_compile::FactTables,
}

impl TakenPlan {
    /// Whether the VM answers now what the plan took: its global reads and its fact tables.
    fn holds(
        &self,
        vm: &mut quench_runtime::vm::Vm,
        program: &ResidualProgram,
        function: u32,
    ) -> bool {
        vm.global_table(program, function, &self.unit, GlobalTable::Lane) == self.global_reads
            && super::lane_compile::FactTables::of(
                vm,
                function,
                &self.unit,
                &self.fields,
                &self.global_reads,
                &|_, _| None,
            ) == self.tables
    }
}

/// What a loop region's lowering and code generation came to: the plan it took (an index of
/// `PendingOsrRegion::directs`), the Stable facts and roots its code folded, its CLIF text where
/// dumps are on, and its code.
pub(crate) struct LoopLowered {
    plan: usize,
    stable: StableFacts,
    roots: quench_runtime::folded_roots::FoldedRoots,
    clif: Option<String>,
    code: Result<Vec<u8>, NativeCompileRejection>,
}

/// One plan a loop region's lowering may take, owned (`loop_inputs`): its unit and entry
/// words, the span it covers, its earlier leaves, the global reads and observed reads taken for
/// it, and its direct calls by unit PC (pointers into `PendingOsrRegion::directs`).
struct LoopInput {
    unit: lane_unit::Unit,
    /// What the VM answered the lowering's questions of this unit when the plan was taken
    /// (`FactTables`), where the region folds Stable facts (`OsrOnline`).
    tables: Option<super::lane_compile::FactTables>,
    entry_fields: Vec<Option<u32>>,
    span: (usize, usize),
    generic: Vec<usize>,
    global_reads: quench_runtime::vm::global_facts::GlobalReads,
    number_reads: Vec<super::facts::ObservedRead>,
    sites: super::lane_region::DirectSites,
}

/// What the observation tells a loop region's lowering, owned (`Observation`'s borrowed parts).
struct LoopFacts {
    int_entries: Vec<(Register, quench_runtime::typed_ir::IntRange)>,
    double_registers: Vec<Register>,
    string_registers: Vec<Register>,
    typed_captures: Vec<u16>,
    int_captures: Vec<u16>,
    /// The kind each loop array's register held at entry (`Observation::typed_kinds`).
    typed_kinds: Vec<(Register, quench_runtime::tier_surface::TypedArrayKind)>,
    frame_captures: Vec<(usize, usize)>,
    entry_bounds: bool,
    /// By (function, PC) of each construction of the plans' units, the scalar plan its callee
    /// builds by (`Observation::construct_plans`).
    construct_plans: std::collections::BTreeMap<(u32, u32), super::ScalarConstructPlan>,
}

/// What a loop region's lowering takes from the VM to fold Stable facts under its code's
/// dependencies (`Division::Online`), as a lane body's does (`FactTables`): the names method caches
/// hold, the running program's constants, and the VM's answers for each plan's unit.
pub(crate) struct OsrOnline<'a> {
    pub(crate) atoms: quench_runtime::vm::method_cache::AtomBits,
    pub(crate) constants: Vec<quench_runtime::value::Value>,
    pub(crate) tables: Box<
        dyn FnMut(
                &lane_unit::Unit,
                &[Option<Vec<NativeFieldLoad>>],
                &quench_runtime::vm::global_facts::GlobalReads,
            ) -> super::lane_compile::FactTables
            + 'a,
    >,
}

/// What a background loop-region compile came to.
pub(crate) enum OsrCompile {
    Done(CompiledOsrRegion),
    /// A fact it took changed meanwhile: the next entry may compile from fresh facts.
    Stale,
    Failed,
}

/// The function's full decoded code as a plain lane unit: the loop coverage selects
/// `header..=backedge`, so every other PC is an exact-PC exit and the loop's PCs stay the
/// function's.
pub(crate) fn loop_unit(function: &Function) -> lane_unit::Unit {
    let instructions: Vec<_> = function.instructions().collect();
    let count = instructions.len();
    lane_unit::Unit {
        instructions,
        origins: (0..count)
            .map(|pc| lane_unit::Origin::Caller(pc as u32))
            .collect(),
        frames: Vec::new(),
        markers: Vec::new(),
        caller_registers: function.registers,
        registers: function.registers,
        end: count as u32,
    }
}

#[quench_macros::ext(OsrFactsOps2)]
impl OsrFacts {
    /// The facts the observation's field descriptors embed in code compiled from it.
    fn observed(observation: &Observation<'_>) -> Self {
        let loads = || observation.native_field_loads.iter().flatten();
        let mut shape_dependencies: Vec<_> = loads()
            .flat_map(|field| std::iter::once(field.shape).chain(field.holder))
            .collect();
        shape_dependencies.sort_unstable();
        shape_dependencies.dedup();
        let mut departure_shapes: Vec<_> = loads().filter_map(|field| field.holder).collect();
        departure_shapes.sort_unstable();
        departure_shapes.dedup();
        let mut slot_dependencies: Vec<_> = loads()
            .filter_map(|field| field.slot_dependency())
            .collect();
        slot_dependencies.sort_unstable_by_key(|dependency| (dependency.shape, dependency.slot));
        slot_dependencies.dedup();
        Self {
            shape_dependencies,
            departure_shapes,
            slot_dependencies,
            roots: Default::default(),
            stable: StableFacts::default(),
            calls: LaneDependencies::default(),
        }
    }
}

/// The element reads through an array observed to hold int32s or Numbers (`number_arrays`), where
/// no earlier body left (`generic`) and none was `abandoned`: typed, each leaving at an element
/// that is not one. A lane body's observation is its entry activation's array parameters.
// HAND-WRITTEN [Operation ElementRead]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
pub(crate) fn observed_reads(
    program: &ResidualProgram,
    unit: &lane_unit::Unit,
    number_arrays: &[(
        quench_runtime::bytecode::Register,
        quench_runtime::typed_ir::Type,
    )],
    abandoned: &[usize],
    generic: &[usize],
) -> Vec<super::facts::ObservedRead> {
    let mut reads: Vec<super::facts::ObservedRead> = unit
        .instructions
        .iter()
        .enumerate()
        .filter(|(pc, instruction)| {
            // A read of a frame local's base (`ElementReadOperand`) has no register array to type.
            let read = matches!(
                crate::compiled::decoded_completed(*instruction),
                Some(quench_runtime::staged::Operation::ElementRead { .. })
            );
            read && !abandoned.contains(pc)
        })
        .filter_map(|(pc, instruction)| {
            let register = instruction.operand_b().register_index()?;
            let ty = number_arrays
                .iter()
                .find(|(array, _)| *array == register)?
                .1;
            // An inlined callee's reads are Numbers whatever the entry showed: its registers
            // hold nothing at entry that the sample could have seen. So is a read that left
            // once: an int32 observation it outgrew widens to Numbers before it is dropped.
            let ty = if unit.frames.is_empty() && !generic.contains(&pc) {
                ty
            } else {
                quench_runtime::typed_ir::Type::NUMBER
            };
            Some(super::facts::ObservedRead { pc, ty, kind: None })
        })
        .collect();
    // A register's `length` read defines an int32: the region reads it as one
    // (`Lowering::array_length`), leaving where it is not.
    reads.extend(unit.instructions.iter().enumerate().filter(|(_, instruction)| super::reads_length(program, **instruction)
        && instruction.result_flags() == 0
        && matches!(instruction.field_lookup(), Some(quench_runtime::bytecode::FieldLookup::Atom { base, .. }) if base.register_index().is_some()))
        .map(|(pc, _)| super::facts::ObservedRead { pc, ty: quench_runtime::typed_ir::Type::INT32, kind: None }));
    reads.sort_by_key(|read| read.pc);
    reads
}

/// The plans a loop's lowering may take, in order: the inlined unit where the region has one,
/// then the function's own unit over the loop. One plan lowers a loop, the region specializer,
/// the same plan a lane body and a static typed region use; a region it declines stays in the
/// interpreter, with no second lowering with its own facts, widenings and entry record. Each
/// plan calls the region's direct callees by their entries (the second value, per plan: the code
/// of the plan taken owns them).
#[allow(clippy::too_many_arguments)]
fn loop_inputs(
    program: &ResidualProgram,
    region: &LoopRegion,
    function_id: u32,
    observation: &Observation<'_>,
    global_reads: &mut dyn FnMut(
        &lane_unit::Unit,
        GlobalTable,
    ) -> quench_runtime::vm::global_facts::GlobalReads,
    widened: &[usize],
    unit_calls: &[DirectCandidates],
    (fields, mut online): (&[Option<Vec<NativeFieldLoad>>], Option<&mut OsrOnline<'_>>),
) -> (Vec<LoopInput>, Vec<Box<[DirectCallee]>>) {
    let mut input = |unit: lane_unit::Unit,
                     entry_fields: Vec<Option<u32>>,
                     span: (usize, usize),
                     generic: Vec<usize>,
                     sites| {
        let number_reads = observed_reads(
            program,
            &unit,
            observation.number_arrays,
            observation.abandoned,
            &generic,
        );
        let global_reads = global_reads(&unit, GlobalTable::Lane);
        let tables = online
            .as_mut()
            .map(|online| (online.tables)(&unit, fields, &global_reads));
        LoopInput {
            unit,
            tables,
            entry_fields,
            span,
            generic,
            global_reads,
            number_reads,
            sites,
        }
    };
    let (mut plans, mut directs) = (Vec::new(), Vec::new());
    if let Some((unit, fields)) = region
        .inlining
        .is_some()
        .then(|| inlining_unit(region, program))
        .flatten()
    {
        // A unit that inlined no frame calls its callees by their entries as the plain unit does:
        // its leaves write no inlined registers, so the lane's scratch window is its callees' alone.
        let (direct, sites) = if unit.frames.is_empty() {
            super::lane_facts::unit_direct_calls(&unit, unit_calls)
        } else {
            Default::default()
        };
        let span = (0, unit.instructions.len().saturating_sub(1));
        plans.push(input(unit, fields, span, Vec::new(), sites));
        directs.push(direct);
    }
    let plain = loop_unit(program.function(function_id as usize));
    let (direct, sites) = super::lane_facts::unit_direct_calls(&plain, unit_calls);
    // The plain unit's PCs are the function's, which the site's leaves name.
    plans.push(input(
        plain,
        plain_entry_fields(region, program),
        (region.header as usize, region.backedge as usize),
        widened.to_vec(),
        sites,
    ));
    directs.push(direct);
    (plans, directs)
}

/// Starts compiling `region`'s code over its entry's element `views` from `observation`, or
/// `None` where it lowers no code (a typed plan hoisting no view would leave at an access), or
/// without the JIT's routes (`jit_routes`).
/// A Cranelift region is planned here and lowered on the code generator's thread with its code
/// (`LoopJob`): lowering on the loop's own thread stalled it as compiling did.
pub(crate) fn start_osr_region(
    region: &LoopRegion,
    views: super::ElementViews,
    observation: &Observation<'_>,
    tiers: &'static Tiers,
    program: &ResidualProgram,
    function_id: u32,
    helpers: LaneHelpers,
    global_reads: &mut dyn FnMut(
        &lane_unit::Unit,
        GlobalTable,
    ) -> quench_runtime::vm::global_facts::GlobalReads,
    widened_stores: (
        &[usize],
        Option<&quench_runtime::vm::method_cache::AtomBits>,
    ),
    calls: RegionCalls,
    base: bool,
    admitted: super::admission::CompiledUnit,
    online: Option<OsrOnline<'_>>,
) -> Option<PendingOsrRegion> {
    (crate::jit_routes::jit()?.region)(
        region,
        views,
        observation,
        tiers,
        program,
        function_id,
        helpers,
        global_reads,
        widened_stores,
        calls,
        base,
        admitted,
        online,
    )
}

/// `start_osr_region`'s route, which `jit_routes` installs.
pub(crate) type RegionStart = fn(
    &LoopRegion,
    super::ElementViews,
    &Observation<'_>,
    &'static Tiers,
    &ResidualProgram,
    u32,
    LaneHelpers,
    &mut dyn FnMut(&lane_unit::Unit, GlobalTable) -> quench_runtime::vm::global_facts::GlobalReads,
    (
        &[usize],
        Option<&quench_runtime::vm::method_cache::AtomBits>,
    ),
    RegionCalls,
    bool,
    super::admission::CompiledUnit,
    Option<OsrOnline<'_>>,
) -> Option<PendingOsrRegion>;

pub(crate) fn compile_osr_region(
    region: &LoopRegion,
    views: super::ElementViews,
    observation: &Observation<'_>,
    tiers: &'static Tiers,
    program: &ResidualProgram,
    function_id: u32,
    helpers: LaneHelpers,
    global_reads: &mut dyn FnMut(
        &lane_unit::Unit,
        GlobalTable,
    ) -> quench_runtime::vm::global_facts::GlobalReads,
    (widened, stores): (
        &[usize],
        Option<&quench_runtime::vm::method_cache::AtomBits>,
    ),
    calls: RegionCalls,
    base: bool,
    admitted: super::admission::CompiledUnit,
    online: Option<OsrOnline<'_>>,
) -> Option<PendingOsrRegion> {
    #[cfg(feature = "jit")]
    {
        start_osr_region_compiled(
            region,
            views,
            observation,
            tiers,
            program,
            function_id,
            helpers,
            global_reads,
            (widened, stores),
            calls,
            base,
            admitted,
            online,
        )
    }
    #[cfg(not(feature = "jit"))]
    {
        let _ = (
            region,
            views,
            observation,
            tiers,
            program,
            function_id,
            helpers,
            global_reads,
            widened,
            stores,
            calls,
            base,
            admitted,
            online,
        );
        None
    }
}

/// The facts a loop's compile carries: the observation's, with the scalar construction plans of the `functions`' constructions
/// and the Number entry registers.
fn loop_facts(
    observation: &Observation<'_>,
    program: &ResidualProgram,
    functions: &[u32],
) -> LoopFacts {
    // The scalar construction plans of those functions' constructions, owned (`Observation::construct_plans`).
    let construct_plans = observation
        .construct_plans
        .map(|plans| {
            functions
                .iter()
                .flat_map(|&function| {
                    let count = program.function(function as usize).instructions().count() as u32;
                    (0..count).filter_map(move |pc| Some(((function, pc), plans(function, pc)?)))
                })
                .collect()
        })
        .unwrap_or_default();
    let number_entries: Vec<quench_runtime::bytecode::Register> = observation
        .entry_types
        .iter()
        .enumerate()
        .filter(|(_, ty)| **ty == quench_runtime::typed_ir::Type::NUMBER)
        .filter_map(|(register, _)| quench_runtime::bytecode::Register::try_from(register).ok())
        .collect();
    LoopFacts {
        int_entries: observation.int_entries.to_vec(),
        double_registers: number_entries,
        string_registers: observation.string_entries.to_vec(),
        typed_captures: observation.typed_captures.to_vec(),
        int_captures: observation.int_captures.to_vec(),
        typed_kinds: observation.typed_kinds.to_vec(),
        frame_captures: observation.frame_captures.to_vec(),
        entry_bounds: observation.entry_bounds,
        construct_plans,
    }
}

/// The constants a non-Number `LoadConst` row writes as it is (`base_region::decode::value_row`), as a body's rows do: the
/// VM's own where the compile has them, else the immediates alone. With none, every `null` or `true` load in a loop
/// was a helper step, which the stitch refuses in a loop (`interprets in the loop`), so the whole region was refused.
#[cfg(feature = "jit")]
fn osr_constants(
    program: &ResidualProgram,
    online: Option<&OsrOnline<'_>>,
) -> Vec<quench_runtime::value::Value> {
    online
        .map(|online| online.constants.clone())
        .unwrap_or_else(|| {
            program
                .constants
                .iter()
                .map(|constant| {
                    super::facts::immediate(constant)
                        .unwrap_or(quench_runtime::value::Value::DELETED)
                })
                .collect()
        })
}

/// What the plans took from the VM, which still holds where the code publishes (`PendingOsrRegion::taken`).
#[cfg(feature = "jit")]
fn taken_plans(
    plans: &[LoopInput],
    fields: &[Option<Vec<NativeFieldLoad>>],
) -> Vec<Option<TakenPlan>> {
    plans
        .iter()
        .map(|plan| {
            plan.tables.clone().map(|tables| TakenPlan {
                unit: plan.unit.clone(),
                fields: fields.to_vec(),
                global_reads: plan.global_reads.clone(),
                tables,
            })
        })
        .collect()
}

/// The functions the lowering reads: the region's own, its plans' inlined callees and their direct callees'.
#[cfg(feature = "jit")]
fn loop_functions(
    function_id: u32,
    plans: &[LoopInput],
    directs: &[Box<[DirectCallee]>],
) -> Vec<u32> {
    std::iter::once(function_id)
        .chain(
            plans
                .iter()
                .flat_map(|plan| plan.unit.frames.iter().map(|frame| frame.target.function)),
        )
        .chain(
            directs
                .iter()
                .flat_map(|direct| direct.iter().map(|callee| callee.target.function)),
        )
        .collect()
}

/// Starts the loop's lowering on the code generator's thread. The job reads the plans' direct callees by pointer
/// (`directs`), which the pending region keeps, so it is guarded.
#[cfg(feature = "jit")]
fn spawn_loop_job(job: LoopJob) -> quench_runtime::vm::jit_backend::OffThread<Option<LoopLowered>> {
    quench_runtime::vm::jit_backend::OffThread::guarded(job, |job: LoopJob| {
        let header = job.plans.first().map_or(0, |plan| plan.span.0 as u32);
        let _mark = quench_runtime::trace::CompileMark::begin(
            "u-jit",
            "region",
            job.function_id,
            header,
            || {
                job.plans
                    .iter()
                    .map(|plan| plan.span.1 + 1 - plan.span.0)
                    .sum()
            },
        );
        job.run()
    })
}

/// An execution-only build (no `jit`) starts no run-time region compile.
#[cfg(feature = "jit")]
#[allow(clippy::too_many_arguments)]
pub(crate) fn start_osr_region_compiled(
    region: &LoopRegion,
    views: super::ElementViews,
    observation: &Observation<'_>,
    tiers: &'static Tiers,
    program: &ResidualProgram,
    function_id: u32,
    helpers: LaneHelpers,
    global_reads: &mut dyn FnMut(
        &lane_unit::Unit,
        GlobalTable,
    ) -> quench_runtime::vm::global_facts::GlobalReads,
    (widened, stores): (
        &[usize],
        Option<&quench_runtime::vm::method_cache::AtomBits>,
    ),
    mut calls: RegionCalls,
    base: bool,
    admitted: super::admission::CompiledUnit,
    mut online: Option<OsrOnline<'_>>,
) -> Option<PendingOsrRegion> {
    if !cfg!(feature = "jit") {
        return None; // no run-time compile without the JIT: only image bodies run natively
    }
    let isa = quench_runtime::vm::jit_backend::target_isa()?;
    // The word the code reads where a call may have changed a Stable fact it folded (`Known::invalidation`).
    let invalidation = Invalidation::default();
    // The b-jit's rows hold global slots where the VM and the program run specialized (`stores` is that fact).
    let globals = (base && region.inlining.is_none() && stores.is_some()).then(|| {
        global_reads(
            &loop_unit(program.function(function_id as usize)),
            GlobalTable::Base,
        )
    });
    // The field sites' loads the observation recorded, which its facts name (`OsrFacts::observed`): a
    // shape compaction retires the region, so its inline-cache rows may patch these shapes in.
    let fields = loop_fields(region, observation);
    let mut row_fields = fields.clone();
    stored_after_reads(region.instructions(), &mut row_fields);
    let reads = |site: u16| {
        row_fields
            .get(usize::from(site))
            .cloned()
            .flatten()
            .unwrap_or_default()
    };
    // A field site the observation recorded a load for is filled, so its packed field rows may run direct
    // (`function::feedback_admits`); a loop's rows need the same admission a body's do.
    let filled = |site: u16| !reads(site).is_empty();
    let filled = stores.is_some().then_some(&filled as &dyn Fn(u16) -> bool);
    let reads = stores
        .is_some()
        .then_some(&reads as &dyn Fn(u16) -> Vec<NativeFieldLoad>);
    let shapes = loop_shapes(region, observation);
    // The constants a non-Number `LoadConst` row writes as it is (`base_region::decode::value_row`), as a body's rows do: the
    // VM's own where the compile has them, else the immediates alone. With none, every `null` or `true` load in a loop
    // was a helper step, which the stitch refuses in a loop (`interprets in the loop`), so the whole region was refused.
    let constants = osr_constants(program, online.as_ref());
    let known = super::base_region::Known {
        program,
        stores,
        reads,
        adds: None,
        names: None,
        invalidation: Some(invalidation.address()),
        constants: &constants,
        typeof_names: &[],
        instanceofs: None,
        presences: None,
        fields: filled,
        globals: globals.as_ref(),
        stitch: &tiers.stitch,
        classes: &[],
        shapes: &shapes,
    };
    let unit_calls = std::mem::take(&mut calls.direct);
    if let Some(decided) = fast_pending(
        region,
        views,
        known,
        widened,
        observation,
        helpers,
        (function_id, calls, invalidation.clone()),
        base,
    ) {
        return decided;
    }
    let (plans, directs) = loop_inputs(
        program,
        region,
        function_id,
        observation,
        global_reads,
        widened,
        &unit_calls,
        (&fields, online.as_mut()),
    );
    // What the plans took from the VM, which still holds where the code publishes (`PendingOsrRegion::taken`).
    let taken = taken_plans(&plans, &fields);
    let functions = loop_functions(function_id, &plans, &directs);
    let facts = loop_facts(observation, program, &functions);
    let job = LoopJob {
        program: program.detached(&functions),
        plans,
        fields,
        facts,
        isa,
        function_id,
        helpers,
        views,
        tiers,
        admitted,
        held: stores.map(|names| (names.clone(), invalidation.address())),
        online: online.map(|online| (online.atoms, online.constants, invalidation.address())),
    };
    // The job reads the plans' direct callees by pointer (`directs`), which the pending region keeps: guarded.
    let code = spawn_loop_job(job);
    let watch = Rc::new(quench_runtime::code_dependencies::PublishedCode::new(()));
    let call_frame = (
        program.function(function_id as usize).registers,
        invalidation,
    );
    Some(PendingOsrRegion {
        code,
        watch,
        header: region.header,
        facts: OsrFacts::observed(observation),
        crossing: super::Crossing::General,
        resumes: super::base_region::ResumeTable::empty(),
        calls: None,
        directs,
        call_frame,
        taken,
        function: function_id,
    })
}

#[quench_macros::ext(PendingOsrRegionOps1)]
impl PendingOsrRegion {
    /// Subscribes its watch to the facts its code names; whether they hold.
    pub(crate) fn watch(
        &self,
        facts: &mut quench_runtime::vm::tier_queries::FactWatch<'_>,
        programs: &quench_runtime::vm::program_store::ProgramStore,
    ) -> bool {
        facts.hold_roots(&self.watch, self.facts.roots.clone());
        let watch: Rc<dyn quench_runtime::code_dependencies::DependentCode> = self.watch.clone();
        self.facts.subscribe(&watch, facts)
            && programs.subscribe_root_constants(&self.facts.root_programs(), &watch)
    }

    /// The watch a collection that frees any of the callees its code names retires, and those callees
    /// (`ProgramStore::note_pending_native_calls`): while it lowers, those of every plan it may take.
    pub(crate) fn native_calls(
        &self,
    ) -> (
        Rc<quench_runtime::code_dependencies::PublishedCode<()>>,
        Box<[quench_runtime::value::Value]>,
    ) {
        let identities = match &self.calls {
            Some(calls) => calls.identities(),
            None => self
                .directs
                .iter()
                .flat_map(|direct| direct.iter().map(|callee| callee.callee))
                .collect(),
        };
        (self.watch.clone(), identities)
    }

    /// Makes it stale where its code names shape ids, which a compaction renumbers.
    pub(crate) fn retire_named_shapes(&self) {
        if !self.facts.shape_dependencies.is_empty() {
            self.watch.retire();
        }
    }

    /// What its compile came to, or itself while its code lowers and compiles. A Cranelift
    /// region's Stable facts and roots are its lowering's, which the watch takes here: a fact
    /// that changed while it lowered (a method cache naming an atom it stores in place) fails
    /// the subscription and the code is stale.
    /// A plan that folded Stable facts publishes where the VM still answers what it took (`TakenPlan::holds`).
    pub(crate) fn poll(
        mut self: Box<Self>,
        vm: &mut quench_runtime::vm::Vm,
        program: Option<&ResidualProgram>,
    ) -> Result<OsrCompile, Box<Self>> {
        let lowered = match self.code.poll() {
            std::task::Poll::Pending => return Err(self),
            std::task::Poll::Ready(_) if !self.watch.is_published() => {
                return Ok(OsrCompile::Stale);
            }
            std::task::Poll::Ready(Some(Some(lowered))) => lowered,
            std::task::Poll::Ready(_) => return Ok(OsrCompile::Failed),
        };
        let LoopLowered {
            plan,
            stable,
            roots,
            clif,
            code,
        } = lowered;
        if self
            .taken
            .get(plan)
            .and_then(Option::as_ref)
            .is_some_and(|taken| {
                !program.is_some_and(|program| taken.holds(vm, program, self.function))
            })
        {
            return Ok(OsrCompile::Stale);
        }
        let (mut facts, programs) = vm.fact_watch();
        let Ok(code) = code else {
            return Ok(OsrCompile::Failed);
        };
        let calls = match self.calls.take() {
            Some(calls) => calls,
            None => {
                let (registers, invalidation) = self.call_frame.clone();
                let direct = self
                    .directs
                    .get_mut(plan)
                    .map(std::mem::take)
                    .unwrap_or_default();
                let calls = if direct.is_empty() {
                    CallCode::holding(invalidation)
                } else {
                    CallCode::of((Vec::new(), direct, Vec::new()), registers, invalidation)
                };
                self.facts.roots = roots;
                self.facts.stable = stable;
                self.facts.calls = LaneDependencies::of(std::iter::empty(), &calls.direct);
                facts.hold_roots(&self.watch, self.facts.roots.clone());
                let watch: Rc<dyn quench_runtime::code_dependencies::DependentCode> =
                    self.watch.clone();
                if !self
                    .facts
                    .calls
                    .subscribe(&self.facts.stable, &watch, &mut facts)
                    || !programs.subscribe_root_constants(&self.facts.root_programs(), &watch)
                {
                    return Ok(OsrCompile::Stale);
                }
                calls
            }
        };
        let Self {
            header,
            facts,
            crossing,
            resumes,
            ..
        } = *self;
        let Some((memory, entry)) = publish_body(&code) else {
            return Ok(OsrCompile::Failed);
        };
        super::entry_cell::reserve_lane_scratch(calls.window());
        if let (Some(directory), Some(clif)) = (native_dump_directory(), clif) {
            dump_native_code(directory, DumpSite::Loop { header }, &memory, &clif);
        }
        Ok(OsrCompile::Done(CompiledOsrRegion {
            code: memory,
            entry,
            facts,
            crossing,
            resumes,
            calls,
            parked: std::cell::Cell::new(None),
            made: std::cell::Cell::new(false),
            region_calls: std::cell::OnceCell::new(),
            dense: std::cell::Cell::new(Vec::new()),
            stamp: std::cell::Cell::new(None),
        }))
    }
}

#[cfg(test)]
#[path = "osr_compile/math_replacement_tests.rs"]
pub(crate) mod math_replacement_tests;
#[cfg(test)]
#[path = "osr_compile/method_tests.rs"]
pub(crate) mod method_tests;
#[cfg(test)]
#[path = "osr_compile/tests.rs"]
pub(crate) mod tests;
