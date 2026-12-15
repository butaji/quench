//! Operation semantics written once, over a binding-time domain (`Stage`).
//!
//! This is Futamura's first projection made literal through Ershov's mixed computation. Each
//! operation below is one Rust function, generic over the stage that runs it:
//!
//! - The interpreter runs it on machine words (`Concrete`). Every condition is known there, so
//!   only the arm taken runs.
//! - A specializer runs it on IR values, which emits the residual code (`Emit` in
//!   `vm/compiled/object_slots.rs`). A condition it cannot know becomes a guard, or both arms.
//!
//! A plain Rust argument (a slot, a storage form a site proved) is static, so a branch on it
//! leaves no code. A rule written here is the rule of every tier, which is what makes the
//! native tiers the interpreter specialized, not a second implementation of it
//! (`docs/v2/specialization.md`). `staged_coverage` in this module's tests keeps hand-written
//! decodes of the same layouts from reappearing elsewhere.

use crate::bytecode::{Decoder, Op, Register, Traits, WideInstruction};
#[allow(unused_imports)] // the leaves' `use super::*` take these names
use crate::bytecode::{FieldBase, FieldLookup, Operand};
#[allow(unused_imports)]
use crate::typed_ir::Type;

/// The analysis half of the Emit projection: every row run on abstract words (`abstract_stage`).
#[cfg(not(stencil_build))]
pub mod abstract_frame;
pub mod closed_access;
pub mod closed_numbers;
pub mod closed_words;
pub mod emitted_words;
pub mod emit_stage_rules;
pub mod scalar_stage_rules;
pub mod wasm_instance_rules;
pub mod wasm_gc_rules;
pub mod wasm_table_rules;
#[cfg(not(stencil_build))]
pub mod abstract_bindings;
#[cfg(not(stencil_build))]
pub mod abstract_flow;
#[cfg(not(stencil_build))]
pub mod declared_checks;
#[cfg(not(stencil_build))]
pub mod edge_checks;
#[cfg(not(stencil_build))]
pub mod abstract_modules;
#[cfg(not(stencil_build))]
pub mod exits;
pub mod thrown;
pub mod error_class;
mod abstract_prefix;
pub mod demand;
#[cfg(not(stencil_build))]
mod abstract_arith;
pub(crate) mod operation_types;
#[cfg(not(stencil_build))]
mod abstract_calls;
#[cfg(not(stencil_build))]
pub mod abstract_keys;
#[cfg(not(stencil_build))]
pub mod abstract_objects;
#[cfg(not(stencil_build))]
pub mod abstract_program;
#[cfg(not(stencil_build))]
pub(crate) mod registers;
#[cfg(not(stencil_build))]
pub mod abstract_host;
pub mod abstract_realm;
mod abstract_errors;
pub mod program_set;
#[cfg(not(stencil_build))]
pub mod abstract_half;
pub mod abstract_stage;
/// The solve's facts as sealed, decision-shaped answers for the lowering driver (`Proofs::of`).
#[cfg(not(stencil_build))]
pub mod proofs;
/// The closed program's solve, sealed: the one solve, its placements and its storage (`ClosedWorld`).
#[cfg(not(stencil_build))]
pub mod closed_world;
/// The storage each field, cell and element of a closed program keeps, as the solve proves it (`StorageFacts`).
#[cfg(not(stencil_build))]
pub mod storage_facts;
/// The one fold over a closed solve's reached rows: post-solve analyses are `Semantics` (`quench_rows::interpret`)
/// plugged into it.
#[cfg(not(stencil_build))]
pub mod solved_fold;
/// The lifetime each allocation site's records have, proven from the solve (`plans`).
#[cfg(not(stencil_build))]
pub mod lifetime;
#[cfg(not(stencil_build))]
pub mod abstract_word;
#[cfg(not(stencil_build))]
#[macro_use]
mod forward;
#[cfg(not(stencil_build))]
pub mod guided;
pub mod sem_cost;
pub mod sem_effects;
pub mod op_summary;
pub mod sem_fold;
#[cfg(not(stencil_build))]
pub mod int32_facts;
pub mod region_facts;
mod concrete;
mod concrete_projection;
pub mod numeric;
pub mod proof;
#[cfg(not(stencil_build))]
mod row_queries;
mod word_ops;
#[cfg(not(stencil_build))]
pub use proof::{DependencyStore, Held, HeldLayouts, HeldShapes, HeldViews};
pub use proof::{
    FactToken, Float64, Implies, Int32, IntOf, Linked, NumberOf, Pinned, ProofTag, Proved, Shaped, Tested, tag,
    Viewed,
};
pub(crate) mod encodings;
/// The field cache entry's stored words and complement encoding, shared with the stencils.
pub mod field_cache_layout;
/// Shared head/object/string/value layouts from the zero-dependency `quench-layout` crate.
pub use quench_layout::{js_step_head, object_encoding, string_layout, value_encoding};
/// The const checks of `layout_offsets` against the runtime's own layouts.
#[cfg(not(stencil_build))]
mod layout_offset_checks;
/// The stencil layout numbers, one source for the stencils (`#[path]`) and the runtime's const checks.
pub mod layout_offsets;
/// The native record layouts `layout_offsets` re-exports, shared with the stencils.
pub mod native_record_layouts;
/// The head of an object's extras record (inline values, arena start, element backing).
pub(crate) mod object_extras;
pub(crate) mod element_run_layout;
/// The environment run's header layout, shared with the stencils (`stencils/layout.rs`).
pub(crate) mod environment_run_layout;
/// The head of a property buffer (base pointer and length), embedded first by `PropertyBuffer`.
pub(crate) mod property_buffer;
pub mod record_heads;
/// The typed-array kinds, one file for the runtime and the stencils (`heap/cell/typed_array_catalog.rs`).
#[path = "heap/cell/typed_array_catalog.rs"]
#[cfg(feature = "test-support")]
pub mod typed_array_catalog;
#[path = "heap/cell/typed_array_catalog.rs"]
#[cfg(not(feature = "test-support"))]
pub(crate) mod typed_array_catalog;
/// The narrow decode's upper-word table, exported by name (`value_encoding::NARROW_UPPER_WORDS_SYMBOL`): an AOT
/// executable's base bodies decode narrow values through it. It is defined here, not in `value_encoding.rs`, because
/// the stencil crate and the engine's layout tests mount that file, and a `#[no_mangle]` static is defined once per
/// link (the engine's library test links this crate beside its mount).
#[unsafe(no_mangle)]
pub static QUENCH_NARROW_UPPER_WORDS: [u64; value_encoding::NARROW_LOOKUP_CODES] =
    value_encoding::NARROW_UPPER_WORDS;
