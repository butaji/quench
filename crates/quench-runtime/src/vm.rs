pub mod builtin_table;
pub mod engine_types;
pub mod fact_edge;
pub mod jit_backend;
pub mod lazy_table;
#[cfg(feature = "native-execution")]
pub mod native_operands;
pub mod tier_policy;
pub mod tier_queries;
use builtin_table::{BuiltinFamilies, BuiltinTable};
pub mod engine_calls;
// Only the VM's modules: the engine's own calls stay direct, and a glob of this module from the
// engine's sources (the library tests mount them) must not bring a second method of each name.
pub(in crate::vm) use engine_calls::EngineVm;
pub mod engine_calls2;
#[cfg(feature = "native-execution")]
pub use engine_calls::{
    define_lane_helper_symbols, native_js_lane_helpers, native_js_operation_entry,
    native_js_operation_entry_for,
};
pub(in crate::vm) use engine_calls2::*;
pub mod intl_core;
pub mod lane_completion;
pub mod layer_hooks;
pub mod realm_table;
pub mod register_file;
pub(crate) use lane_completion::LaneCompletion;
pub mod accessor_cache;
mod holder_hints;
pub mod shape_lookup;
mod string_wrapper;
use holder_hints::PrototypeHints;
#[cfg(feature = "native-execution")]
pub use native_operands::NativeJsOperands;
pub mod specialize;
pub mod specializer;
#[cfg(unix)]
pub use engine_types::NativeFaultHandler;
#[cfg(feature = "profile-native-ops")]
pub mod native_op_profile;
pub use jit_backend::{IsaBaseline, NativeTarget};
pub mod shape_stability;
pub mod shape_transitions;
pub mod snapshot;
pub mod startup_intrinsics;
pub mod switches;
pub mod tier_events;
pub mod tier_machine;
pub mod wasm;
pub use date::local_timezone_changed;
pub(crate) use engine_types::InstanceRecord;
pub use engine_types::{AheadImages, ExecutionMode};
pub mod wasm_exception;
pub mod wasm_gc;
pub mod wasm_global;
pub mod wasm_host;
pub mod wasm_js;
pub(crate) use wasm_exception::{js_tag_cell, js_tag_type};
mod vm_constants;
mod vm_reports;
mod vm_setup;
pub mod wasm_indirect;
pub mod wasm_table;
use crate::Value;
use crate::bytecode::{
    Atom, AtomTable, Constant, DispatchClass, FieldBase, Instr, LEXICAL_THIS_BINDING,
    NEW_TARGET_BINDING, Op, Operand, Register, ResidualProgram, WideInstruction,
};
#[cfg(feature = "profile-memory")]
use crate::heap::CellKind;
use crate::heap::{
    CallSiteLocation, CallSiteName, CallSiteRecord, Cell, CollectionStorage, FunctionKind,
    FunctionRecord, GcTraceKind, Heap, IteratorConsumer, IteratorHelper, IteratorKind,
    IteratorRecord, Native, Object, ProtoLink, ProxyKind, RootId, StackData, TypedArrayKind,
    WeakHandle,
};
use crate::host::{CapabilityId, Host, HostContext};
use crate::profile::{CallSource, Profile, TerminalCall};
use crate::staged::add_plan::{
    AddSite, Transition, concrete_add_property, concrete_add_property_held,
    concrete_set_function_name,
};
use crate::value::number_to_u32;
pub use activation::{CallCompletion, CallContext, ConstructionTarget};
use atomics::Test262AgentState;
use rustc_hash::{FxHashMap, FxHashSet};
use std::cell::OnceCell;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use vm_constants::{
    ARGUMENTS_LIST_ARGUMENT, BYTE_LENGTH_ARGUMENT, CLOSURE_SHAPE_SLOTS, DESCRIPTOR_SHAPE_SLOTS,
    DICTIONARY_TRIGGER_DELETION_PATTERN, DICTIONARY_TRIGGER_MODULE_NAMESPACE,
    DICTIONARY_TRIGGER_PROTOTYPE_USE, END_ARGUMENT, ITEMS_START_ARGUMENT,
    LOCALE_COMPARE_OPTIONS_ARGUMENT, MAP_THIS_ARGUMENT, NEW_TARGET_ARGUMENT, RECEIVER_ARGUMENT,
    SET_RECEIVER_ARGUMENT, SPLICE_WINDOW_ARGUMENTS, SUPER_STRICT_ARGUMENT, THIS_ARG_ARGUMENT,
    UNREGISTER_TOKEN_ARGUMENT, VALUE_ARGUMENT,
};

