//! The fast lane runs straight-line instructions whose whole effect is a
//! register write, a Wasm linear-memory access or a jump. No frame state is
//! published. The lane stops before any instruction that would collect, trap,
//! throw, call or touch a shared memory, and the general path executes that
//! instruction with its full semantics, so lane execution is always an exact
//! prefix of general execution.
//!
//! The lane runs a function's *lane view*: one [`LaneInstruction`] per
//! bytecode instruction, at the same index, derived once from the bytecode.
//! A record names its opcode's handler and carries the instruction's decoded
//! fields, so handlers neither decode packed fields nor look up a table.
//! Each handler ends by dispatching the next record's handler itself
//! (threaded dispatch), so each opcode predicts its successor at its own
//! branch. Where the build forms sibling calls (`quench_lane_tail_calls`), that
//! dispatch is `become`, a jump whatever the handler keeps on its stack, and a run of
//! handlers shares one stack frame; a helper of the default convention that a
//! handler calls returns where to continue (`Resumed`) for the handler to dispatch; otherwise
//! every handler returns to the lane loop. A taken safepoint jump spends one unit of
//! the run's fuel (`script_fuel_out`); once per batch it reaches `safepoint_at`, which
//! returns to the lane loop (unwinding the stack should a build not form a sibling call)
//! or leaves the lane where a collection is due or termination requested. A due
//! collection zeroes the fuel, so the next safepoint jump leaves; a termination request
//! from another thread raises the floor, read within one batch.
#[allow(unused_imports)]
use crate::ext_traits::*;
#[macro_use]
mod row_macros;
#[macro_use]
mod handler_macros;
#[macro_use]
mod miss_projection;
#[macro_use]
mod row_outcome;
use crate::compiled::tier_policy::Tiers;
use crate::compiled::{CALLEE_ACTIVATION_PENDING, NO_PENDING_ACTIVATIONS};
use crate::compiled::LaneExit;
use crate::engine_prelude::*;
use quench_runtime::bytecode::{Atom, FieldBase, Register};
use quench_runtime::bytecode::{
    FieldLayout, FieldStore, Function, ImmediateLayout, ImmediateRole, InstructionField,
    RegisterList, StoreReceiver, Traits, WideInstruction,
};
use quench_runtime::staged::{Concrete, Form, Step, op_kind::kind_types::BackEdge_, step_back_edge_of};
use quench_runtime::tier_surface::InlineObjectHeader;
use quench_runtime::value_vec::INLINE_PROPERTY_COUNT;
use quench_runtime::vm::dispatch_frame::{CallRecord, FrameHandle, Live, PendingGeneralCall};
use quench_runtime::vm::engine_types::{
    ACC_A, ACC_B, ACC_C, ActivationKind, ActivationShape, Admission, CONSTRUCT_PLANS, CallOperand,
    CallbackHeader, CallbackTrampoline, CalleeLeave, Completion, EMPTY_SCRIPT_CALL_TARGET,
    EnvironmentWindow, FIXED_ARGUMENT_COPIES, FieldOperand, ForOfTest,
    ForwardedResolution, FrameStorage, IndirectSlot, Ip, LANE_STACK_ACTIVATIONS, LaneBinding,
    LaneBody, LaneContext, LaneOperand, LaneWalks, LeafCall, LeafForm, MemoLeaf, MemoRead,
    MemoryView, NO_CALL_LINK, NO_FORWARDED_METHOD, NOTED_SITE_CALLEES, NativeBoundary, OuterWalk,
    PreparedEntry, PreparedShape, ReadMemo, Registers, SCRIPT_CALL_TARGETS_INITIAL,
    SCRIPT_TARGET_WAYS, ScriptActivation, ScriptGeneration, ScriptTargets, Slot, TargetBody,
    WIDEST_DIRECT_ACCESS, WINDOW_FILL_BLOCK, WasmRunTable,
};
pub(crate) use quench_runtime::vm::engine_types::{
    Activation, CONSTRUCT_PLAN_FIELDS, DeferredLaneCall, FieldSiteTier, JS_IMPORT_ARGUMENTS,
    JsImportPlan, KIND_OFFSET, LaneInstruction, LaneNativeCall, LaneRecoverySpace, LaneStack,
    LaneView, LoopSite, PlainFrames, PreparedLaneCallback, RegionDecline, ScriptCallTarget,
    SkippedForwarder, ToWasmCall, WINDOW_ENVIRONMENT, WINDOW_SLOTS, WINDOW_LOCALS, WINDOW_STORAGE,
    LaneRow, RecordDraft, RowKind, SpecializedRegion, record_kind, record_row,
};
use quench_runtime::vm::tier_events::Event;
#[cfg(feature = "lane")]
use quench_runtime::wasm::float::F64UnaryOperator;
use quench_runtime::wasm::integer::I32BinaryOperator;
use quench_runtime::wasm::memory::{MemoryLoad, MemoryStore};
use smallvec::SmallVec;
pub(crate) mod closure_targets;
pub(crate) mod proof;
pub(crate) mod edge_reads;
pub(crate) mod rewrite;
use rewrite::{requicken, requicken_at};
use closure_targets::target_entry;
pub(crate) mod window_records;
use window_records::{WindowRecord, window_local_handler, window_record};
pub(crate) mod lane_stack_growth;
pub(crate) mod native_frames;
use quench_runtime::vm::lane_activations::LaneActivations;
use quench_runtime::vm::lane_values::{self, HEAP_WINDOW};
pub(crate) mod this_binding;
use this_binding::{LeafReadClass, ThisBinding};
pub(crate) mod loop_fields;
use loop_fields::loop_field_stores;
pub(crate) mod construct_plan;
pub(crate) mod super_chain;
use super_chain::super_construction;
pub(crate) mod accessor_protocol;
pub(crate) mod completions;
pub(crate) mod proxy_traps;
pub(crate) mod setters;
use accessor_protocol::AccessorCall;
use completions::*;
use construct_plan::{
    ConstructPlan, ConstructPlanKind, EMPTY_CONSTRUCT_PLAN, add_stores_in_lane,
    construct_argument_in_lane, construct_plan_index, holding_construct_plan,
    holding_construct_plan_index, initialize_stores_in_lane, planned_construction,
    planned_construction_in_lane, planned_inline_quick_in_lane, record_forwarded_resolution,
    return_constructed_in_lane, watch_construct_plan,
};
pub(crate) mod lane_capture_store;
pub(crate) mod list_calls;
pub(crate) mod loop_runs;
pub(crate) mod unary_values;
use list_calls::{apply_binding_in_lane, list_binding_in_lane, spread_native_call_in_lane};
use unary_values::{unary_value, unary_values};
#[cfg(test)]
#[path = "dispatch_fast/primitive_bench/activations.rs"]
pub(crate) mod activation_primitives;
pub(crate) mod body_calls;
pub(crate) mod helper_return;
pub(crate) mod body_forms;
#[cfg(test)]
#[path = "dispatch_fast/primitive_bench/commutative_reads.rs"]
pub(crate) mod commutative_read_primitives;
#[cfg(test)]
#[path = "dispatch_fast/primitive_bench/indexed_forwarding.rs"]
pub(crate) mod indexed_forwarding_primitives;
#[path = "lane_body_stats.rs"]
pub(crate) mod lane_body_stats;
pub(crate) mod proven_callees;
pub(crate) use body_calls::{body_call_helper, body_construct_helper};
#[path = "operand_feedback.rs"]
pub(crate) mod operand_feedback;
use operand_feedback::note_operands;
#[cfg(feature = "lane")]
use operand_feedback::{has_operand_feedback, seed_declared_feedback};
#[path = "body_tier_in_lane.rs"]
pub(crate) mod body_tier_in_lane;
#[path = "loop_tier.rs"]
pub(crate) mod loop_tier;
use quench_runtime::vm::engine_types::LaneLeaves;
use loop_tier::loop_compile_in_lane;
/// The context words below register 0 (`staged::frame`, the one source of the frame layout).
use quench_runtime::staged::frame::{
    CONTEXT_BODY, CONTEXT_CALL, CONTEXT_CALLEE, CONTEXT_CALLER_BASE, CONTEXT_CALLER_REGISTERS,
    CONTEXT_CAPTURE, CONTEXT_ENV, CONTEXT_PACKED, CONTEXT_THIS,
};
/// The tags of `ActivationKind`: the discriminants, which emitted code writes as the first
/// word of the kind (`NATIVE_TAG`) and the lane reads to tell a native frame from an activation.
/// The widest access a lane record makes directly.
pub use quench_runtime::vm::engine_types::copy_arguments;
pub use quench_runtime::vm::engine_types::fill_window;
pub(crate) mod call_entry;
use call_entry::CallEntry;
// Recognized once per target, as it resolves; no operation runs them.
#[path = "call_body_forms.rs"]
pub(crate) mod call_body_forms;
use call_body_forms::{body_entry, leaf_body};
/// A `ConstructPlan::epoch` no epoch reaches: the entry plans nothing.
#[path = "dispatch_fast/lane_frame.rs"]
pub(crate) mod lane_frame;
pub(crate) mod protocol_misses;
use protocol_misses::*;
pub(crate) mod derived_frames;
pub(crate) mod local_fields;
use local_fields::local_field_handler;
pub(crate) mod window_bodies;
pub(crate) mod lane_reads;
pub(crate) mod loop_body;
pub(crate) mod loop_resume;
use lane_frame::{
    FLAG_LOOP, FLAG_NAME_GLOBAL, FLAG_NAME_GLOBAL_SCOPED, FLAG_NAME_INTRINSIC, FLAG_NAME_LEXICAL,
    FLAG_NAME_NATIVE, FLAG_NAME_UNDEFINED, FLAG_ROOT, FLAG_SCOPE, FLAG_SET, FLAG_UNREAD,
    FLAG_ORDINARY, FLAG_WINDOW, admits_row, is_row, jump_row, jumps_by_row, name_row, operator_row, plain_row,
    operator_int32_key, protocol_family, protocol_handler, returning_operator_miss,
    returning_operator_row, row_near,
    row_produces,
};
use loop_body::LoopBody;
pub(crate) mod capture_append;
pub(crate) mod mapped_windows;
pub(crate) mod string_case_filter;
use quench_runtime::staged::HINTED_FORM;
#[path = "vector_region.rs"]
pub(crate) mod vector_region;
pub(crate) mod wasm_instance;
#[cfg(feature = "lane")]
use wasm_instance::lane_instance_binding_memory;
pub(crate) mod inlined_views;
pub(crate) mod leaf_calls;
use leaf_calls::{
    AdmittedWindow, LeafEntryArgs, complete_leaf_in_lane, lane_enter_leaf, leaf_arm,
    materialize_running_leaf_in_lane,
};
pub(crate) mod named_keys;
pub(crate) mod wasm_calls;
pub(crate) mod wasm_exports;
use named_keys::named_key_element;
use wasm_calls::{known_call_handler, reference_call_handler};
use wasm_exports::LaneExportCall;
pub(crate) mod in_place_natives;
pub(crate) mod root_bindings;
use root_bindings::frame_capture_at_root;
pub(crate) mod generator_yields;
pub(crate) mod getters;
pub(crate) mod lane_frames;
pub(crate) mod lane_roots;
pub(crate) mod lane_stack_trace;
pub(crate) mod lane_trace;
pub mod native_calls;
pub(crate) mod regexp_calls;
use lane_frames::{ActivationView, SidePayload};
pub(crate) mod frame_walk;
pub(crate) mod lane_eval;
pub mod scoped_names;
pub(crate) mod window_owner;
pub(crate) mod with_scopes;
use lane_roots::LaneRoot;
use lane_roots::LaneStart;
pub(crate) mod async_requests;
pub(crate) mod generator_windows;
use generator_windows::generator_returned_in_lane;
pub(crate) mod array_steps;
pub(crate) mod name_probe;
pub(crate) mod raised_windows;
use name_probe::probe_handler;
pub(crate) mod family_helpers;
pub(crate) mod value_steps;
#[cfg_attr(not(feature = "jit"), allow(unreachable_code, unused_variables))]
pub(crate) mod vm_steps;
pub(crate) mod handler_edges;
use array_steps::*;
use native_calls::{math_field_call_handlers, native_call_handler, reflect_get_call_handler};
pub(crate) mod wasm_gc;
pub(crate) use crate::compiled::direct_callee::{direct_callee_in_lane, direct_callees_in_lane};
#[cfg(feature = "lane")]
use crate::compiled::tier_policy::{LANE_ENTRY_MIN_CALL_RUN, LANE_ENTRY_MIN_RUN};
/// Derive a function's lane view from its bytecode and its program's
/// constants.
#[cfg(feature = "lane")]
use crate::jit_routes::handler_in_lane;
use quench_runtime::bytecode::FORWARDED_APPLY_ARGUMENTS;
pub(crate) mod int_kinds;
pub(crate) mod int_steps;
pub(crate) mod lane_dispatch;
use lane_dispatch::dispatch_in_lane;
#[cfg(test)]
pub(crate) mod instruction_set_tests;
pub(crate) mod on_demand_metadata;
#[cfg(test)]
pub(crate) mod update_fusion_tests;
use on_demand_metadata::{completes_return_in_lane, record_late_call};
#[cfg(test)]
pub(crate) mod getter_site_tests;
#[cfg(test)]
pub(crate) mod leaf_call_tests;
#[cfg(test)]
pub(crate) mod numeric_pair_tests;
#[cfg(test)]
pub(crate) mod retirement_tests;
mod this_trust;
#[allow(unused_imports)]
pub use this_trust::*;
mod lane_context;
#[allow(unused_imports)]
pub use lane_context::*;
mod operands_and_in_place;
#[allow(unused_imports)]
pub use operands_and_in_place::*;
mod binary_operands;
#[allow(unused_imports)]
pub use binary_operands::*;
mod indexed_rows;
#[allow(unused_imports)]
pub use indexed_rows::*;
mod captures_and_literals;
#[allow(unused_imports)]
pub use captures_and_literals::*;
mod field_bases;
#[allow(unused_imports)]
pub use field_bases::*;
mod field_sites;
#[allow(unused_imports)]
pub use field_sites::*;
mod field_hints_and_polymorphic;
#[allow(unused_imports)]
pub use field_hints_and_polymorphic::*;
mod nested_reads;
#[allow(unused_imports)]
pub use nested_reads::*;
mod field_activations;
#[allow(unused_imports)]
pub use field_activations::*;
mod loop_native_runs;
pub(crate) use loop_native_runs::relink_refused_jumps;
#[allow(unused_imports)]
pub use loop_native_runs::*;
mod loop_regions;
#[allow(unused_imports)]
pub use loop_regions::*;
mod inlined_regions;
#[allow(unused_imports)]
pub use inlined_regions::*;
mod frame_memory_and_safepoints;
#[allow(unused_imports)]
pub use frame_memory_and_safepoints::*;
mod script_call_rows;
#[allow(unused_imports)]
pub use script_call_rows::*;
mod forwarded_calls;
#[allow(unused_imports)]
pub use forwarded_calls::*;
mod lane_native_calls;
#[allow(unused_imports)]
pub use lane_native_calls::*;
mod frame_calls_and_construction;
#[allow(unused_imports)]
pub use frame_calls_and_construction::*;
mod construction_activations;
#[allow(unused_imports)]
pub use construction_activations::*;
mod kept_arguments;
#[allow(unused_imports)]
pub use kept_arguments::*;
mod body_entry;
#[allow(unused_imports)]
pub use body_entry::*;
mod plain_entry;
#[allow(unused_imports)]
pub use plain_entry::*;
mod planned_constructs;
mod window_activation;
#[allow(unused_imports)]
pub use planned_constructs::*;
#[allow(unused_imports)]
pub use window_activation::*;
mod body_targets_and_rooms;
#[allow(unused_imports)]
pub use body_targets_and_rooms::*;
mod body_exits;
#[allow(unused_imports)]
pub use body_exits::*;
mod cell_bodies_and_windows;
#[allow(unused_imports)]
pub use cell_bodies_and_windows::*;
mod environment_activation;
#[allow(unused_imports)]
pub use environment_activation::*;
mod window_environments;
#[allow(unused_imports)]
pub use window_environments::*;
mod keeping_activations;
#[allow(unused_imports)]
pub use keeping_activations::*;
mod returns_and_completion;
#[allow(unused_imports)]
pub use returns_and_completion::*;
mod read_memos;
#[allow(unused_imports)]
pub use read_memos::*;
mod async_and_frame_calls;
#[allow(unused_imports)]
pub use async_and_frame_calls::*;
mod handlers_and_fits;
#[allow(unused_imports)]
pub use handlers_and_fits::*;
mod local_rows;
#[allow(unused_imports)]
pub use local_rows::*;
mod lane_view_derivation;
#[allow(unused_imports)]
pub use lane_view_derivation::*;
mod loop_site_installation;
#[allow(unused_imports)]
pub use loop_site_installation::*;
mod operator_specialization;
pub(crate) mod quickening;
#[allow(unused_imports)]
pub use operator_specialization::*;
mod window_and_frame_specialization;
#[allow(unused_imports)]
pub use window_and_frame_specialization::*;
mod prepared_entries;
#[allow(unused_imports)]
pub use prepared_entries::*;
pub(crate) mod activations;
mod call_misses;
pub(crate) mod call_target_resolution;
pub(crate) mod callback_runs;
mod cross_call_misses;
mod deferred_callbacks;
mod environment_steps;
mod field_define_rows;
mod field_read_rows;
mod field_tier_rows;
mod frame_pushes;
pub(crate) mod handler_table;
mod instruction_words;
mod keeping_calls;
pub(crate) mod lane_entry;
pub(crate) mod lane_plan_report;
pub(crate) mod lane_records;
mod lane_returns;
pub(crate) mod lane_runs;
pub(crate) mod lane_stack_frames;
pub(crate) mod lane_stack_storage;
mod lane_thread_state;
pub(crate) mod lane_views;
use lane_views::own_view_in_lane;
mod leaf_reads;
pub(crate) mod loop_continuation;
/// The lane entries the compiled tiers call over plain types (`compiled::lane_interface`).
mod compiled_entries;
mod materialization;
pub(crate) mod memo_leaves;
mod miss_handlers;
mod name_resolution_misses;
pub(crate) mod native_call_misses;
pub(crate) mod native_callbacks;
pub(crate) mod prepared_callbacks;
mod read_memo_rows;
pub(crate) mod registers;
mod resumption;
pub(crate) mod script_call_entries;
mod script_call_misses;
pub(crate) mod script_call_target_tables;
mod site_ids;
pub(crate) mod stack_access;
mod store_and_loop_rows;
pub(crate) use miss_handlers::general_step;
pub use {
    activations::*, call_target_resolution::*, callback_runs::*, deferred_callbacks::*,
    frame_pushes::*, handler_table::*, lane_entry::*, lane_plan_report::*,
    lane_records::*, lane_runs::*, lane_stack_frames::*, lane_stack_storage::*, lane_views::*,
    loop_continuation::*, materialization::*, memo_leaves::*, native_call_misses::*,
    native_callbacks::*, prepared_callbacks::*, registers::*, script_call_entries::*,
    script_call_target_tables::*, stack_access::*,
};
use {
    call_misses::*, cross_call_misses::*, keeping_calls::*, field_define_rows::*, field_read_rows::*,
    instruction_words::*, leaf_reads::*, miss_handlers::*, name_resolution_misses::*,
    store_and_loop_rows::*,
};
pub(crate) use {
    lane_returns::*, lane_thread_state::*, read_memo_rows::*, resumption::*, script_call_misses::*,
    site_ids::*,
};