/// The b-jit's shared words, as the stencils take them.
pub(crate) use quench_bjit::shared_words;
#[cfg_attr(not(feature = "jit"), allow(dead_code))] // a specializer's composition
pub mod barrier;
pub mod flow;
mod global;
mod heap;
pub mod int_math;
pub mod machine;
pub mod math;
mod names;
#[cfg_attr(not(feature = "jit"), allow(dead_code))]
// a specializer's operations; the interpreter has native Numbers
pub mod number_machine;
pub mod protocol_classes;
pub mod protocol_literals;
pub(crate) mod protocol_values;
/// Native code for a regexp program, over the shared machine traits.
#[cfg(not(stencil_build))]
pub mod regexp;
mod composition;
mod superinstructions;
#[cfg(not(stencil_build))]
pub use protocol_values::strict_reference_step;
mod admission;
mod callout;
mod delete;
mod operation;
pub mod protocol_owned;
pub(crate) mod protocol_wasm;
mod spread;
#[cfg(not(stencil_build))]
pub use operation::FieldCacheSites;
pub use operation::{CheckedLocal, Operation};
pub mod c_twins;
pub use c_twins::{CKernel, CTwin};
pub use operation::kind as op_kind;
#[cfg(not(stencil_build))]
mod binary_class;
#[allow(unused_imports)]
pub use binary_class::BinaryClass;
mod operator_plan;
pub use operator_plan::{BinaryProbe, RelationProbe, binary_probes, is_relation, relation_probes};
mod edge;
pub use edge::{Edge, JumpEffect};
pub use quench_facts::fact_edge::{EdgeEvent, FactEdge};

