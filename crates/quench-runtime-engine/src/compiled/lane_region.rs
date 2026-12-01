//! The lane region specializer: Futamura's first projection of the interpreter onto one
//! JavaScript function, run on the function's frameless lane activations under Ershov's
//! online division (Linear TOD-1232).
//!
//! What the division makes static is folded, and each dynamic fact is proved once:
//!
//! - Every bytecode register is an SSA value in machine registers. The register file is
//!   read at entry and written back only where the region leaves.
//! - Shared semantic Type/Fact proofs select unboxed i32/f64 views. Read-only numeric
//!   inputs are proved once at region entry; definitions and CFG edges carry the proof.
//!   Tagged bits are rebuilt only where a tagged consumer or recovery needs them.
//! - Region-wide facts are proved at entry: the receiver's record, shape and storage, the
//!   shapes the receiver sites fold, the method-cache state stores need, and capture reads.
//! - Field sites fold their cache entries (shape and slot) and constants fold to immediates.
//!
//! The region leaves at the exact PC of any instruction it does not run, before any of
//! that instruction's effects, with the register file holding the interpreter's state; the
//! lane resumes there. Nothing in a run allocates, collects or calls guest code.
use super::object_slots::{
    CheckedObject, CheckedObjectTable, Emit, ObjectHeader, ObjectRecord, ObjectTable, emit,
};
use super::*;
use crate::compiled::regions;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::staged::typed_elements::{NativeKind, ViewKind};
use quench_runtime::staged::typed_view::{ViewAccess, prove_typed_view};
use quench_runtime::typed_ir::Division;
use quench_runtime::typed_ir::{
    BindingTime, Fact, Projection, Proof, Reentry, Representation, Type, VerifiedFact,
};
use quench_runtime::vm::specializer::Specializer;
use std::collections::{BTreeMap, BTreeSet};
/// The direct callees of a body's call sites, by unit PC.
/// The direct callees of each call site, by PC, in the order a chain of identity tests takes them
/// (`Lowering::polymorphic_call`); one for a site that is not polymorphic.
pub(crate) type DirectSites = BTreeMap<usize, Vec<*const DirectCallee>>;
use cranelift_codegen::entity::EntityRef;
use quench_runtime::dataflow::BitSet;

