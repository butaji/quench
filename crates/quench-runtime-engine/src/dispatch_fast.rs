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
use crate::compiled::tier_policy::Tiers;
use crate::compiled::{CALLEE_ACTIVATION_PENDING, NO_PENDING_ACTIVATIONS};
use crate::engine_prelude::*;
use quench_runtime::bytecode::{
    FieldLayout, FieldStore, Function, ImmediateLayout, ImmediateRole, InstructionField,
    StoreReceiver, WideInstruction,
};
use quench_runtime::bytecode::{RegisterList, Traits};
use quench_runtime::staged::Form;
use quench_runtime::staged::compare::{IN_OPERATOR, INSTANCEOF_OPERATOR};
use quench_runtime::tier_surface::InlineObjectHeader;
use quench_runtime::value_vec::INLINE_PROPERTY_COUNT;
use quench_runtime::vm::dispatch_frame::PendingGeneralCall;
use quench_runtime::vm::engine_types::CallOperand;
use quench_runtime::vm::engine_types::EnvironmentWindow;
use quench_runtime::vm::engine_types::FieldOperand;
use quench_runtime::vm::engine_types::IndirectSlot;
use quench_runtime::vm::engine_types::Ip;
pub(crate) use quench_runtime::vm::engine_types::LaneInstruction;
use quench_runtime::vm::engine_types::LaneOperand;
pub(crate) use quench_runtime::vm::engine_types::LaneView;
use quench_runtime::vm::engine_types::LeafForm;
pub(crate) use quench_runtime::vm::engine_types::LoopSite;
use quench_runtime::vm::engine_types::NO_CALL_LINK;
use quench_runtime::vm::engine_types::NOTED_SITE_CALLEES;
pub(crate) use quench_runtime::vm::engine_types::RegionDecline;
use quench_runtime::vm::engine_types::TargetBody;
pub(crate) use quench_runtime::vm::engine_types::WINDOW_ENVIRONMENT;
pub(crate) use quench_runtime::vm::engine_types::WINDOW_SLOTS;
pub(crate) use quench_runtime::vm::engine_types::{WINDOW_LOCALS, WINDOW_STORAGE};
use quench_runtime::vm::iterators::InPlaceStep;
use quench_runtime::vm::tier_events::Event;
#[cfg(feature = "jit")]
use quench_runtime::wasm::float::F64UnaryOperator;
use quench_runtime::wasm::integer::I32BinaryOperator;
use quench_runtime::wasm::memory::{MemoryLoad, MemoryStore};
use smallvec::SmallVec;
pub(crate) mod closure_targets;
use closure_targets::target_entry;
pub(crate) mod window_records;
use window_records::{WindowRecord, window_local_handler, window_record};
pub(crate) mod lane_stack_growth;
pub(crate) mod native_frames;
use quench_runtime::vm::lane_activations::LaneActivations;
use quench_runtime::vm::lane_values::{self, HEAP_WINDOW};
pub(crate) mod this_binding;
use this_binding::ThisBinding;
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
use list_calls::{apply_activation_in_lane, list_activation_in_lane, spread_native_call_in_lane};
use unary_values::{unary_value, unary_values};
#[cfg(test)]
#[path = "dispatch_fast/primitive_bench/activations.rs"]
pub(crate) mod activation_primitives;
pub(crate) mod body_calls;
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
#[path = "lane_leaves.rs"]
pub(crate) mod lane_leaves;
#[path = "operand_feedback.rs"]
pub(crate) mod operand_feedback;
#[cfg(feature = "jit")]
use operand_feedback::Records;
use operand_feedback::note_operands;
#[cfg(feature = "jit")]
use operand_feedback::{has_operand_feedback, seed_declared_feedback};
#[path = "body_tier_in_lane.rs"]
pub(crate) mod body_tier_in_lane;
#[path = "loop_tier.rs"]
pub(crate) mod loop_tier;
use lane_leaves::LaneLeaves;
use loop_tier::loop_compile_in_lane;
/// The context words below register 0 (`staged::frame`, the one source of the frame layout).
use quench_runtime::staged::frame::{
    CONTEXT_BODY, CONTEXT_CALL, CONTEXT_CALLEE, CONTEXT_CALLER_BASE, CONTEXT_CALLER_REGISTERS,
    CONTEXT_CAPTURE, CONTEXT_ENV, CONTEXT_PACKED, CONTEXT_THIS,
};
pub(crate) use quench_runtime::vm::engine_types::Activation;
use quench_runtime::vm::engine_types::ActivationKind;
use quench_runtime::vm::engine_types::ActivationShape;
use quench_runtime::vm::engine_types::Completion;
use quench_runtime::vm::engine_types::FIXED_ARGUMENT_COPIES;
pub(crate) use quench_runtime::vm::engine_types::JS_IMPORT_ARGUMENTS;
pub(crate) use quench_runtime::vm::engine_types::JsImportPlan;
/// The tags of `ActivationKind`: the discriminants, which emitted code writes as the first
/// word of the kind (`NATIVE_TAG`) and the lane reads to tell a native frame from an activation.
pub(crate) use quench_runtime::vm::engine_types::KIND_OFFSET;
use quench_runtime::vm::engine_types::LANE_STACK_ACTIVATIONS;
use quench_runtime::vm::engine_types::LaneBody;
pub(crate) use quench_runtime::vm::engine_types::LaneRecoverySpace;
use quench_runtime::vm::engine_types::MemoryView;
use quench_runtime::vm::engine_types::Registers;
use quench_runtime::vm::engine_types::ScriptActivation;
pub(crate) use quench_runtime::vm::engine_types::ScriptCallTarget;
pub(crate) use quench_runtime::vm::engine_types::SkippedForwarder;
use quench_runtime::vm::engine_types::Slot;
pub(crate) use quench_runtime::vm::engine_types::ToWasmCall;
/// The widest access a lane record makes directly.
use quench_runtime::vm::engine_types::WIDEST_DIRECT_ACCESS;
use quench_runtime::vm::engine_types::WINDOW_FILL_BLOCK;
pub use quench_runtime::vm::engine_types::copy_arguments;
pub use quench_runtime::vm::engine_types::fill_window;
pub(crate) mod call_entry;
use call_entry::CallEntry;
// Recognized once per target, as it resolves; no operation runs them.
#[path = "call_body_forms.rs"]
pub(crate) mod call_body_forms;
use call_body_forms::{body_entry, leaf_body};
use quench_runtime::vm::engine_types::ACC_A;
use quench_runtime::vm::engine_types::ACC_B;
use quench_runtime::vm::engine_types::ACC_C;
use quench_runtime::vm::engine_types::Admission;
pub(crate) use quench_runtime::vm::engine_types::CONSTRUCT_PLAN_FIELDS;
use quench_runtime::vm::engine_types::CONSTRUCT_PLANS;
pub(crate) use quench_runtime::vm::engine_types::DeferredLaneCall;
use quench_runtime::vm::engine_types::EMPTY_SCRIPT_CALL_TARGET;
use quench_runtime::vm::engine_types::FUNCTION_TARGETS;
use quench_runtime::vm::engine_types::ForwardedResolution;
use quench_runtime::vm::engine_types::FrameStorage;
use quench_runtime::vm::engine_types::LaneBinding;
use quench_runtime::vm::engine_types::LaneContext;
pub(crate) use quench_runtime::vm::engine_types::LaneNativeCall;
/// A `ConstructPlan::epoch` no epoch reaches: the entry plans nothing.
pub(crate) use quench_runtime::vm::engine_types::LaneStack;
use quench_runtime::vm::engine_types::LeafCall;
use quench_runtime::vm::engine_types::NO_FORWARDED_METHOD;
use quench_runtime::vm::engine_types::NativeBoundary;
use quench_runtime::vm::engine_types::OuterWalk;
pub(crate) use quench_runtime::vm::engine_types::PlainFrames;
use quench_runtime::vm::engine_types::SCRIPT_CALL_TARGETS_INITIAL;
use quench_runtime::vm::engine_types::SCRIPT_TARGET_WAYS;
use quench_runtime::vm::engine_types::ScriptGeneration;
use quench_runtime::vm::engine_types::ScriptTargets;
#[path = "dispatch_fast/lane_frame.rs"]
pub(crate) mod lane_frame;
pub(crate) mod protocol_misses;
use protocol_misses::*;
pub(crate) mod derived_frames;
pub(crate) mod local_fields;
use local_fields::{local_field_handler, local_field_miss};
pub(crate) mod window_bodies;
pub(crate) use window_bodies::{LocalsOf, body_locals};
pub(crate) mod lane_reads;
pub(crate) mod loop_body;
pub(crate) mod loop_resume;
use lane_frame::{
    FLAG_LOOP, FLAG_NAME_GLOBAL, FLAG_NAME_GLOBAL_SCOPED, FLAG_NAME_INTRINSIC, FLAG_NAME_LEXICAL,
    FLAG_NAME_NATIVE, FLAG_NAME_UNDEFINED, FLAG_ROOT, FLAG_SCOPE, FLAG_SET, FLAG_UNREAD,
    FLAG_WINDOW, admits_row, is_row, jump_row, jumps_by_row, name_row, operator_row, plain_row,
    protocol_family, protocol_handler, returning_operator_row, row_miss, row_near, row_produces,
};
use loop_body::LoopBody;
pub(crate) mod capture_append;
pub(crate) mod mapped_windows;
pub(crate) mod string_case_filter;
use quench_runtime::staged::HINTED_FORM;
pub(crate) use quench_runtime::vm::engine_types::FieldSiteTier;
#[path = "vector_region.rs"]
pub(crate) mod vector_region;
pub(crate) mod wasm_instance;
#[cfg(feature = "jit")]
use wasm_instance::lane_instance_binding_memory;
pub(crate) mod inlined_views;
pub(crate) mod leaf_calls;
use leaf_calls::{
    AdmittedWindow, complete_leaf_in_lane, lane_enter_leaf, leaf_call_handler,
    materialize_running_leaf_in_lane,
};
use quench_runtime::staged::call_iteration;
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
#[cfg(feature = "jit")]
use lane_roots::LaneStart;
pub(crate) mod async_requests;
pub(crate) mod generator_windows;
use generator_windows::{generator_returned_in_lane, resume_generator_step_in_lane};
pub(crate) mod array_steps;
pub(crate) mod name_probe;
pub(crate) mod raised_windows;
use name_probe::probe_handler;
pub(crate) mod family_helpers;
pub(crate) mod value_steps;
#[cfg_attr(not(feature = "jit"), allow(unreachable_code, unused_variables))]
pub(crate) mod vm_steps;
pub(crate) use vm_steps::{
    body_general_step, body_string_concat, lane_allocate_step, lane_body_step_packed, owner_step,
    vm_operation_step,
};
pub(crate) mod handler_edges;
use array_steps::*;
use native_calls::{math_field_call_handlers, native_call_handler, reflect_get_call_handler};
pub(crate) mod wasm_gc;
pub(crate) use crate::compiled::direct_callee::{direct_callee_in_lane, direct_callees_in_lane};
#[cfg(feature = "jit")]
use crate::compiled::tier_policy::{LANE_ENTRY_MIN_CALL_RUN, LANE_ENTRY_MIN_RUN};
/// Derive a function's lane view from its bytecode and its program's
/// constants.
#[cfg(feature = "jit")]
use crate::jit_routes::handler_in_lane;
use quench_runtime::bytecode::FORWARDED_APPLY_ARGUMENTS;
use quench_runtime::vm::engine_types::ForOfTest;
use quench_runtime::vm::engine_types::MemoLeaf;
use quench_runtime::vm::engine_types::MemoRead;
use quench_runtime::vm::engine_types::ReadMemo;
pub(crate) mod int_kinds;
pub(crate) mod int_steps;
pub(crate) mod loop_kernel;
use quench_runtime::vm::engine_types::CallbackHeader;
use quench_runtime::vm::engine_types::CallbackTrampoline;
use quench_runtime::vm::engine_types::PreparedEntry;
pub(crate) use quench_runtime::vm::engine_types::PreparedLaneCallback;
use quench_runtime::vm::engine_types::PreparedShape;
pub(crate) mod lane_dispatch;
use lane_dispatch::dispatch_in_lane;
#[cfg(test)]
pub(crate) mod instruction_set_tests;
pub(crate) mod on_demand_metadata;
#[cfg(test)]
pub(crate) mod update_fusion_tests;
use on_demand_metadata::{lane_completes_return, record_late_call};
#[cfg(all(test, feature = "profile-field-primitives"))]
pub(crate) mod field_pair_census_tests;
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
#[allow(unused_imports)]
pub use operator_specialization::*;
mod target_fusion;
#[allow(unused_imports)]
pub use target_fusion::*;
mod window_and_frame_specialization;
#[allow(unused_imports)]
pub use window_and_frame_specialization::*;
mod prepared_entries;
#[allow(unused_imports)]
pub use prepared_entries::*;
mod activations;
mod call_misses;
mod call_target_resolution;
mod callback_runs;
mod cross_call_misses;
mod deferred_callbacks;
mod field_define_rows;
mod field_read_rows;
mod frame_pushes;
mod handler_table;
mod instruction_words;
mod iterator_misses;
mod keeping_calls;
mod lane_entry;
mod lane_plan_report;
mod lane_records;
mod lane_returns;
mod lane_runs;
mod lane_stack_frames;
mod lane_stack_storage;
mod lane_thread_state;
mod lane_views;
mod leaf_reads;
mod loop_continuation;
mod materialization;
mod memo_leaves;
mod miss_handlers;
mod name_resolution_misses;
mod native_call_misses;
mod native_callbacks;
mod prepared_callbacks;
mod read_memo_rows;
mod registers;
mod resumption;
mod script_call_entries;
mod script_call_misses;
mod script_call_target_tables;
mod site_ids;
mod stack_access;
mod store_and_loop_rows;
pub use {
    activations::*, call_misses::*, call_target_resolution::*, callback_runs::*,
    cross_call_misses::*, deferred_callbacks::*, field_define_rows::*, field_read_rows::*,
    frame_pushes::*, handler_table::*, instruction_words::*, iterator_misses::*, keeping_calls::*,
    lane_entry::*, lane_plan_report::*, lane_records::*, lane_returns::*, lane_runs::*,
    lane_stack_frames::*, lane_stack_storage::*, lane_thread_state::*, lane_views::*,
    leaf_reads::*, loop_continuation::*, materialization::*, memo_leaves::*, miss_handlers::*,
    name_resolution_misses::*, native_call_misses::*, native_callbacks::*, prepared_callbacks::*,
    read_memo_rows::*, registers::*, resumption::*, script_call_entries::*, script_call_misses::*,
    script_call_target_tables::*, site_ids::*, stack_access::*, store_and_loop_rows::*,
};
