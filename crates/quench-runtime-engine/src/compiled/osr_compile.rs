//! Loop-region code compiled beside the program: the loop runs in the lane while the code
//! generator's thread compiles, and the next look publishes the code.

use super::lane_compile::LaneDependencies;
use super::region_facts::StableFacts;
use super::tier_policy::Tiers;
use super::{
    CompiledOsrRegion, DumpSite, LaneHelpers, LoopRegion, NativeCompileRejection, NativeFieldLoad,
    Observation, dump_native_code, lane_unit, native_dump_directory, publish_body,
};
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::code_dependencies::Invalidation;
#[cfg(feature = "jit")]
mod b_jit;
mod loop_shapes;
#[cfg(feature = "jit")]
use b_jit::{LoopFacts, b_jit_globals, fast_pending, with_known};

pub(crate) mod calls;
pub(crate) mod inlined_unit;
use super::DirectCallee;
pub(crate) use calls::{CallCode, RegionCalls};
use quench_runtime::bytecode::{FieldLookup, Function, ResidualProgram};
use quench_runtime::vm::global_facts::{GlobalReads, GlobalTable};
use quench_runtime::vm::method_cache::AtomBits;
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
}

/// What a loop region's lowering and code generation came to: the plan it took (an index of
/// `PendingOsrRegion::directs`), the Stable facts and roots its code folded, its CLIF text where
/// dumps are on, and its code.
pub(crate) struct LoopLowered {
    plan: usize,
    stable: StableFacts,
    roots: quench_runtime::folded_roots::FoldedRoots,
    clif: Option<String>,
    /// The row table of the code (`link::row_map`), empty unless dumping.
    rows: String,
    code: Result<Vec<u8>, NativeCompileRejection>,
}

/// What a loop region's lowering takes from the VM to fold Stable facts under its code's
/// dependencies (`Division::Online`): the names method caches hold and the running program's constants.
pub(crate) struct OsrOnline {
    pub(crate) constants: Vec<quench_runtime::value::Value>,
}

/// What a background loop-region compile came to.
pub(crate) enum OsrCompile {
    Done(CompiledOsrRegion),
    /// A fact it took changed meanwhile: the next entry may compile from fresh facts.
    Stale,
    Failed,
}

/// The global reads a region's start takes from the VM, by table (`Vm::global_table`).
pub(crate) type GlobalReader<'a> = dyn FnMut(&lane_unit::Unit, GlobalTable) -> GlobalReads + 'a;

/// The widened slots of a loop (`widened`) and the atoms method caches name (`stores`).
pub(crate) type WidenedStores<'a, 'b> = (&'a [usize], Option<&'b AtomBits>);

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
    global_reads: &mut GlobalReader<'_>,
    widened_stores: WidenedStores<'_, '_>,
    calls: RegionCalls,
    base: bool,
    admitted: super::admission::CompiledUnit,
    online: Option<OsrOnline>,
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
    &mut GlobalReader<'_>,
    WidenedStores<'_, '_>,
    RegionCalls,
    bool,
    super::admission::CompiledUnit,
    Option<OsrOnline>,
) -> Option<PendingOsrRegion>;

#[cfg_attr(not(feature = "jit"), allow(unused_variables))]
pub(crate) fn compile_osr_region(
    region: &LoopRegion,
    views: super::ElementViews,
    observation: &Observation<'_>,
    tiers: &'static Tiers,
    program: &ResidualProgram,
    function_id: u32,
    helpers: LaneHelpers,
    global_reads: &mut GlobalReader<'_>,
    widened_stores: WidenedStores<'_, '_>,
    calls: RegionCalls,
    base: bool,
    _admitted: super::admission::CompiledUnit,
    online: Option<OsrOnline>,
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
            widened_stores,
            calls,
            base,
            online,
        )
    }
    #[cfg(not(feature = "jit"))]
    {
        None
    }
}