/// The activation of a `passed_target_in_lane` with receiver `this` and the `passed` values:
/// an environment activation, a settling one (`begin_settling_in_lane`), a plain call's push where
/// the callee keeps nothing past its parameters, or a keeping one, which keeps them; either may
/// enter another program (`Completion::Cross`).
#[inline(always)]
pub(crate) fn activate_passed_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    passed: &[Value],
    this: Value,
) -> Result<(Registers, Ip), Ip> {
    if target.entry == CallEntry::Settles {
        // The promise's allocation follows the read, so a listed call's `Listed::Held` values are copied.
        let values = quench_runtime::vm::call_arguments::CallArguments::from_slice(passed);
        return begin_settling_in_lane(cx, (r, ip), target, values.as_slice(), this);
    }
    if target.entry == CallEntry::Environment {
        return quench_runtime::staged::call_activation::step_activation_of(
            &mut read_stage(cx),
            &mut LaneEnvironmentCall {
                cx,
                r,
                ip,
                target,
                passed,
                this,
                constructs: false,
            },
            (),
        );
    }
    activate_kept_in_lane::<true>(cx, r, ip, target, passed, this)
}

/// The lane `Call` record `i` completed with `value` (`call_complete::step_call_completed_of` over
/// `LaneCompleted`): in its result register, or returned from the caller for a call that returns its
/// result; the general path for `None`.
#[inline]
pub(crate) fn native_complete_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    i: &LaneInstruction,
    value: Option<Value>,
) -> Resumed {
    let Some(value) = value else {
        return Resumed::Exit(exit(cx, LaneExit::At(ip as usize)));
    };
    let mut call = lane_native_calls::LaneCompleted { cx, ip };
    quench_runtime::staged::call_complete::step_call_completed_of(
        &mut read_stage(cx),
        &mut call,
        i.a,
        value.to_bits(),
    )
}

/// The staged `BackEdge` row over a frame at a loop's edge (`LaneFrame::at_loop_edge`), which the loop
/// handlers of this module's children share: whether the edge continues plainly.
#[inline]
pub(crate) fn loop_edge_step(cx: *mut LaneContext, frame: &mut lane_frame::LaneFrame<ACC_NONE>) -> bool {
    let stage = &mut read_stage(cx);
    matches!(
        step_back_edge_of::<BackEdge_, _, _>(stage, frame, ()),
        Step::Value(_)
    )
}