pub(crate) use crate::bytecode::MAX_ARRAY_LENGTH;
pub(super) use crate::units::MAX_SAFE_INTEGER;
pub mod activation;
pub mod agent;
pub mod atom_set;
pub mod pending_job;
use atom_set::{AtomSet, IndexAtoms};
use pending_job::PendingJob;
pub mod arguments;
pub mod array;
pub mod array_buffer;
pub mod array_builtins;
pub mod array_copy;
pub mod array_dense;
pub mod array_flatten;
pub mod array_fresh;
pub mod array_group;
pub mod array_indexed;
pub mod array_modern;
pub mod array_view;
pub mod atom_keys;
pub mod atomics;
pub mod bigint;
pub mod boolean;
pub mod builtins;
pub mod call_arguments;
pub mod call_printer;
pub mod inplace;
pub mod native_rows;
pub(crate) use call_printer::freeze_call_sites;
pub mod call_out;
pub mod call_out_calls;
pub mod call_out_classes;
pub mod call_out_literals;
pub mod call_out_owned;
pub mod call_out_values;
pub mod call_out_wasm;
pub mod coercion;
pub mod collection_intake;
pub mod collections;
pub mod construction;
pub mod data_view;
pub mod date;
pub mod dispatch;
pub mod lane_activations;
pub mod lane_values;
pub mod suspension;
pub(crate) use engine_types::{copy_arguments, fill_window as fill_registers};
pub mod dispatch_frame;
pub mod dispatch_wasm;
pub mod dynamic_strings;
pub mod embedding;
mod embedding_values;
mod tier0_promotion;
pub use embedding_values::Detach;
pub mod caller_view;
pub mod environment;
pub mod equality;
pub mod error;
mod eval;
pub mod field_cache;
pub mod field_stubs;
pub mod finalization;
pub mod first_call_append;
mod first_call_chunk;
pub mod function;
pub mod function_cache;
pub mod gc;
pub mod generator;
pub mod global_facts;
pub mod group_by;
pub mod handler_entry;
pub mod host_function;
pub mod in_presence;
pub mod index;
pub mod inspection;
pub mod instanceof_walk;
pub mod iterator_list;
pub mod lazy_data_property;
pub mod local_time;
pub mod name_scope;
pub mod owner_step;
pub mod preshaped_receiver;
pub mod property_definition;
pub mod provenance;
pub mod root_bindings;
pub mod site_table;
pub mod var_owner;
#[quench_macros::test_visible]
use group_by::GroupByKind;
use property_definition::PropertyDefinitionKind;
mod byte_census;
pub mod cache_epochs;
#[cfg(test)]
mod call_out_tests;
pub mod enumerable_key_memo;
pub mod intact_fuses;
pub mod iterator_proofs;
pub mod iterators;
pub mod json;
#[cfg(test)]
mod lane_native_callback_tests;
pub mod method_cache;
pub mod module;
pub mod name_atom_memo;
pub mod number;
pub mod number_parse;
pub mod object;
pub mod object_array;
pub mod object_assignment;
pub mod object_builtins;
pub mod object_descriptors;
pub mod object_get;
pub mod object_integrity;
pub mod object_keys;
pub mod object_shape_adopt;
pub mod object_static;
pub mod object_symbols;
pub mod object_template;
#[cfg(test)]
mod object_tests;
pub mod plain_equality;
pub mod private_site_home;
pub mod private_slots;
pub mod property_key;
#[cfg(test)]
mod shape_attribute_tests;
pub mod shape_memo;
pub mod symbol_load_proof;
pub mod symbol_write_proof;
use call_arguments::CallArguments;
pub(crate) use json::json_literal_length;
use object::AtomClass;
pub(crate) use object_static::array_index;
pub use program_store::ProgramId;
use program_store::{ModuleImport, ProgramStore};
use promise::PromiseRuntime;
pub use property_key::PropertyKey;
pub(crate) use regexp::RegExpFlags;
use root_bindings::RootBinding;
use var_owner::{EvalCaller, VarOwner};
pub mod host_frames;
#[quench_macros::test_visible]
mod module_graph;
pub mod operations;
pub mod primitives;
pub mod program_store;
pub mod promise;
pub mod promise_aggregate;
pub mod promise_async;
pub mod promise_jobs;
pub mod promise_state;
pub mod proxy;
use proxy::ProxyTrap;
pub mod owned_clone_native;
pub mod reflect;
pub mod regexp;
pub mod shadow_realm;
pub mod sort;
pub mod string;
pub mod string_cache;
pub mod string_extra;
pub mod symbol;
pub mod value_serializer;
pub mod well_known_symbols;
pub use well_known_symbols::{WellKnownSymbol, WellKnownSymbols};
pub mod type_predicates;
pub mod typed_array;
pub mod typed_array_access;
pub mod typed_array_base64;
pub mod typed_array_construct;
pub mod typed_array_install;
pub mod vm_init;
pub mod wtf16;
pub use error::{CompileFailureKind, JsError};
pub use value_serializer::{
    HostObjectRead, SerializedValue, SharedWireInput, ValueDeserializer, ValueSerializer,
    WIRE_FORMAT_VERSION, WireInput, WireOutput, write_double, write_raw_bytes, write_uint32,
    write_uint64,
};
pub(crate) use value_serializer::{ReadHooks, WriteHooks};
use wtf16::JsString;
#[cfg(test)]
mod closure_retention_tests;
#[cfg(test)]
mod lane_semantics_tests;
#[cfg(test)]
mod name_scope_tests;
#[cfg(test)]
mod storage_tests;