#[path = "lane_region/builtin_calls.rs"]
pub(crate) mod builtin_calls;
#[path = "lane_region/clif_census.rs"]
pub(crate) mod clif_census;
#[path = "lane_region/data_view_calls.rs"]
pub(crate) mod data_view_calls;
#[path = "lane_region/global_reads.rs"]
pub(crate) mod global_reads;
#[path = "lane_region/int_ranges.rs"]
pub(crate) mod int_ranges;
#[cfg(test)]
#[path = "lane_region/int_ranges_tests.rs"]
pub(crate) mod int_ranges_tests;
#[path = "lane_region/known_branches.rs"]
pub(crate) mod known_branches;
#[path = "lane_region/native_calls.rs"]
pub(crate) mod native_calls;
#[path = "lane_region/packed_ranges.rs"]
pub(crate) mod packed_ranges;
pub(crate) use native_calls::{
    IN_PLACE_CALL, LOOKUPS, inlines_in_loop, inlines_in_loop_call, native_method_call,
};
#[path = "lane_region/allocations.rs"]
pub(crate) mod allocations;
#[path = "lane_region/arithmetic.rs"]
pub(crate) mod arithmetic;
#[path = "lane_region/catches.rs"]
pub(crate) mod catches;
#[path = "lane_region/demand.rs"]
pub(crate) mod demand;
#[path = "lane_region/edges.rs"]
pub(crate) mod edges;
#[cfg(test)]
#[path = "lane_region/exit_tests.rs"]
pub(crate) mod exit_tests;
#[path = "lane_region/exits.rs"]
pub(crate) mod exits;
#[path = "lane_region/function_names.rs"]
pub(crate) mod function_names;
#[cfg(test)]
#[path = "lane_region/home_tests.rs"]
pub(crate) mod home_tests;
#[path = "lane_region/index_math.rs"]
pub(crate) mod index_math;
#[path = "lane_region/int_inputs.rs"]
pub(crate) mod int_inputs;
#[path = "lane_region/literals.rs"]
pub(crate) mod literals;
#[path = "lane_region/loop_versions.rs"]
pub(crate) mod loop_versions;
#[path = "lane_region/polls.rs"]
pub(crate) mod polls;
#[path = "lane_region/scalar.rs"]
pub(crate) mod scalar;
#[path = "lane_region/stable.rs"]
pub(crate) mod stable;
#[path = "lane_region/store_domains.rs"]
pub(crate) mod store_domains;
#[path = "lane_region/trips.rs"]
pub(crate) mod trips;
pub(crate) use store_domains::store_domains;
#[path = "lane_region/arguments.rs"]
pub(crate) mod arguments;
#[path = "lane_region/captures.rs"]
pub(crate) mod captures;
#[path = "lane_region/compare_jumps.rs"]
pub(crate) mod compare_jumps;
#[path = "lane_region/relocs.rs"]
pub(crate) mod relocs;
use captures::RootedRead;
use relocs::RelocKind;
pub(crate) use relocs::{atom_symbol, numeric_symbol};
#[path = "lane_region/bindings.rs"]
pub(crate) mod bindings;
#[path = "lane_region/call_frames.rs"]
pub(crate) mod call_frames;
#[path = "lane_region/constructions.rs"]
pub(crate) mod constructions;
#[path = "lane_region/declared.rs"]
pub(crate) mod declared;
#[path = "lane_region/dense_appends.rs"]
pub(crate) mod dense_appends;
#[path = "lane_region/dense_elements.rs"]
pub(crate) mod dense_elements;
#[path = "lane_region/field_plans.rs"]
pub(crate) mod field_plans;
#[path = "lane_region/field_reads.rs"]
pub(crate) mod field_reads;
#[path = "lane_region/frame.rs"]
pub(crate) mod frame;
#[path = "lane_region/frame_elements.rs"]
pub(crate) mod frame_elements;
#[path = "lane_region/frame_fields.rs"]
pub(crate) mod frame_fields;
#[path = "lane_region/frame_stores.rs"]
pub(crate) mod frame_stores;
#[path = "lane_region/headers.rs"]
pub(crate) mod headers;
#[path = "lane_region/hoisted_reads.rs"]
pub(crate) mod hoisted_reads;
#[path = "lane_region/loop_arrays.rs"]
pub(crate) mod loop_arrays;
#[path = "lane_region/loop_strings.rs"]
pub(crate) mod loop_strings;
#[path = "lane_region/number_domains.rs"]
pub(crate) mod number_domains;
#[path = "lane_region/own_constants.rs"]
pub(crate) mod own_constants;
#[path = "lane_region/virtual_objects.rs"]
pub(crate) mod virtual_objects;
pub(crate) use call_frames::ProvenCall;
use call_frames::{CallSite, DirectSite, Leave, ReturnSite, Site};
#[path = "lane_region/call_outs.rs"]
pub(crate) mod call_outs;
#[path = "lane_region/call_rows.rs"]
pub(crate) mod call_rows;
#[path = "lane_region/default_rows.rs"]
pub(crate) mod default_rows;
#[path = "lane_region/element_rows.rs"]
pub(crate) mod element_rows;
#[cfg(test)]
#[path = "lane_region/element_tests.rs"]
pub(crate) mod element_tests;
#[path = "lane_region/fixed_arrays.rs"]
pub(crate) mod fixed_arrays;
#[path = "lane_region/jumps.rs"]
pub(crate) mod jumps;
#[cfg(test)]
#[path = "lane_region/loop_shape_tests.rs"]
pub(crate) mod loop_shape_tests;
#[path = "lane_region/register_rows.rs"]
pub(crate) mod register_rows;
#[path = "lane_region/window_locals.rs"]
pub(crate) mod window_locals;
use loop_arrays::{ArraySource, LoopArray};
use loop_strings::{LoopString, StringVariables};
#[path = "lane_region/bound_this.rs"]
pub(crate) mod bound_this;
use super::emit_machine::Builds;
use field_plans::{LanePlans, LinkInput, with_read_plan};
use frame::EmitFrame;
use frame_fields::{FieldFacts, HeldRead, StableHold};
#[cfg(test)]
use polls::retain_closed_polls;
use polls::specialize_closed_polls;
use quench_runtime::staged::machine::{Binary, Extend, Lane, Relation, Unary};
use quench_runtime::staged::property::{StoreArm, StoreJoin, StorePlan};
use quench_runtime::typed_ir::IntRange;
pub(crate) use stable::StableFacts;

/// The call context, step dispatch and result words a lane body or trampoline reads and writes.
pub(crate) const DISPATCH: quench_runtime::staged::Access =
    quench_runtime::staged::Region::Dispatch.mutable();
pub(crate) const LANE_REGION_NAMESPACE: u32 = u32::from_be_bytes(*b"QLRG");
/// Inline scratch capacity for the small field-site sets typical of native units;
/// larger units spill normally, without a semantic or compilation limit.
const INLINE_FIELD_BINDINGS: usize = 4;
/// Common small effect frontiers stay inline; larger control-flow graphs spill normally.
const INLINE_EFFECT_EDGES: usize = 4;
/// Most blocks project only a few numbers; larger blocks spill without a limit.
const INLINE_NUMBER_PROJECTIONS: usize = 4;
/// A loop body usually indexes only a few arrays; more spill without a limit.
const INLINE_ARRAY_VIEWS: usize = 4;

