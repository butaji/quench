pub mod builtin_table;
mod placements;
pub mod allocation_forms;
pub mod engine_types;
pub mod rewrite;
pub mod specializations;
pub mod fact_edge;
pub mod native_code;
mod host_intrinsic;
mod host_intrinsic_values;
pub mod lazy_table;
#[cfg(feature = "native-execution")]
pub mod native_operands;
pub mod pinned;
pub mod cost_facts;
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
pub use holder_hints::OwnConstantProbe;
#[cfg(feature = "native-execution")]
pub use native_operands::NativeJsOperands;
pub mod specialize;
pub mod specializer;
#[cfg(unix)]
pub use engine_types::NativeFaultHandler;
pub use native_code::{IsaBaseline, NativeTarget};
pub mod shape_stability;
pub mod shape_transitions;
pub mod snapshot;
pub mod startup_intrinsics;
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
mod require;
mod vm_constants;
mod vm_reports;
mod vm_setup;
pub mod wasm_indirect;
pub mod wasm_table;
pub mod wasm_table_op;
use crate::Value;
use crate::bytecode::{
    Atom, AtomTable, Constant, DispatchClass, FieldBase, Instr, LEXICAL_THIS_BINDING,
    NEW_TARGET_BINDING, Op, Operand, Register, ResidualProgram, WideInstruction,
};
use crate::heap::{
    CallSiteLocation, CallSiteName, CallSiteRecord, Cell, FunctionKind,
    FunctionRecord, GcTraceKind, Heap, IteratorConsumer, IteratorHelper, IteratorKind,
    IteratorRecord, Native, Object, ProtoLink, ProxyKind, RootId, StackData, TypedArrayKind,
    WeakHandle,
};
use crate::host::{CapabilityId, Host, HostContext, HostProfile};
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
    ARGUMENTS_LIST_ARGUMENT, BYTE_LENGTH_ARGUMENT, DESCRIPTOR_SHAPE_SLOTS,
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
pub mod coroutine;
pub use coroutine::{CoroutineResume, CoroutineStatus};
pub(crate) mod counted_loop;
pub(crate) mod exact_int;
pub use exact_int::number_text::float_text as exact_float_text;
pub mod meta_hooks;
mod multi_return;
pub use meta_hooks::{HookSet, META_HOOK_COUNT, MetaHook};
pub mod call_arguments;
pub mod call_printer;
pub mod inplace;
pub mod native_rows;
mod native_family;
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
mod method_dependents;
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
#[cfg(test)]
mod object_tests;
pub mod private_site_home;
pub mod private_slots;
pub mod property_key;
#[cfg(test)]
mod shape_attribute_tests;
pub mod shape_memo;
pub mod symbol_load_proof;
pub mod symbol_write_proof;
mod cache_dependents;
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
mod field_overflow;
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
use shape_record::*;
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

#[path = "vm/prototypes.rs"]
mod prototypes;
pub(crate) use prototypes::Prototypes;
#[path = "vm/lane_state.rs"]
mod lane_state;
pub(crate) use lane_state::LaneState;
#[path = "vm/active_state.rs"]
mod active_state;
pub(crate) use active_state::ActiveState;
#[path = "vm/native_state.rs"]
mod native_state;
pub(crate) use native_state::NativeState;
#[path = "vm/execution_state.rs"]
mod execution_state;
pub(crate) use execution_state::ExecutionState;
#[path = "vm/runtime_proofs.rs"]
mod runtime_proofs;
pub(crate) use runtime_proofs::RuntimeProofs;
#[path = "vm/call_state.rs"]
mod call_state;
pub(crate) use call_state::CallState;
#[path = "vm/regexp_state.rs"]
mod regexp_state;
pub(crate) use regexp_state::RegExpState;
#[path = "vm/eval_state.rs"]
mod eval_state;
pub(crate) use eval_state::EvalState;
#[path = "vm/scope_state.rs"]
mod scope_state;
pub(crate) use scope_state::ScopeState;
#[path = "vm/private_state.rs"]
mod private_state;
pub(crate) use private_state::PrivateState;
#[path = "vm/module_state.rs"]
mod module_state;
pub(crate) use module_state::ModuleState;
#[path = "vm/reuse_slots.rs"]
mod reuse_slots;
pub(crate) use reuse_slots::ReuseSlots;

impl Drop for Vm {
    fn drop(&mut self) {
        self.report_js_jit();
    }
}

