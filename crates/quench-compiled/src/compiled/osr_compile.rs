//! Loop-region code compiled beside the program: the loop runs in the lane while the code
//! generator's thread compiles, and the next look publishes the code.

use super::base_region::function::{Body, BodySpec, build_region};
use super::lane_compile::LaneDependencies;
use super::region_facts::StableFacts;
use super::tier_policy::Tiers;
use super::{
    CompiledOsrRegion, DumpSite, LaneHelpers, LoopRegion, NativeCompileRejection, NativeFieldLoad,
    Observation, dump_native_code, lane_unit, native_dump_directory, publish_body,
};
use crate::compiled_ext_traits::*;
use quench_edge::ShapeId;
use quench_rows::Dep;
use quench_runtime::code_dependencies::Invalidation;
pub mod base_pending;
pub mod full_pending;
pub mod loop_shapes;
pub mod pending;
pub use base_pending::loop_pending;
use loop_shapes::*;
pub use pending::PendingOsrRegionOps1;

pub mod calls;
use super::DirectCallee;
pub use calls::{CallCode, RegionCalls};
use quench_runtime::bytecode::{FieldLookup, Function, ResidualProgram};
use std::rc::Rc;

pub use quench_runtime::vm::engine_types::OsrFacts;

/// A loop region whose code compiles on the code generator's thread, as V8 compiles OSR code
/// concurrently: compiling on the loop's own thread stalled it 2 ms a region (Box2D --jit:
/// 34 ms of a 733 ms run). Its facts are the observation's at the start, to which `watch`
/// subscribes: a shape compaction or a slot widening meanwhile discards the code.
pub struct PendingOsrRegion {
    /// Its lowering and code on the code generator's thread; a drop waits for the lowering,
    /// which reads `directs` by pointer. First, so it drops before them.
    pub code: quench_runtime::vm::native_code::OffThread<Option<LoopLowered>>,
    pub watch: Rc<quench_runtime::code_dependencies::PublishedCode<()>>,
    pub header: u32,
    pub facts: OsrFacts,
    /// What a run of the code builds around it.
    pub crossing: super::Crossing,
    /// Where a run may re-enter the code mid-region.
    pub resumes: super::base_region::ResumeTable,
    /// The facts the region's entry assumes of its registers (`Body::entry`).
    pub entry_facts: quench_runtime::vm::engine_types::FrameFacts,
    /// The code offset of its proven entry (`CompiledOsrRegion::proven_entry`), where its code has one.
    pub proven_entry: Option<usize>,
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
pub struct LoopLowered {
    plan: usize,
    stable: StableFacts,
    roots: quench_runtime::folded_roots::FoldedRoots,
    clif: Option<String>,
    /// The row table of the code (`link::row_map`), empty unless dumping.
    rows: String,
    /// The exit census of the code's classified residual (`checks_certificate::b_jit_exits`).
    certificate: quench_rows::residual::Certificate,
    code: Result<Vec<u8>, NativeCompileRejection>,
}

/// What a background loop-region compile came to.
pub enum OsrCompile {
    Done(Box<CompiledOsrRegion>),
    /// A fact it took changed meanwhile: the next entry may compile from fresh facts.
    Stale,
    /// The compile produced no code, and why.
    Failed(super::Refusal),
}

/// The function's full decoded code as a plain lane unit: the loop coverage selects
/// `header..=backedge`, so every other PC is an exact-PC exit and the loop's PCs stay the
/// function's.
pub fn loop_unit(function: &Function) -> lane_unit::Unit {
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
    fn observed(observation: &Observation) -> Self {
        let loads = || observation.native_field_loads.iter().flatten();
        let mut shape_dependencies: Vec<_> = loads()
            .flat_map(|field| field.shape().into_iter().chain(field.holder.map(ShapeId::from_raw)))
            .collect();
        shape_dependencies.sort_unstable();
        shape_dependencies.dedup();
        let mut departure_shapes: Vec<Dep> = loads()
            .filter_map(|field| field.holder.map(ShapeId::from_raw))
            .map(Dep::shape)
            .collect();
        departure_shapes.sort_unstable();
        departure_shapes.dedup();
        let mut slot_dependencies: Vec<_> = loads()
            .filter_map(|field| field.slot_dependency())
            .collect();
        slot_dependencies.sort_unstable_by_key(|dependency| (dependency.shape, dependency.slot));
        slot_dependencies.dedup();
        Self {
            local_views: Box::default(),
            shape_dependencies,
            departure_shapes,
            slot_dependencies,
            roots: Default::default(),
            stable: StableFacts::default(),
            calls: LaneDependencies::default(),
        }
    }
}

/// The inputs to BaseJIT's loop compile (`start_osr_region`), as one value.
pub struct LoopCompile<'a> {
    pub region: &'a LoopRegion,
    pub target: quench_rows::depth::Depth,
    pub views: Option<super::ElementViews>,
    pub observation: &'a Observation,
    pub tiers: &'static Tiers,
    pub program: &'a quench_runtime::bytecode::ResidualProgram,
    pub function_id: u32,
    pub helpers: LaneHelpers,
    /// What each by-name global access of the function takes (`Vm::global_table`, the b-jit's), where the code
    /// may hold Stable facts (`stores`) and the region inlines nothing.
    pub globals: Option<quench_runtime::vm::global_facts::GlobalReads>,
    /// The loads a field cache site proves now (`Vm::native_field_read_descriptors`), read on demand for each site
    /// a row decodes, the inlined callees' included: the live cache a base body's rows read too.
    pub reads: &'a dyn Fn(u16) -> Vec<std::rc::Rc<NativeFieldLoad>>,
    pub stores: bool,
    pub calls: RegionCalls,
}

/// Starts compiling a loop region's code over its entry's element views, or why it builds none
/// (`Refusal`; `NoJit` without the JIT's routes, `jit_routes`).
pub fn start_osr_region(compile: LoopCompile<'_>) -> Result<PendingOsrRegion, super::Refusal> {
    let route = crate::compiled::jit_route_table::jit().ok_or(super::Refusal::NoJit)?;
    (route.region)(compile)
}

/// `start_osr_region`'s route, which `jit_routes` installs.
pub type RegionStart = for<'a> fn(LoopCompile<'a>) -> Result<PendingOsrRegion, super::Refusal>;