mod captures;
pub mod compare;
mod decode;
pub(crate) mod frame_arm;
pub mod meaning;
pub mod meaning_facts;
pub mod meaning_fast;
mod meaning_instructions;
mod meaning_parts;
pub mod meaning_residual;
pub mod row_facts;
pub use callout::{GeneralBinary, HostStep, KeyedStore, NamedStore, NumericUpdate};
#[allow(unused_imports)]
pub use compare::{Comparison, nullish_of};
pub use concrete::{Arenas, Concrete, NoArenas};
pub use decode::{DecodeContext, Fields};
pub use generic::{decide as equality_decided, number_strict_equal};
#[allow(unused_imports)]
pub use global::{GlobalBinding, GlobalFrame, lexical_read};
#[cfg(not(stencil_build))]
pub use names::{GlobalLexicalAccess, global_lexical_access};
pub use names::{GlobalName, LocalStep, Protocol};
#[allow(unused_imports)]
pub use numeric::{
    ArithFrame, ArithmeticMode, Domain, NegativeZero, NumberOperation, NumberProof, NumericFrame, NumericStage, Proven,
    OperandObservation, Overflow,
};
pub use spread::{GatheredCall, OperandValues, Passing};
pub mod add;
pub mod add_plan;
pub mod builtins;
pub mod data_view;
pub(crate) mod double_view;
mod element_frame;
pub mod element_rows;
pub mod elements;
pub mod typed_elements;
pub mod typed_view;
pub use element_frame::ElementFrame;
pub mod code_units;
pub mod entry;
pub mod environment;
/// The rows host operations declare (`Host::function_row`).
#[cfg(not(stencil_build))]
pub mod host_rows;
pub mod ic;
pub(crate) mod ic_flat;
pub(crate) mod ic_read;
pub mod narrow;
pub mod native_row;
/// The natives run in place by identity: the table (`native_row_table`) and the map to it (`native_row`).
pub mod native_row_table;
pub mod object;
pub(crate) mod parse_int;
#[cfg_attr(stencil_build, allow(dead_code))]
// the b-jit keeps no sealed records; its property rows name the plan
pub mod sealed;
pub mod optic;
#[cfg(feature = "test-support")]
pub mod slot_store;
#[cfg(not(feature = "test-support"))]
pub(crate) mod slot_store;
/// The span primitives string rows call (find, rfind, equal at).
pub mod spans;
pub mod store;
pub mod string_length;
/// ASCII text builtins (trim, case, pad, repeat): one body per builtin.
pub(crate) mod string_text;
pub mod strings;
pub use string_text::is_ecma_whitespace_char;
pub mod array_iteration;
/// Array indexOf/includes/lastIndexOf over dense elements: one search body.
pub mod array_search;
/// BigInt small-magnitude arithmetic and comparison: one body.
pub(crate) mod bigint_small;
pub mod call;
/// The interpreter's chain helpers as staged rows: requicken, sibling, and the predicates inventory.
pub mod helpers;
pub mod call_activation;
pub mod body_entry;
pub mod call_body;
pub mod call_callback;
pub mod call_complete;
pub mod call_construct;
pub mod call_environment;
pub mod call_getter;
pub mod call_iteration;
pub mod call_keeping;
pub mod call_leaf;
pub mod call_native;
pub mod call_return;
/// Map/Set/WeakMap/WeakSet hash and probe: one lookup body.
pub(crate) mod collections;
/// The calendar fields of a Date's time value, derived once for the getters, setters and `toISOString` (`vm::date`).
pub(crate) mod date_fields;
pub mod forms;
pub mod frame;
pub(crate) mod holder;
pub mod inlined_call;
pub(crate) mod iteration;
pub mod iteration_steps;
pub mod naming;
pub(crate) mod native_frame;
pub mod protocol;
pub mod runtime_activation;
/// String.prototype.replace/replaceAll with a string pattern: the plan and the write, once.
pub(crate) mod string_replace;
/// String search builtins (indexOf, lastIndexOf, includes, startsWith, endsWith) and cuts (slice, substring, substr).
pub(crate) mod string_search;
pub(crate) mod array_slice;
pub use string_search::cut as string_cut;
/// String.prototype.split with a string separator: the cut offsets, once.
pub(crate) mod string_split;
#[allow(unused_imports)]
pub use forms::{
    Arguments, CallFacts, CallForm, Callee, FunctionId, Invocation, Receiver, RegisterList,
};
pub use protocol::CallOperation;
pub(crate) mod invoke;
pub(crate) mod prologue;
#[allow(unused_imports)]
pub use prologue::{PrologueFrame, step_entry};
mod native_call;
pub mod plan;
#[allow(unused_imports)]
pub use invoke::{CallFrame, Entered, Room};
#[cfg(test)]
pub(crate) use plan::Bound;
#[allow(unused_imports)]
pub use plan::{CallEntry, CalleeKind, DirectPlan, Identity, Resolved, plan_entry};
mod suspend;
#[cfg(not(stencil_build))]
pub use suspend::suspend_row;
#[allow(unused_imports)]
pub use suspend::{
    SuspendEffect, SuspendRow, Suspending, Suspension, YieldConversion, await_source,
    suspend as step_suspension_of,
};
mod delegation;
pub use delegation::DelegationStep;
mod allocation;
#[allow(unused_imports)]
pub use allocation::{Allocation, InlineEmpty};
pub mod plan_fields;
pub mod property;
mod property_write;
pub use property::{NoPlans, PropertyFrame};
mod apart;
pub mod bump;
mod guard;
#[cfg(not(stencil_build))]
pub mod int32;
pub mod poll;
mod steps;
pub mod value;
pub use apart::step_apart;
mod control;
mod generic;
mod strictness;
pub use strictness::{Sloppy, Strict, Strictness};
#[allow(unused_imports)]
pub use steps::{
    Row, Seq, seq, RowStep, row_step, step, step_arith, step_arith_of, step_back_edge_of, step_element, step_flow, step_generic, step_keyed,
    step_literal, step_local, step_names, step_number, step_number_of, step_of, step_out_of_line, step_property, step_property_of,
    step_value,
    step_wasm_access, step_wasm_float, step_wasm_int, step_wasm_jump, step_wasm_state,
    step_wasm_vector,
};
pub(crate) mod effects;
pub mod region;
pub mod wasm;
pub(crate) mod wasm_access;
pub mod wasm_float;
pub(crate) mod wasm_int;
pub(crate) mod wasm_jump;
pub(crate) mod counted_loop;
#[cfg(not(stencil_build))]
pub mod affine_store;
pub use counted_loop::{CountedLoop, LoopPhase};
pub use crate::bytecode::LoopWindow;
pub(crate) mod wasm_state;
pub(crate) use wasm_jump::BranchTable;
pub use wasm_state::step_instance_binding_of;
#[cfg(not(stencil_build))]
pub mod wasm_activation;
pub mod wasm_atomic;
pub mod wasm_call;
pub mod wasm_concrete;
pub(crate) mod wasm_emit;
pub mod wasm_exception;
pub mod wasm_flow;
pub mod wasm_gc;
pub mod wasm_instance;
pub mod wasm_invoke;
pub(crate) mod wasm_lists;
pub mod wasm_machine;
pub mod wasm_access_check;
pub mod wasm_memory;
#[cfg(not(stencil_build))]
mod wasm_memory_direct;
pub mod wasm_memory_bytes;
pub mod wasm_memory_vector;
pub mod wasm_operation;
pub mod wasm_roots;
pub(crate) mod wasm_scalar_lists;
pub mod wasm_simd;
pub(crate) mod wasm_simd_concrete;
pub mod wasm_simd_lanes;
pub mod wasm_simd_rules;
pub mod wasm_step;
pub mod wasm_table_bulk;
pub mod wasm_table_ops;
pub use wasm_concrete::ConcreteWasm;
#[cfg(test)]
pub(crate) mod trace;
pub use effects::{Effects, Region};
#[allow(unused_imports)]
pub use ic::{
    HINTED_FORM, TAGGED_SLOTS, concrete_global_field_hit, concrete_hinted_own_field_hit,
    concrete_own_field_hit, concrete_site_own_chain, concrete_site_own_read, concrete_site_read,
    concrete_site_store,
};
#[allow(unused_imports)]
pub use object::{Form, Layout, arena_extras_layout, concrete_own_read};
#[allow(unused_imports)]
pub use region::Access;

