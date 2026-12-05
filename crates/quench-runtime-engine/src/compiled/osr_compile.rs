//! Loop-region code compiled beside the program: the loop runs in the lane while the code
//! generator's thread compiles, and the next look publishes the code.

use super::base_region::function::{Body, BodySpec, build_region};
use super::lane_compile::LaneDependencies;
use super::region_facts::StableFacts;
use super::tier_policy::Tiers;
use super::{
    CompiledOsrRegion, DumpSite, LaneHelpers, LoopRegion, NativeCompileRejection, NativeFieldLoad,
    Observation, dump_native_code, lane_unit, native_dump_directory,
    publish_body,
};
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::code_dependencies::Invalidation;
mod base_pending;
mod loop_shapes;
mod pending;
use base_pending::loop_pending;
use loop_shapes::*;
pub use pending::PendingOsrRegionOps1;

pub(crate) mod calls;
pub(crate) mod inlined_unit;
use super::DirectCallee;
pub(crate) use calls::{CallCode, RegionCalls};
use quench_runtime::bytecode::{FieldLookup, Function, ResidualProgram};
use quench_runtime::vm::global_facts::GlobalTable;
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

/// The arguments of a loop region's compile (`compile_osr_region`), as one value.
pub(crate) struct LoopCompile<'a, 'o> {
    region: &'a LoopRegion,
    views: super::ElementViews,
    observation: &'a Observation<'o>,
    tiers: &'static Tiers,
    program: &'a quench_runtime::bytecode::ResidualProgram,
    function_id: u32,
    helpers: LaneHelpers,
    global_reads: &'a mut dyn FnMut(
        &lane_unit::Unit,
        GlobalTable,
    ) -> quench_runtime::vm::global_facts::GlobalReads,
    widened: &'a [usize],
    stores: Option<&'a quench_runtime::vm::method_cache::AtomBits>,
    calls: RegionCalls,
    base: bool,
    online: Option<OsrOnline>,
}

/// Starts compiling `region`'s code over its entry's element `views` from `observation`, or `None`
/// where it lowers no code (a typed plan hoisting no view would leave at an access), or without the JIT's routes (`jit_routes`).
/// A Cranelift region is planned here and lowered on the code generator's thread with its code (`LoopJob`): lowering on the loop's own thread stalled it as compiling did.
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
    &mut dyn FnMut(&lane_unit::Unit, GlobalTable) -> quench_runtime::vm::global_facts::GlobalReads,
    (
        &[usize],
        Option<&quench_runtime::vm::method_cache::AtomBits>,
    ),
    RegionCalls,
    bool,
    super::admission::CompiledUnit,
    Option<OsrOnline>,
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
    online: Option<OsrOnline>,
) -> Option<PendingOsrRegion> {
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

/// Starts the loop region's compile; an execution-only build (no `jit`) starts none.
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
    calls: RegionCalls,
    base: bool,
    _admitted: super::admission::CompiledUnit,
    online: Option<OsrOnline>,
) -> Option<PendingOsrRegion> {
    loop_pending(LoopCompile {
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
        online,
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
