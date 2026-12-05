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
pub use shape_record::*;
#[path = "vm/vm_records.rs"]
mod vm_records;
pub use vm_records::*;
#[path = "vm/execution.rs"]
mod execution;
pub use execution::*;
#[path = "vm/realm_switch.rs"]
mod realm_switch;
pub use realm_switch::*;
#[path = "vm/program_cache.rs"]
mod program_cache;
pub use program_cache::*;
#[path = "vm/call_dispatch.rs"]
mod call_dispatch;
pub use call_dispatch::*;

#[quench_macros::test_visible]
pub struct Vm {
    /// Typed array views' element addresses by view (`typed_array_access::TypedViewCache`).
    typed_views: typed_array_access::TypedViewCache,
    /// VM-wide running-job admission for native microtask checkpoints.
    native_microtask_running: bool,
    /// The async function a microtask drain resumed whose activation the running lane run is
    /// rooted in (`Vm::resume_job`), else undefined: its `await` of a settled value continues in
    /// place when no other job is queued (`await_miss`).
    pub queue_resumed: Value,
    /// Whether the innermost running job queue has entered the host's context for unobserved
    /// Promise jobs (`Host::enter_unobserved_job`): its consecutive jobs share that entry.
    unobserved_jobs_entered: bool,
    /// The native whose fast in-place body a dispatcher tried and declined on the call that is
    /// about to reach its general native, so that native skips that body (the one-shot flag is
    /// taken at each such native's entry, and cleared at each dispatcher attempt).
    pub declined_fast: Option<Native>,
    /// The index a declined `indexOf` or `includes` dense walk stopped at (`Err(Some(index))` of
    /// `dense_search_resume`), recorded with `declined_fast` naming that native and taken with it
    /// by the general native, which resumes its steps there instead of rescanning the prefix.
    pub declined_resume: Option<usize>,
    /// The programs the running job queues return to, innermost last (`Vm::run_job_queue`):
    /// an await's job leaves its function's program active for the queue's next jobs, so a
    /// collection keeps each of these, which the queue makes active again when it ends.
    job_queue_programs: Vec<ProgramId>,
    /// Whether the innermost running job queue drains with no stopping condition
    /// (`Vm::run_job_queue`), so an await's job it runs may chain the queue's next ones in its
    /// lane run (`Vm::chain_next_job`).
    queue_chains: bool,
    /// Whether the running job is an unobserved Promise job of a queue that chains
    /// (`Vm::run_promise_job`), until the await resumption it runs takes it
    /// (`Vm::resume_queued_await`).
    chainable_job: bool,
    pub host: Box<dyn Host>,
    /// The host type's associated functions (`HostStatics::of`), the only host calls that
    /// are not methods of `host`.
    pub(crate) host_statics: crate::host::HostStatics,
    /// `Host::runs_lane`, read once: whether bodies run in the lane (`dispatch_fast`).
    pub runs_lane: bool,
    /// The intrinsic families this realm installs (`builtin_table`): `ALL` unless an image
    /// proved a family unreachable from its program.
    pub(crate) builtins: &'static BuiltinTable,
    pub specialized: bool,
    pub(crate) heap: Heap,
    pub realm: Realm,
    pub object_proto: Value,
    function_proto: Value,
    pub array_proto: Value,
    /// %String.prototype% of the current realm; primitive string property
    /// reads use it directly, so realm switches re-derive it.
    pub string_proto: Value,
    /// %Promise.prototype% of the current realm, which every promise allocation takes
    /// (`Vm::promise_object_with_parent`); it follows the active realm as `string_proto` does.
    promise_proto: Value,
    /// %Promise% of the current realm (`Vm::intrinsic_promise_constructor`), kept beside the
    /// intrinsics table's entry and following the active realm with `promise_proto`.
    promise_constructor: Value,
    /// %Number.prototype% of the main realm: a number primitive's field read takes it
    /// through the site's cache as a string's takes `string_proto`.
    number_proto: Value,
    array_buffer_proto: Value,
    shared_array_buffer_proto: Value,
    array_iterator_proto: Value,
    typed_array_proto: Value,
    /// Each typed-array kind's prototype in the active realm, by discriminant (`TypedArrayKind as usize`):
    /// one list that construction, installation, GC roots and the snapshot all read.
    typed_array_protos: [Value; crate::heap::TypedArrayKind::COUNT],
    pub data_view_proto: Value,
    pub map_proto: Value,
    pub set_proto: Value,
    shadow_realm_proto: Value,
    map_iterator_proto: Value,
    set_iterator_proto: Value,
    pub weak_map_proto: Value,
    pub weak_set_proto: Value,
    weak_ref_proto: Value,
    /// ECMAScript [[KeptAlive]] targets, held until the host ends a job turn.
    /// The roots `keep_alive` holds until the job ends, by the kept value's bits: one lookup per
    /// `new WeakRef`, where a scan of the list made N of them in one job cost O(N²).
    kept_alive: rustc_hash::FxHashMap<u64, RootId>,
    finalization_registry_proto: Value,
    iterator_proto: Value,
    string_iterator_proto: Value,
    regexp_string_iterator_proto: Value,
    generator_proto: Value,
    iterator_helper_proto: Value,
    wrap_for_valid_iterator_proto: Value,
    async_iterator_proto: Value,
    async_generator_proto: Value,
    async_from_sync_iterator_proto: Value,
    regexp_proto: Value,
    pub temporal_plain_date_proto: Value,
    pub temporal_plain_time_proto: Value,
    pub temporal_plain_month_day_proto: Value,
    pub temporal_plain_year_month_proto: Value,
    natives: builtins::NativeTable,
    /// The first realm this VM initialized: the creation realm every function record without a
    /// realm override carries (`Vm::record_realm`). Set once and kept, rooted by the GC.
    main_realm: Value,
    // Boxed: frames move between this stack, `frame_pool` and suspended generators by pointer.
    #[allow(clippy::vec_box)]
    pub frames: Vec<Box<Frame>>,
    native_stack_frames: Vec<(usize, String)>,
    /// Emptied root lists of finished native calls, reused by the next `NativeContext`.
    pub(crate) native_root_lists: Vec<Vec<RootId>>,
    /// Owners with out-of-cell edges at the previous collection, which sizes the next index.
    gc_owned_root_count: usize,
    // Boxed: pooled frames are reused as the `Box<Frame>` the stack and generators hold.
    #[allow(clippy::vec_box)]
    frame_pool: Vec<Box<Frame>>,
    /// Functions lowered from tier 0 whose unlowered copy the next full collection drops
    /// (`Vm::release_lowered_tier0`).
    /// By residual address, which the collection matches against the live programs'.
    lowered_tier0: std::cell::RefCell<Vec<(usize, u32)>>,
    /// Functions proved to be the current realm's natives (`Vm::is_current_realm_native`).
    realm_native_proofs: iterators::RealmNativeProofs,
    /// Emptied call stacks of finished general loops, one per nesting level reached: a loop
    /// takes one on entry, so running a job allocates no stack of its own.
    pub pending_call_stacks: Vec<Vec<dispatch_frame::PendingGeneralCall>>,
    /// Idle JS entry contexts, one per nesting level reached: an entry takes one and a
    /// reentrant entry under it another, so nested native calls allocate none.
    #[allow(clippy::vec_box)]
    #[cfg_attr(not(feature = "native-execution"), allow(dead_code))]
    js_native_contexts: Vec<Box<crate::vm::engine_types::CallContext>>,
    /// The environments native Wasm code holds across its calls into other instances.
    pub native_roots: Box<crate::vm::engine_types::NativeRoots>,
    /// Activations a running lane holds without frames, boxed so a nested run swaps pointers.
    pub lane_stack: Box<crate::vm::engine_types::LaneStack>,
    /// The lane stacks of the runs a nested lane run parked, outermost first (`Vm::nested_lane_run`).
    pub lane_roots: Vec<crate::vm::engine_types::ParkedLane>,
    /// Empty lane stacks a nested run returned, which the next one starts over
    /// (`Vm::nested_lane_run`): a fresh stack reserves its whole value and activation room and
    /// starts with no call target resolved.
    pub spare_lane_stacks: Vec<Box<crate::vm::engine_types::LaneStack>>,
    /// Whether Wasm functions with a compiled denotation run as native code.
    pub execution_mode: ExecutionMode,
    /// Whether any compiled tier may run under this execution mode and memory policy, decided at
    /// the first lane run after either changes (`Vm::lane_tiers_run`): none until then.
    pub lane_tiers_run: Option<bool>,
    pub native_execution_rejections: u64,
    /// Numeric function bodies whose compile runs on the code generator's thread (`Vm::js_tier_compile`).
    pub js_tier_pending: FxHashMap<
        (ProgramId, u32),
        jit_backend::OffThread<Option<crate::vm::engine_types::NumericImage>>,
    >,
    #[cfg(feature = "native-execution")]
    pub native_program_resolver: Option<Box<engine_types::NativeProgramResolver>>,
    pub execution_interrupt: crate::ExecutionInterrupt,
    pub active_call_roots: Vec<Value>,
    /// The frame index of each root activation this Vm's entry points are running (`call_root`,
    /// `call_eval_closure`), innermost last. Global var paths walk them rather than every frame.
    active_roots: Vec<usize>,
    /// The roots of prepared callbacks' proofs (`CallbackProof::Lane`): each proof's callee,
    /// receiver and argument slots, innermost proof last. Apart from `active_call_roots`, so a
    /// native's own nested call roots (`with_call_roots`) neither drop nor displace them.
    prepared_roots: Vec<Value>,
    /// The step natives an iteration proved (`Vm::proved_step_native`), one per `StepNative`.
    step_native_proofs: [iterators::StepNativeProof; iterators::STEP_NATIVES],
    pub with_stack: Vec<Value>,
    /// The realm's intrinsics as the host bootstrap left them (`seal_startup_intrinsics`).
    startup_intrinsics: startup_intrinsics::StartupIntrinsics,
    /// Set by the first `with` entry and never cleared: `Native::WithEnter` is
    /// the only source of with objects, so until it runs no environment
    /// carries any.
    pub with_scope_entered: bool,
    /// Whether the lane's rows may trust every activation's `this` as a direct object
    /// (`dispatch_fast::note_lane_this`): 1 trusted from the start (every tier checks the `this` it binds
    /// once, `CallFrame::call_this_bound`, and the lane each frame it takes over), 2 retired for good.
    pub this_trust: std::cell::Cell<u8>,
    /// What lane reads of names past an eval's scope rely on (`name_scope`).
    pub scope_names: name_scope::DynamicScopeNames,
    test262_agent: Test262AgentState,
    shared_async_waiters: Vec<atomics::SharedAsyncWaiter>,
    pub programs: ProgramStore,
    program_cache_layouts: Vec<ProgramCacheLayout>,
    /// The cache-site ranges of reclaimed programs, by their site counts, which the next
    /// program with the same counts takes over (`append_cache_layout`): a loop of `eval` or
    /// `new Function` makes programs alike, and each had appended ranges that never shrink.
    free_cache_layouts: FxHashMap<crate::bytecode::CacheSiteCounts, Vec<ProgramCacheLayout>>,
    /// The register file of the frame the general loop dispatches; see `run_general_loop`.
    pub active_registers: *mut Value,
    /// The staged row the general loop's fast prelude decoded for the instruction it dispatches and
    /// found the frame left: the arm that runs next takes it as declined, rather than decode and try it again.
    pending_row: Option<crate::staged::Operation<u64, ()>>,
    /// The step result a staged row stopped the general loop's run with (a return, a raise or a
    /// suspension); the fast prelude takes it as the instruction's step result.
    row_stop: Option<Result<StepResult, JsError>>,
    /// How the last lane run left its activation, for the code it exits to to take (`LaneCompletion`).
    pub lane_completion: LaneCompletion,
    /// Where a lane body's native `throw` raised the error in `lane_completion`
    /// (`compiled::raise_site`), which the lane gives it as its source location once it
    /// escapes the native frames (`dispatch_fast::raised_exit_in_lane`).
    pub lane_raise_site: u64,
    /// A lane native call running with its activations still frameless
    /// (`Native::runs_beside_activations`), which the first observer of the frame stack makes
    /// frames (`materialize_deferred_lane`).
    pub lane_deferred: Option<crate::vm::engine_types::DeferredLaneCall>,
    /// The scope `VarOwner::Window` names, read by `Vm::running_owner` while `lane_deferred` stands.
    pub running_window: Option<crate::vm::engine_types::WindowScope>,
    /// The module the host resolved each (referrer, specifier) of a static request to since
    /// the last collection (`Vm::resolve_module_request`). The graph's passes (collection,
    /// pending dependencies, instantiation, evaluation) resolve each request again, and each
    /// resolution read the file and its package scope anew: 3,824 resolutions of 863
    /// requests, 19% of the date-fns npm scenario. A host must load the same module for the
    /// same (referrer, specifier) each time (ECMA-262 HostLoadImportedModule), as Node's
    /// module map does; a collection drops the sources held here.
    resolved_module_requests: rustc_hash::FxHashMap<(String, String), crate::host::ModuleSource>,
    /// The name of the module each (referrer, specifier) resolved to, kept across collections
    /// (`Vm::resolved_module_name`): binding a loaded module's imports needs only its record's
    /// name, and resolving it again after a collection read its file anew. typescript.js
    /// (9 MB) imported from an ES module was read and wrapped again at the run's peak.
    resolved_module_names: rustc_hash::FxHashMap<(String, String), String>,
    /// The native a lane call is running from its caller's frame (`dispatch_fast::call_native_in_lane`),
    /// whose calls of JavaScript run frameless in that lane (`Vm::native_callback_in_lane`).
    pub lane_native: Option<crate::vm::engine_types::LaneNativeCall>,
    /// The active program's context (`program_contexts`), kept by `set_active_program`: its
    /// cache layout and constants are one load from it.
    active_context: *const ProgramContext,
    /// Each program's context by its index (`program_context`), derived on its first use.
    program_contexts: Vec<Box<ProgramContext>>,
    /// The context active before any program is, which `active_context` names until then.
    idle_context: Box<ProgramContext>,
    /// The active program's field cache entries (`CacheSiteTable::entries_from` of its
    /// `field_base`), re-derived by `refresh_active_field_entries` whenever the active program
    /// changes or the table grows: a site's entry is then one load from it.
    active_field_entries: *const <FieldCache as site_table::SiteEntry>::Stored,
    /// The VM's invalidation counters (`cache_epochs`): the collection count caches key on, and
    /// the field cache table's moves (`CacheEpochs::field_entries`), which a run that kept a
    /// pointer into the table across code that may install a program compares.
    pub cache_epochs: cache_epochs::CacheEpochs,
    pub active_program: ProgramId,
    profile: Profile,
    shapes: Vec<Shape>,
    /// Each shape's constructor (`ShapeTransition::Constructed` on its chain), derived for
    /// the shapes created since the last collection: a shape's parent precedes it, so a
    /// collection extends this instead of walking every shape. Reset with the shape table.
    shape_constructors: Vec<Value>,
    /// The getters and setters of shapes' accessor descriptors (`ShapeAttributes`).
    shape_accessors: Vec<ShapeAccessors>,
    transitions: shape_transitions::ShapeTransitionIndex,
    shape_slot_memo: shape_memo::ShapeSlotMemo,
    shape_attribute_memo: shape_memo::ShapeAttributeMemo,
    plain_copy_shapes: shape_memo::PlainCopyShapeMemo,
    plain_assign_shapes: shape_memo::PlainAssignShapeMemo,
    /// The shapes an empty target takes when it adopts a plain source (`adopt_source_shape`).
    adopted_shapes: shape_memo::AdoptedShapeMemo,
    /// The final shapes of host records, by their names list (`create_embedding_record`).
    embedding_record_shapes: FxHashMap<usize, u32>,
    /// The geometry accessors typed array reads resolve to (`typed_array_geometry_read`).
    typed_array_geometry: typed_array::TypedArrayGeometryProofs,
    function_name_shapes: provenance::FunctionNameShapes,
    symbol_write_proofs: symbol_write_proof::SymbolWriteProofs,
    symbol_load_proofs: symbol_load_proof::SymbolLoadProofs,
    /// Lane private-name sites' homes (`private_site_home`).
    pub private_site_homes: private_site_home::PrivateSiteHomes,
    /// The classes evaluated once and the private names they own, whose sites each meet one
    /// home for good, so a receiver shape alone proves the brand (`Vm::note_class_evaluation`).
    pub private_classes: private_site_home::PrivateClasses,
    /// An array shape with no own `@@iterator` (`Vm::array_iteration_intact`).
    array_iteration_shape: Option<u32>,
    /// A Set or Map shape with no own `@@iterator` (`Vm::intact_iteration_kind`).
    collection_iteration_shape: Option<u32>,
    array_species_proof: Option<array::ArraySpeciesProof>,
    /// An array shape no `@@isConcatSpreadable` reaches, while the cell of `Array.prototype`
    /// and `Object.prototype` holds (`Vm::concat_spreadable_absent`).
    concat_spreadable_proof: Option<(u32, crate::heap::ChainCell)>,
    for_in: object_static::ForInMemo,
    /// What `JSON.stringify`'s plain writer keeps between calls: its text buffer, which a
    /// payload's text would otherwise regrow from empty on each call, and its member plans
    /// (`json::JsonPlainCache`).
    json_plain: json::JsonPlainCache,
    species_slot_proof: std::cell::Cell<Option<object_get::SpeciesSlotProof>>,
    /// That an iterator prototype's chain lacks a name (`Vm::iterator_lacks_property`): the
    /// prototype, the name (`PropertyKey::key32`) and the cell of the chain it was proved over.
    iterator_absence_proof: std::cell::Cell<Option<(Value, u32, crate::heap::ChainCell)>>,
    /// That a realm's `%Object.prototype%` chain lacks `then` (`Vm::then_absence_proved`): the
    /// prototype and the cell of the chain it was proved over.
    then_absence_proof: Option<(Value, crate::heap::ChainCell)>,
    /// The last proof that a promise's species constructor is `%Promise%` (`promise_species_proved`).
    promise_species_proof: std::cell::RefCell<Option<promise::PromiseSpeciesProof>>,
    /// The `then` a resolution read from promises of one layout (`Vm::memoized_resolution_then`).
    promise_then_memo: std::cell::RefCell<Option<promise::PromiseThenMemo>>,
    enumerable_keys: enumerable_key_memo::EnumerableKeyMemo,
    /// Each shape's own enumerable string keys as atoms, by shape id (`Vm::own_enumerable_keys_cached`).
    enumerable_key_lists: Vec<Option<std::rc::Rc<[Atom]>>>,
    /// Each shape's own enumerable string keys as string values, by shape id
    /// (`Vm::own_enumerable_key_values_cached`). Not kept by the heap: cleared at every collection.
    enumerable_key_value_lists: Vec<Option<std::rc::Rc<[Value]>>>,
    name_atom_memo: name_atom_memo::NameAtomMemo,
    atom_text: AtomTable,
    /// Every atom, hashed by its text (`atom_keys::text_hash`); equal hashes are told apart
    /// by comparing the texts, which the atom tables hold.
    atoms: hashbrown::HashTable<Atom>,
    /// The atoms that spell canonical array indices, by index: index-keyed lookups find
    /// them without formatting and hashing the decimal text.
    array_index_atoms: IndexAtoms,
    /// Every atom name in id order (`atom_text`, then the names the VM appends), shared by
    /// the dynamic and module programs whose atoms are a prefix of the VM's.
    pub atom_sequence: Rc<crate::bytecode::AtomSequence>,
    /// The strings most recently matched by a RegExp whose search decodes them, most recent
    /// first, each prepared once for repeated matching (`Vm::regexp_subject`).
    regexp_subjects: regexp::SubjectCache,
    /// The atoms concatenations of atom strings and integers spelled (`Vm::memoized_concat`).
    concat_memo: string_cache::ConcatMemo,
    regexp_matchers: regexp::RegExpMatcherCache,
    // One lazily derived class byte per atom; length tracks `atom_sequence`.
    atom_classes: Vec<std::cell::Cell<u8>>,
    /// The native each intrinsic name read so far stands for (`bytecode::intrinsic_name_native`),
    /// indexed by atom and recorded by its first read (`load_name_resolve_miss`); it lives as long
    /// as the atoms.
    pub intrinsic_natives: Vec<Option<Native>>,
    /// Each native's family, by discriminant, derived on its first call (`Vm::native_family_of`).
    native_families: Vec<operations::NativeFamily>,
    /// The compiled chunk of each first-call stub, by its program and function, while both live.
    first_chunks: first_call_chunk::FirstChunks,
    streamed_stubs: first_call_chunk::StreamedStubs,
    dynamic_strings: Option<Box<FxHashMap<u64, Value>>>,
    /// The `typeof` result strings, one table indexed as `bytecode::TYPEOF_NAMES`, interned when the
    /// heap is made (`Vm::intern_typeof_names`). Rooted, so `typeof` neither hashes nor allocates, and a
    /// compiled body may name the table (`staged::value::typeof_string`).
    pub typeof_names: [Value; TYPEOF_NAMES],
    symbol_registry: FxHashMap<String, Value>,
    pub well_known_symbols: WellKnownSymbols,
    /// The slots of a bound function's target, receiver and arguments in the shape its
    /// environment object has (`Vm::bound_function_parts`): every `bind` gives its environment
    /// the three in one order, so they share it. Shape compaction renumbers shapes and empties it.
    bound_parts_layout: std::cell::Cell<Option<(u32, [u16; 3])>>,
    pub call_targets: lazy_table::LazyTable<InLoopCallTarget, CALL_TARGET_CACHE_SIZE>,
    construct_targets: lazy_table::LazyEntries<ConstructTarget, CALL_TARGET_CACHE_SIZE>,
    pub frameless: crate::vm::engine_types::CalleeAdmissions,
    pub field_caches: site_table::CacheSiteTable<FieldCache>,
    /// Field load sites whose data property was found beyond the immediate prototype, by
    /// global site index; cleared with the field caches.
    /// Per cache site, the index of its inherited entry (`Dependencies::inherited`), or
    /// `NO_INHERITED_FIELD`.
    inherited_field_indices: site_table::CacheSiteTable<u32>,
    /// Per cache site, the index of its newest accessor entry in `accessor_fields`, or
    /// `NO_ACCESSOR_FIELD`.
    accessor_field_indices: site_table::CacheSiteTable<u32>,
    /// Accessor reads (`AccessorFieldCache`), each site's linked newest first through
    /// `next`, up to `ACCESSOR_FIELD_CACHE_WAYS` receiver shapes a site, as an inherited
    /// method's site sees one shape per subclass; cleared with the field caches.
    accessor_fields: Vec<AccessorFieldCache>,
    pub field_add_indices: site_table::CacheSiteTable<u32>,
    field_add_sets: Vec<FieldAddCacheSet>,
    /// The prototype chains add entries name (`FieldAddCache::chain`), each once; cleared
    /// only with every entry (`field_add_sets` and `keyed_adds`).
    field_add_chains: crate::heap::InternedChains,
    /// The layouts and strings JSON parses share within a collection epoch.
    json_parse_cache: json::JsonParseCache,
    /// Adds a keyed `[[Set]]` of a string naming an atom made (`Vm::keyed_add_hit`): a keyed
    /// site's keys vary, so the entries are shared, indexed by source shape and atom
    /// (`keyed_add_index`); cleared with the field caches.
    keyed_adds: lazy_table::LazyEntries<FieldAddCache, KEYED_ADD_ENTRIES>,
    megamorphic_field_indices: site_table::CacheSiteTable<u32>,
    /// The cache sites whose per-site entries (`field_caches`, `megamorphic_field_indices`,
    /// `field_add_indices`, `inherited_field_indices`) were written since the last
    /// `invalidate_field_caches`, which then resets only those; `None` once they outnumber
    /// `FIELD_CACHE_SPARSE_RESET_SHARE` of the sites, and every site resets.
    field_cache_writes: Option<Vec<u32>>,
    megamorphic_fields: Vec<FieldCacheSet>,
    /// The megamorphic read stub cache (`field_stubs`): copies of the site entries that
    /// answered reads, by receiver shape and name, shared by every site; cleared with them.
    field_stubs: field_stubs::FieldStubs,
    /// The prototype-held reads polymorphic `GetField` records keep as their hints, each
    /// record its own, by index (`Vm::holder_hint_hit`). A hint names its prototype by record
    /// id, so a collection that sweeps that prototype drops the hint's value, and one that
    /// renumbers shapes every hint.
    holder_hints: PrototypeHints,
    /// Under reference counts: the shapes whose edges are pinned (`Heap::rc_pin`), and the
    /// heap's pin epoch they were pinned in.
    rc_pinned_shapes: usize,
    rc_pin_epoch: u64,
    pub length_atom: Atom,
    // Cached `prototype` atom; `NO_CACHED_ATOM` until first use after a program reset.
    prototype_atom: Atom,
    /// Non-dictionary constructor shapes verified to have no own `@@hasInstance` and a
    /// data `prototype` at the paired slot, direct-mapped by shape; derived from shapes, so
    /// field-cache invalidation clears them.
    instanceof_constructor_layouts: [Option<(u32, usize)>; INSTANCEOF_CONSTRUCTOR_LAYOUTS],
    /// What `key in object` answered of receiver shapes and keys (`in_presence`), direct-mapped; derived from
    /// shapes, so field-cache invalidation clears it.
    in_presences: [Option<in_presence::InPresence>; in_presence::IN_PRESENCES],
    /// Constructor prototypes (a subclass's parent constructor, `%TypedArray%`) proved to
    /// inherit the native `@@hasInstance` (`Vm::inherits_native_has_instance`), each with the
    /// cell of the chain its proof read (`Vm::chain_cell`): the proof marks every link of the
    /// chain a prototype, so a change to one, or its death, retires it. Direct-mapped by the
    /// holder's cell.
    instanceof_inheriting_holders:
        [Option<(Value, crate::heap::ChainCell)>; INSTANCEOF_CONSTRUCTOR_LAYOUTS],
    /// Per constructor, direct-mapped by its cell, the link of its `prototype` object while
    /// a watch on its values and layout holds, and the cell of the chain it inherits
    /// `@@hasInstance` through (`Vm::proved_instanceof`).
    instanceof_proofs: [(
        Value,
        crate::heap::ProtoLink,
        Option<(crate::heap::PrototypeValueWatch, crate::heap::ChainCell)>,
    ); INSTANCEOF_CONSTRUCTOR_LAYOUTS],
    /// The shapes an ordinary closure's own properties step through, without and with a
    /// `prototype` (`construction::ClosureShapes`); derived from shapes, so field-cache
    /// invalidation clears it.
    closure_shapes: [Option<construction::ClosureShapes>; 2],
    /// The shape a promise's resolving function's own `length` and `name` reach
    /// (`Vm::native_with_realm`); derived from shapes, so field-cache invalidation clears it.
    resolver_function_shape: Option<u32>,
    /// The shapes a bound function's own `length` and `name` and its environment's target,
    /// receiver and bound values reach (`Vm::bind_function`), the first one's adds recorded;
    /// derived from shapes, so field-cache invalidation clears it.
    bound_function_shape: Option<(u32, u32)>,
    /// The parts of a recorded closure that depend on its function and realm alone
    /// (`construction::ClosureTemplate`); derived from shapes, so field-cache invalidation
    /// clears it.
    closure_templates:
        lazy_table::LazyEntries<Option<construction::ClosureTemplate>, CLOSURE_TEMPLATES>,
    /// The header of an iterator result `{ value, done }` (`Vm::iterator_result`) and the
    /// prototype it was derived for; derived from shapes, so field-cache invalidation clears it.
    iterator_result_header: Option<(Value, crate::heap::InlineObjectHeader)>,
    /// The one `{ value, done }` result a lane iterator step reuses (`Vm::reused_iterator_result`),
    /// `undefined` until the first; cleared with `iterator_result_header`.
    reused_iterator_result: Value,
    /// The one `[key, value]` pair a for-of step over entries reuses when the step's value goes
    /// only to an array pattern (`Vm::iterator_item_value`), `undefined` until the first;
    /// cleared with `reused_iterator_result`.
    shared_entry_pair: Value,
    /// Whether the entry step running now may yield `shared_entry_pair`
    /// (`iterator_step_reads_miss`).
    share_entry_pair: bool,
    /// A spent await state no reaction, job or continuation names, which the next await
    /// arms instead of allocating one (`Vm::armed_await_state`); `undefined` when there is
    /// none. A root, so it outlives collections; cleared with the heap it belongs to.
    spare_await_state: Value,
    /// The shapes of a complete data and accessor property descriptor object
    /// (`Vm::property_descriptor_object`), indexed by `accessor`; derived from shapes, so
    /// field-cache invalidation clears them.
    descriptor_shapes: [Option<u32>; 2],
    /// The field slots of the descriptor shape `ToPropertyDescriptor` last read
    /// (`object_descriptors::DescriptorLayout`); derived from shapes.
    descriptor_layout: Option<object_descriptors::DescriptorLayout>,
    /// The header of a new RegExp object of the paired prototype: inline storage in the shape
    /// its own `lastIndex` gives an empty object, as the first one recorded
    /// (`Vm::regexp_from_meta`); derived from shapes, so field-cache invalidation clears it.
    regexp_object_header: Option<(Value, crate::heap::InlineObjectHeader)>,
    /// A RegExp receiver shape verified to hold an own writable data `lastIndex` at the paired
    /// slot; derived from shapes, so field-cache invalidation clears it.
    regexp_last_index_layouts: Vec<(u32, u32)>,
    /// Derived from shapes, so field-cache invalidation clears it.
    regexp_builtin_layouts: Vec<regexp::RegExpBuiltinLayout>,
    /// Derived from shapes, so field-cache invalidation clears it.
    regexp_symbol_layouts: Vec<regexp::RegExpSymbolLayout>,
    /// An object verified to hold the native `Function.prototype[@@hasInstance]` as a
    /// non-writable, non-configurable data property, which it then holds for its lifetime;
    /// rooted so the identity stays meaningful. `Value::NULL` when none.
    instanceof_has_instance_holder: Value,
    /// `instanceof_has_instance_holder` as a prototype link (`ProtoLink::of`), set with it,
    /// so the steady `instanceof` compares a constructor's link undecoded.
    instanceof_has_instance_link: ProtoLink,
    /// Recent capture walks (`Vm::walked_capture_slots`), direct-mapped by start environment
    /// and depth.
    capture_walks: lazy_table::LazyEntries<CaptureWalk, CAPTURE_WALKS>,
    to_fixed_atom: Atom,
    to_precision_atom: Atom,
    pub runtime_atoms: RuntimeAtoms,
    /// `Vm::constructed_shape` answers; cleared by every collection.
    constructed_shapes: [provenance::ConstructedShape; provenance::CONSTRUCTED_SHAPE_ENTRIES],
    /// `Vm::preshape_receiver` answers: the constant or declared layout a construction
    /// allocates its receiver in; cleared by every collection and with the heap.
    preshaped_receivers: lazy_table::LazyEntries<
        preshaped_receiver::PreshapedReceiver,
        { preshaped_receiver::PRESHAPED_RECEIVER_ENTRIES },
    >,
    /// What constructions' receivers reach, per `new.target` (`Vm::preshape_receiver`'s slack
    /// tracking); kept across collections, which restart its sampling.
    learned_receivers: lazy_table::LazyEntries<
        preshaped_receiver::LearnedReceiver,
        { preshaped_receiver::LEARNED_RECEIVER_ENTRIES },
    >,
    /// The host's object templates (`object_template`), indexed by their ids.
    object_templates: Vec<object_template::ObjectTemplate>,
    method_caches: method_cache::MethodCacheTable,
    megamorphic_methods: Vec<MethodCacheSet>,
    pub method_cache_atoms: method_cache::MethodCacheAtoms,
    /// The inline method-cache sites that may hold an entry for each atom: a superset, pushed
    /// when a site first records the atom, so invalidating an atom visits only its sites.
    method_cache_sites: FxHashMap<Atom, Vec<u32>>,
    #[cfg(feature = "profile-aggregate")]
    invalidated_methods: FxHashMap<MethodCacheKey, InvalidatedMethod>,
    object_shapes: site_table::CacheSiteTable<u32>,
    descriptors: FxHashMap<(Value, property_key::PropertyKey), PropertyAttributes>,
    // Weak identities; captured environments remain authoritative in function cells.
    function_values: function_cache::FunctionValues,
    /// The hoisted function declarations of each module instance, by function id (`ModuleFunctions`).
    module_functions: function_cache::ModuleFunctions,
    /// The JavaScript wrapper of each exported Wasm closure, so every export of one
    /// function is one object. Weak: a wrapper nothing holds is made again on demand.
    wasm_exported_functions: FxHashMap<Value, WeakHandle>,
    /// Private-name home objects found by `private_name_home`, kept while their starting
    /// environment is live.
    private_homes: FxHashMap<PrivateHomeKey, Value>,
    /// The collation `String.prototype.localeCompare` resolves without locales or options
    /// (`Vm::locale_compare_collation`); the host's default locale fixes it.
    pub default_collation: Option<std::rc::Rc<intl_core::Collation>>,
    wasm_js: wasm_js::WasmJsIntrinsics,
    pub direct_eval: bool,
    /// The direct evals running above lane activations (`var_owner::EvalCaller`), innermost last.
    pub eval_callers: Vec<EvalCaller>,
    direct_eval_var_program: Option<ProgramId>,
    /// The Function-constructor programs this VM may still offer the host's compile cache
    /// (`DYNAMIC_FUNCTIONS_KEPT`).
    dynamic_functions_to_keep: u16,
    pub parameter_eval: bool,
    eval_script_context: bool,
    deferred_dependency_batch: bool,
    pub construct_target: Option<ConstructionTarget>,
    random_state: u64,
}

/// The build an image belongs to, which `native_link` checks a runtime library against.
pub(crate) use engine_types::AHEAD_BUILD_ID_PREFIX;