#[quench_macros::test_visible]
pub struct Vm {
    /// Native code's state: native frames and roots, the native table and compiled-tier bookkeeping.
    pub native: NativeState,
    /// Job queue state: the running queue's programs and flags, async waiters and kept-alive targets.
    pub job: JobState,
    /// Call and construction targets and the receiver layouts constructions learn.
    pub call: CallState,
    pub host: Box<dyn Host>,
    /// The host's constant facts (`Host::profile`), read once when this VM was made.
    pub profile: HostProfile,
    /// How this VM executes: its execution mode, its interrupt and the host's statics.
    pub execution: ExecutionState,
    /// The intrinsic families this realm installs (`builtin_table`): `ALL` unless an image
    /// proved a family unreachable from its program.
    pub(crate) builtins: &'static BuiltinTable,
    pub specialized: bool,
    pub(crate) heap: Heap,
    pub realm: Realm,
    /// The active realm's builtin prototypes and the realm-following values beside them.
    pub proto: Prototypes,
    // Boxed: frames move between this stack, `frame_pool` and suspended generators by pointer.
    #[allow(clippy::vec_box)]
    pub frames: Vec<Box<Frame>>,
    /// Objects, buffers and sizes kept for reuse instead of made anew.
    pub reuse: ReuseSlots,
    /// The registry its sites are stamped against and the memo of the rows it quickened (`Specializations`).
    /// One cell: an edge installs through it while the VM is shared (a view's derivation, a row's miss).
    pub(crate) specializations: std::cell::RefCell<specializations::Specializations>,
    /// Per-program state beside the program store: contexts, cache layouts and first-call chunks.
    program: ProgramState,
    /// Proved facts about intrinsics and prototype chains, each retired when what it read changes.
    proof: RuntimeProofs,
    /// Activations a running lane holds without frames, boxed so a nested run swaps pointers.
    pub lane_stack: Box<crate::vm::engine_types::LaneStack>,
    /// The lane's running state: its activation stack, the runs it parked and how its last run left.
    pub lane: LaneState,
    /// What the general loop dispatches now: the active program, its context, registers and roots.
    pub active: ActiveState,
    pub with_stack: Vec<Value>,
    /// The placement columns of each unit's solve, by (program, function): the allocation sites of that function
    /// that do not take `Collector` read them. Each unit's solve publishes its columns once it is promoted.
    pub(crate) placements: FxHashMap<(ProgramId, u32), crate::staged::lifetime::PlacementColumns>,
    /// The columns a view derivation solved, by (program, function), queued until `Vm::publish_placements` runs at a
    /// lane exit: a derivation holds only `&Vm` (or runs mid-lane), so it cannot publish and re-form records itself.
    pub(crate) unpublished_placements:
        std::cell::RefCell<Vec<(ProgramId, u32, crate::staged::lifetime::PlacementColumns)>>,
    /// The object records of the live activations' `ActivationFrame` allocations, in allocation order; an
    /// activation frees those above its mark on return or unwind (`leave_region`).
    pub(crate) region_records: Vec<u32>,
    /// The realm's intrinsics as the host bootstrap left them (`seal_startup_intrinsics`).
    startup_intrinsics: startup_intrinsics::StartupIntrinsics,
    /// Dynamic scope state: `with` objects and what lane reads of names past an eval rely on.
    pub scope: ScopeState,
    pub programs: ProgramStore,
    /// Module resolutions, module functions and the WebAssembly JS API state.
    module: ModuleState,
    /// The VM's invalidation counters (`cache_epochs`): the collection count caches key on, and
    /// the field cache table's moves (`CacheEpochs::field_entries`), which a run that kept a
    /// pointer into the table across code that may install a program compares.
    pub cache_epochs: cache_epochs::CacheEpochs,
    shapes: Vec<Shape>,
    /// Facts derived from shapes, which shape compaction and field-cache invalidation reset.
    shape: ShapeLayouts,
    /// Private names' homes and the classes that own them.
    pub private: PrivateState,
    /// The atom tables, the atoms the VM names and the strings it interns.
    pub atom: AtomState,
    /// Every atom, hashed by its text (`atom_keys::text_hash`); equal hashes are told apart
    /// by comparing the texts, which the atom tables hold.
    atoms: hashbrown::HashTable<Atom>,
    /// RegExp matching state and the layouts RegExp objects were verified in.
    regexp: RegExpState,
    pub well_known_symbols: WellKnownSymbols,
    /// Field access sites' entries: adds, accessor and megamorphic reads, stubs and holder hints.
    pub field: FieldSites,
    /// Method call sites' entries and the atoms they read.
    pub method: MethodSites,
    descriptors: FxHashMap<(Value, property_key::PropertyKey), PropertyAttributes>,
    /// Direct and parameter eval state and the dynamic-function budget.
    pub eval: EvalState,
}

#[path = "vm/state_records.rs"]
mod state_records;
pub use state_records::*;

/// The build an image belongs to, which `native_link` checks a runtime library against.
pub(crate) use engine_types::AHEAD_BUILD_ID_PREFIX;