/// The most numbers a block's projection list keeps before the oldest goes.
const NUMBER_LIST_LIMIT: usize = 4 * INLINE_NUMBER_PROJECTIONS;
/// The callees at which a register call is polymorphic.
const MIN_POLYMORPHIC_CALLEES: usize = 2;
/// The arms at which a register call with no callees is a closed set.
const MIN_CLOSED_SET_ARMS: usize = 2;
/// The PC of the instruction after the one that follows `pc`: `pc + 1` is `next`.
const AFTER_NEXT_PC: usize = 2;

/// A block reads the captures of a few inlined callees; more spill without a limit.
const INLINE_CAPTURE_ADMISSIONS: usize = 4;
/// A header and a short latch usually need only a few guarded inputs.
const INLINE_LOOP_INPUTS: usize = 4;
/// A jump's step proves a fact of one tested register, along one or both of its edges.
const INLINE_EDGE_REFINEMENTS: usize = 2;
/// The sums of int32 constants a truncated chain passes through (`Lowering::truncated_through_sums`):
/// from a product under 2^52, each adds under 2^31 and the doubles stay under 2^53.
const TRUNCATION_CHAIN: usize = 4;
/// Common native-entry failure status; a pure scalar miss restarts its call.
const NUMBER_ENTRY_MISS: i64 = 1;
/// The machine bytes an IR instruction of a lane body costs at most, measured over the V8-v7
/// bodies (6.7 to 7.3), which a plan's size is judged by before it compiles.
pub(crate) const LANE_BODY_CODE_BYTES_PER_IR: usize = 8;

pub(crate) use quench_runtime::vm::engine_types::TypeSummary;

impl Default for LoweredRegion {
    /// A region that lowered nothing (`LoweredLane`'s default): an empty function.
    fn default() -> Self {
        Self {
            number_result: None,
            function: ir::Function::new(),
            native: 0,
            fault_poll: false,
            hoists_arrays: false,
            stable: StableFacts::default(),
            summary: None,
            entry_types: Box::default(),
            exits: ExitTable::default(),
        }
    }
}

pub(crate) use quench_runtime::vm::engine_types::ElementViews;

#[quench_macros::ext(ElementViewsOps1)]
impl ElementViews {
    /// The views of arrays viewed both as `self` and as `other`: the same dense views, or typed
    /// views of the kind both name and of no kind where they differ; `None` for a mix.
    pub(crate) fn common(self, other: Self) -> Option<Self> {
        match (self, other) {
            (Self::Typed(left), Self::Typed(right)) => {
                Some(Self::Typed(if left == right { left } else { None }))
            }
            _ => (self == other).then_some(self),
        }
    }

    /// The kind a typed view's site observed.
    fn observed_kind(self) -> Option<quench_runtime::tier_surface::TypedArrayKind> {
        match self {
            Self::Typed(kind) => kind,
            // A double backing's words are a `Float64Array`'s.
            Self::Double => Some(quench_runtime::tier_surface::TypedArrayKind::Float64),
            Self::Dense => None,
        }
    }
}

impl<'f> Builds<'f> for Lowering<'_, 'f> {
    fn function_builder(&mut self) -> &mut FunctionBuilder<'f> {
        &mut self.builder
    }
}

/// Futamura's first projection for one region: the same `lower` a lane body, a static typed
/// region and a numeric region run, parameterized by its `RegionPlan`. AOT and JIT both call
/// this specializer; only the plan and the `VmFacts` division differ.
/// No entry-snapshot field reads: a lane body or a static typed region reads its fields
/// from the registers and caches, not from an OSR entry record.
pub(crate) static NO_ENTRY_FIELDS: [Option<u32>; 0] = [];

/// The proved loads of each field-cache site, flat and indexed by the site (`site_loads`).
pub(crate) type FieldSites = [Option<Vec<NativeFieldLoad>>];
/// The entry-record word of each unit PC whose field read the record answers, flat and
/// indexed by the PC.
pub(crate) type EntryWords = [Option<u32>];

impl Specializer for RegionSpecializer<'_> {
    type Residual = LoweredRegion;

    fn specialize(self, program: &ResidualProgram) -> Result<Self::Residual, String> {
        lower(program, &self).ok_or_else(|| {
            format!(
                "function {} does not lower under {:?}",
                self.function_id, self.plan
            )
        })
    }
}