mod stage;
pub use stage::{
    AllocKind, ArenaStage, CallKind, Family, ImageWord, LoadCell, Passed, Resolve, StoreCell, family_base, Stage, StagedRecordSpace, Table, fill_by_rows, word_bytes, word_offset,
};
pub use object::ObjectRecords;

mod register_frame;
#[allow(unused_imports)]
pub use register_frame::{
    AllocationFrame, Constant, EnvironmentFrame, Frame, HostStepFrame, Slots, Step, WasmFrame, WasmRep, jump_if,
    load_this, slot_define_this, slot_read, slot_write,
    logical_not, read_arguments_binding, read_initialized_local, read_local,
    write_initialized_local, write_local,
};
pub use value::TruthRule;

#[path = "staged/miss_routes.rs"]
mod miss_routes;
pub use miss_routes::*;

#[path = "staged/fused_rows.rs"]
mod fused_rows;
pub use fused_rows::*;

#[path = "staged/fused_chains.rs"]
mod fused_chains;
pub use fused_chains::*;

#[path = "staged/fused_index.rs"]
mod fused_index;
pub use fused_index::*;

#[path = "staged/fused_settings.rs"]
mod fused_settings;
pub use fused_settings::*;

#[path = "staged/row_predicates.rs"]
mod row_predicates;
pub use row_predicates::*;