use crate::heap::{INHERITED_FIELD_CACHE_MAX_DEPTH, InheritedFieldAnswer, InheritedFieldCache};
use crate::staged::field_cache_layout::{self, FieldCacheWords};
/// The layout generated code reads a field cache entry by (`staged::layout_offsets`).
pub use crate::staged::layout_offsets::NATIVE_FIELD_CACHE_LAYOUT;

#[path = "vm/runtime_atoms.rs"]
mod runtime_atoms;
pub use runtime_atoms::*;
#[path = "vm/frame_state.rs"]
mod frame_state;
pub use frame_state::*;
#[path = "vm/realm_state.rs"]
mod realm_state;
pub use realm_state::*;
#[path = "vm/field_entries.rs"]
mod field_entries;
pub use field_entries::*;
#[path = "vm/site_entries.rs"]
mod site_entries;
pub use site_entries::*;
#[path = "vm/program_context.rs"]
mod program_context;
pub use program_context::*;
#[path = "vm/shape_attributes.rs"]
mod shape_attributes;
pub use shape_attributes::*;
#[path = "vm/shape_record.rs"]
mod shape_record;
pub(crate) use shape_record::*;
#[path = "vm/vm_records.rs"]
mod vm_records;
pub use vm_records::*;
#[path = "vm/execution.rs"]
mod execution;
#[path = "vm/program_cache.rs"]
mod program_cache;
#[path = "vm/realm_switch.rs"]
mod realm_switch;
use program_cache::*;
#[path = "vm/call_dispatch.rs"]
mod call_dispatch;

#[path = "vm/state_core.rs"]
mod state_core;
pub use state_core::*;

#[path = "vm/state_prototypes.rs"]
mod state_prototypes;
pub use state_prototypes::*;

#[path = "vm/state_execution.rs"]
mod state_execution;
pub use state_execution::*;

#[path = "vm/state_programs.rs"]
mod state_programs;
pub use state_programs::*;

#[path = "vm/state_shapes.rs"]
mod state_shapes;
pub use state_shapes::*;

#[path = "vm/state_caches.rs"]
mod state_caches;
pub use state_caches::*;

#[quench_macros::test_visible]
pub struct Vm {
    /// The host, the realm's core records and the per-realm runtime tables.
    pub core: CoreState,
    /// %-prototypes of the active realm, which realm switches re-derive.
    pub prototypes: Prototypes,
    /// %-prototypes of the iterator and generator families.
    iteration_prototypes: IterationPrototypes,
    /// The job queue's running state: its microtask admission, await continuations and kept objects.
    pub job_queue: JobQueue,
    /// The frame stack and the GC roots of running calls and the general loop.
    pub call_stack: CallStack,
    /// The lane's activations, its completion and deferred calls, and the execution tiers it may run.
    pub lanes: LaneState,
    /// Loaded programs, their cache layouts and contexts, module resolutions, and eval state.
    pub program_state: ProgramState,
    /// The shape table and the shape-keyed records that describe each shape's layout.
    shape_state: ShapeState,
    /// Proofs about shapes, prototype chains and receivers that later lookups read instead of re-deriving.
    pub shape_proofs: ShapeProofs,
    /// The property-access caches: field, accessor, add and method sites.
    pub field_state: FieldCaches,
    /// The atom table, interned names and symbols, and the native and intrinsic name tables.
    pub atom_state: AtomState,
    /// The RegExp and string caches: subjects, matchers, match layouts and concatenation memos.
    string_state: StringState,
    /// Object-level tables: property descriptors, function and module records, and key enumeration memos.
    pub object_tables: ObjectTables,
}

/// The build an image belongs to, which `native_link` checks a runtime library against.
pub(crate) use engine_types::AHEAD_BUILD_ID_PREFIX;