/// An execution-only build (no `jit`) starts no run-time region compile.
#[cfg(feature = "jit")]
pub(crate) fn start_osr_region_compiled(
    region: &LoopRegion,
    views: super::ElementViews,
    observation: &Observation<'_>,
    tiers: &'static Tiers,
    program: &ResidualProgram,
    function_id: u32,
    helpers: LaneHelpers,
    global_reads: &mut GlobalReader<'_>,
    (widened, stores): WidenedStores<'_, '_>,
    calls: RegionCalls,
    base: bool,
    online: Option<OsrOnline>,
) -> Option<PendingOsrRegion> {
    let _isa = quench_runtime::vm::jit_backend::target_isa()?;
    let invalidation = Invalidation::default();
    with_known(
        program,
        tiers,
        stores,
        b_jit_globals(region, program, function_id, base, stores, global_reads).as_ref(),
        &LoopFacts::of(region, observation, program, online),
        invalidation.address(),
        |known| {
            fast_pending(
                region,
                views,
                known,
                widened,
                observation,
                helpers,
                (function_id, calls, invalidation),
                base,
            )
        },
    )
    .flatten()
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
    pub(crate) fn poll(
        mut self: Box<Self>,
        vm: &mut quench_runtime::vm::Vm,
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
            rows,
            code,
        } = lowered;
        let (mut facts, programs) = vm.fact_watch();
        let Ok(code) = code else {
            return Ok(OsrCompile::Failed);
        };
        let Some(calls) = lowered_calls(&mut self, plan, stable, roots, &mut facts, programs)
        else {
            return Ok(OsrCompile::Stale);
        };
        match publish_lowered(*self, code, calls, (clif, rows)) {
            Some(region) => Ok(OsrCompile::Done(region)),
            None => Ok(OsrCompile::Failed),
        }
    }
}

/// The calls a lowered region's code owns: those the region took at its start where it has them, else
/// the direct callees of the plan the lowering took. `None` where a fact the code folds changed meanwhile
/// (the watch fails its subscription).
fn lowered_calls(
    pending: &mut PendingOsrRegion,
    plan: usize,
    stable: StableFacts,
    roots: quench_runtime::folded_roots::FoldedRoots,
    facts: &mut quench_runtime::vm::tier_queries::FactWatch<'_>,
    programs: &quench_runtime::vm::program_store::ProgramStore,
) -> Option<CallCode> {
    if let Some(calls) = pending.calls.take() {
        return Some(calls);
    }
    let (registers, invalidation) = pending.call_frame.clone();
    let direct = pending
        .directs
        .get_mut(plan)
        .map(std::mem::take)
        .unwrap_or_default();
    let calls = if direct.is_empty() {
        CallCode::holding(invalidation)
    } else {
        CallCode::of((Vec::new(), direct, Vec::new()), registers, invalidation)
    };
    pending.facts.roots = roots;
    pending.facts.stable = stable;
    pending.facts.calls = LaneDependencies::of(std::iter::empty(), &calls.direct);
    facts.hold_roots(&pending.watch, pending.facts.roots.clone());
    let watch: Rc<dyn quench_runtime::code_dependencies::DependentCode> = pending.watch.clone();
    (pending
        .facts
        .calls
        .subscribe(&pending.facts.stable, &watch, facts)
        && programs.subscribe_root_constants(&pending.facts.root_programs(), &watch))
    .then_some(calls)
}

/// Publishes a lowered region's code as the compiled region the next look enters, with its CLIF text and
/// row table dumped where dumps are on. `None` where the code cannot be published.
fn publish_lowered(
    pending: PendingOsrRegion,
    code: Vec<u8>,
    calls: CallCode,
    (clif, rows): (Option<String>, String),
) -> Option<CompiledOsrRegion> {
    let PendingOsrRegion {
        header,
        facts,
        crossing,
        resumes,
        ..
    } = pending;
    let (memory, entry) = publish_body(&code)?;
    super::entry_cell::reserve_lane_scratch(calls.window());
    if let Some(directory) = native_dump_directory() {
        dump_native_code(
            directory,
            DumpSite::Loop { header },
            &memory,
            clif.as_deref().unwrap_or(""),
            &rows,
        );
    }
    Some(CompiledOsrRegion {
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
    })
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