#[path = "staged/row_lookups.rs"]
mod row_lookups;
pub use row_lookups::*;

#[path = "staged/meaning_queries.rs"]
mod meaning_queries;
pub use meaning_queries::*;

// Row constants of the opcodes the lane's tables name by index.

#[doc(hidden)]
pub mod alias_pin_tests;
#[cfg(test)]
mod capture_return_tests;
#[cfg(test)]
mod element_tests;
#[cfg(test)]
mod generic_tests;
#[cfg(test)]
mod instanceof_tests;
#[cfg(test)]
mod layout_tests;
#[cfg(test)]
mod primitive_tests;
#[cfg(test)]
mod property_tests;
#[cfg(test)]
mod test_words;
#[cfg(test)]
pub(crate) mod test_frame;
#[cfg(test)]
mod op_laws;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod typed_element_tests;
#[cfg(test)]
mod wasm_call_tests;
#[cfg(test)]
mod wasm_float_tests;
#[cfg(test)]
mod wasm_flow_tests;
#[cfg(test)]
mod wasm_gc_tests;
#[cfg(test)]
mod wasm_instance_tests;
#[cfg(test)]
mod wasm_memory_tests;
#[cfg(test)]
mod wasm_simd_tests;
#[cfg(test)]
mod wasm_tests;

/// The exclusive bound on the selector tags `op_has_row` tries for a Wasm operator's step.
const STEP_TAG_SCAN_LIMIT: u32 = 1024;

/// Whether the staged layer gives `op` its meaning: a staged decoder of the catalog, a Wasm step
/// (`wasm_step::Step`), or nothing to derive (`NO_STEP`: `Nop`, and the never-dispatched `Wide`).
/// The coverage guard (`tests/staged_guards/coverage.rs`) counts every other opcode as debt.
/// Only the coverage guard calls this, once per opcode: it is off every execution path.
#[cold]
pub fn op_has_row(op: crate::bytecode::Op) -> bool {
    op.staged().is_some()
        || op.traits().has(crate::bytecode::Traits::NO_STEP)
        || (0..STEP_TAG_SCAN_LIMIT).any(|tag| wasm_step::Step::of(op, tag).is_some())
}