thread_local! {
    /// The first reason this thread's current lowering declined, and its PC (`usize::MAX`: none).
    static DECLINED: std::cell::Cell<Option<(&'static str, usize)>> = const { std::cell::Cell::new(None) };
    /// The opcodes this thread's current lowering leaves at because it has no lowering for them.
    static UNLOWERED: std::cell::RefCell<std::collections::BTreeSet<String>> = const { std::cell::RefCell::new(std::collections::BTreeSet::new()) };
    /// Whether this thread's current lowering wrote a value whose lane disagrees with the
    /// register's representation (`register_define`): the register's variable is per representation,
    /// so the body is no well-formed lowering and is declined.
    static MISMATCH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The value types a checkable language set (`Lowering::conform_language`) may name beyond its families.
const CHECKED_KINDS: &[quench_runtime::ValueType] = &[
    quench_runtime::ValueType::Boolean,
    quench_runtime::ValueType::Undefined,
    quench_runtime::ValueType::Null,
    quench_runtime::ValueType::Object,
    quench_runtime::ValueType::Function,
    quench_runtime::ValueType::String,
];

/// The families, bits no `ValueType` names, a checkable language set may name: arrays and plain objects.
const CHECKED_FAMILIES: &[u16] = &[
    super::declared_checks::ARRAY,
    super::declared_checks::OBJECT_PLAIN,
];

#[path = "lane_region/kept_shapes.rs"]
pub(crate) mod kept_shapes;
#[path = "lane_region/loop_receivers.rs"]
pub(crate) mod loop_receivers;
#[cfg(test)]
#[path = "lane_region/lowering_tests.rs"]
pub(crate) mod lowering_tests;
#[cfg(test)]
#[path = "lane_region/slot_proof_tests.rs"]
pub(crate) mod slot_proof_tests;
#[cfg(test)]
#[path = "lane_region/tests.rs"]
pub(crate) mod tests;

#[path = "lane_region/binary_operators.rs"]
mod binary_operators;
#[path = "lane_region/call_completion.rs"]
mod call_completion;
#[path = "lane_region/conformance.rs"]
mod conformance;
#[path = "lane_region/entry_proofs.rs"]
mod entry_proofs;
#[path = "lane_region/field_accesses.rs"]
mod field_accesses;
#[path = "lane_region/instruction_steps.rs"]
mod instruction_steps;
#[path = "lane_region/loop_hoists.rs"]
mod loop_hoists;
#[path = "lane_region/loop_scans.rs"]
mod loop_scans;
#[path = "lane_region/region_driver.rs"]
mod region_driver;
#[path = "lane_region/region_types.rs"]
mod region_types;
#[path = "lane_region/region_walk.rs"]
mod region_walk;
#[path = "lane_region/register_state.rs"]
mod register_state;
#[path = "lane_region/relations_and_calls.rs"]
mod relations_and_calls;
#[path = "lane_region/sum_truncation.rs"]
mod sum_truncation;
use binary_operators::seed_constant_entries;
#[cfg(test)]
use loop_scans::record_field_forward;
use loop_scans::{
    LoopField, PendingUnit, before_copy, invariant_callee_read, invariant_reads, local_loops,
    loop_fields, move_root, reads_only, retains_array_views, successors,
};
pub(crate) use loop_scans::{RegionPlan, leaders, site_loads};
#[cfg(test)]
pub(crate) use region_driver::lower_request;
pub(crate) use region_driver::{
    AheadLeaves, BodyRequest, RegionSpecializer, entry_leave, flat_table, lower, lower_body,
};
use region_driver::{CensusMarks, Prepared, Taken, declined, note_mismatch};
use region_types::{
    Analysis, Declared, Effects, Flow, GuardExit, Hoists, Inputs, Liveness, LoopState, Step,
    StepWith, Values, numeric_instruction, register_offset,
};
pub(crate) use region_types::{
    Completion, Coverage, LoweredRegion, Lowering, boolean_word, cold_block, int_tagged,
    is_int_tagged, restartable_numeric_function, writes,
};
use register_state::{
    ArrayVariables, BinaryKinds, Entry, EntryCalls, FieldValue, HoistSite, InvariantRead,
    LocalProofs, LoopRead, LoopStore, NamedRead, NumberReturn, ReceiverRecovery, Registers, State,
    TaggedView, TypedProof, loop_carries,
};
pub(crate) use register_state::{LoweredLane, RegisterFact, call_results};
use sum_truncation::{
    admits_region, direct_callees, fault_poll_for, lane_liveness, language_kind_test,
    language_set_bits, latch_chain, linked_helpers, name_process_statics, proven_arms,
    set_field_operation, trace_jones,
};
