pub mod builtin_table;
pub mod engine_types;
pub mod fact_edge;
pub mod jit_backend;
pub mod lazy_table;
pub mod pinned;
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

#[quench_macros::test_visible]
pub struct Vm {
    /// Native code's state: native frames and roots, the native table and compiled-tier bookkeeping.
    pub native: NativeState,
    /// Job queue state: the running queue's programs and flags, async waiters and kept-alive targets.
    pub job: JobState,
    /// Call and construction targets and the receiver layouts constructions learn.
    pub call: CallState,
    pub host: Box<dyn Host>,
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
    profile: Profile,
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

/// Facts derived from shapes, which shape compaction and field-cache invalidation reset.
#[quench_macros::test_visible]
pub struct ShapeLayouts {
    /// Each shape's constructor (`ShapeTransition::Constructed` on its chain), derived for
    /// the shapes created since the last collection: a shape's parent precedes it, so a
    /// collection extends this instead of walking every shape. Reset with the shape table.
    constructors: Vec<Value>,
    /// The getters and setters of shapes' accessor descriptors (`ShapeAttributes`).
    accessors: Vec<ShapeAccessors>,
    transitions: shape_transitions::ShapeTransitionIndex,
    slot_memo: shape_memo::ShapeSlotMemo,
    attribute_memo: shape_memo::ShapeAttributeMemo,
    plain_copy: shape_memo::PlainCopyShapeMemo,
    plain_assign: shape_memo::PlainAssignShapeMemo,
    /// The shapes an empty target takes when it adopts a plain source (`adopt_source_shape`).
    adopted: shape_memo::AdoptedShapeMemo,
    /// The final shapes of host records, by their names list (`create_embedding_record`).
    embedding_record: FxHashMap<usize, u32>,
    /// The geometry accessors typed array reads resolve to (`typed_array_geometry_read`).
    typed_array_geometry: typed_array::TypedArrayGeometryProofs,
    function_name: provenance::FunctionNameShapes,
    /// An array shape with no own `@@iterator` (`Vm::array_iteration_intact`).
    array_iteration: Option<u32>,
    /// A Set or Map shape with no own `@@iterator` (`Vm::intact_iteration_kind`).
    collection_iteration: Option<u32>,
    for_in: object_static::ForInMemo,
    /// What `JSON.stringify`'s plain writer keeps between calls: its text buffer, which a
    /// payload's text would otherwise regrow from empty on each call, and its member plans
    /// (`json::JsonPlainCache`).
    json_plain: json::JsonPlainCache,
    /// The `then` a resolution read from promises of one layout (`Vm::memoized_resolution_then`).
    promise_then_memo: std::cell::RefCell<Option<promise::PromiseThenMemo>>,
    enumerable_keys: enumerable_key_memo::EnumerableKeyMemo,
    /// Each shape's own enumerable string keys as atoms, by shape id (`Vm::own_enumerable_keys_cached`).
    enumerable_key_lists: Vec<Option<std::rc::Rc<[Atom]>>>,
    /// Each shape's own enumerable string keys as string values, by shape id
    /// (`Vm::own_enumerable_key_values_cached`). Not kept by the heap: cleared at every collection.
    enumerable_key_value_lists: Vec<Option<std::rc::Rc<[Value]>>>,
    /// The slots of a bound function's target, receiver and arguments in the shape its
    /// environment object has (`Vm::bound_function_parts`): every `bind` gives its environment
    /// the three in one order, so they share it. Shape compaction renumbers shapes and empties it.
    bound_parts_layout: std::cell::Cell<Option<(u32, [u16; 3])>>,
    /// The layouts and strings JSON parses share within a collection epoch.
    json_parse_cache: json::JsonParseCache,
    /// Under reference counts: the shapes whose edges are pinned (`Heap::rc_pin`), and the
    /// heap's pin epoch they were pinned in.
    rc_pinned: usize,
    rc_pin_epoch: u64,
    /// The shapes an ordinary closure's own properties step through, without and with a
    /// `prototype` (`construction::ClosureShapes`); derived from shapes, so field-cache
    /// invalidation clears it.
    closure: [Option<construction::ClosureShapes>; 2],
    /// The shape a promise's resolving function's own `length` and `name` reach
    /// (`Vm::native_with_realm`); derived from shapes, so field-cache invalidation clears it.
    resolver_function: Option<u32>,
    /// The shapes a bound function's own `length` and `name` and its environment's target,
    /// receiver and bound values reach (`Vm::bind_function`), the first one's adds recorded;
    /// derived from shapes, so field-cache invalidation clears it.
    bound_function: Option<(u32, u32)>,
    /// The header of an iterator result `{ value, done }` (`Vm::iterator_result`) and the
    /// prototype it was derived for; derived from shapes, so field-cache invalidation clears it.
    iterator_result_header: Option<(Value, crate::heap::InlineObjectHeader)>,
    /// The shapes of a complete data and accessor property descriptor object
    /// (`Vm::property_descriptor_object`), indexed by `accessor`; derived from shapes, so
    /// field-cache invalidation clears them.
    descriptor: [Option<u32>; 2],
    /// The field slots of the descriptor shape `ToPropertyDescriptor` last read
    /// (`object_descriptors::DescriptorLayout`); derived from shapes.
    descriptor_layout: Option<object_descriptors::DescriptorLayout>,
    /// The host's object templates (`object_template`), indexed by their ids.
    object_templates: Vec<object_template::ObjectTemplate>,
    /// Each object literal site's run header (`Vm::object_site_header`), which holds its shape.
    object: site_table::CacheSiteTable<crate::heap::InlineObjectHeader>,
}

impl ShapeLayouts {
    /// The state of a VM just made.
    fn new() -> Self {
        Self {
            constructors: Vec::new(),
            accessors: Vec::new(),
            transitions: Default::default(),
            slot_memo: Default::default(),
            attribute_memo: Default::default(),
            plain_copy: Default::default(),
            plain_assign: Default::default(),
            adopted: Default::default(),
            embedding_record: Default::default(),
            typed_array_geometry: Default::default(),
            function_name: Default::default(),
            array_iteration: None,
            collection_iteration: None,
            for_in: Default::default(),
            json_plain: Default::default(),
            promise_then_memo: Default::default(),
            enumerable_keys: Default::default(),
            enumerable_key_lists: Vec::new(),
            enumerable_key_value_lists: Vec::new(),
            bound_parts_layout: std::cell::Cell::new(None),
            json_parse_cache: Default::default(),
            rc_pinned: 0,
            rc_pin_epoch: u64::MAX,
            closure: [None; CLOSURE_SHAPE_SLOTS],
            resolver_function: None,
            bound_function: None,
            iterator_result_header: None,
            descriptor: [None; DESCRIPTOR_SHAPE_SLOTS],
            descriptor_layout: None,
            object_templates: Vec::new(),
            object: Default::default(),
        }
    }
}

/// The atom tables, the atoms the VM names and the strings it interns.
#[quench_macros::test_visible]
pub struct AtomState {
    name_memo: name_atom_memo::NameAtomMemo,
    text: AtomTable,
    /// The atoms that spell canonical array indices, by index: index-keyed lookups find
    /// them without formatting and hashing the decimal text.
    array_index: IndexAtoms,
    /// Every atom name in id order (`atom_text`, then the names the VM appends), shared by
    /// the dynamic and module programs whose atoms are a prefix of the VM's.
    pub sequence: Rc<crate::bytecode::AtomSequence>,
    /// The atoms concatenations of atom strings and integers spelled (`Vm::memoized_concat`).
    concat_memo: string_cache::ConcatMemo,
    // One lazily derived class byte per atom; length tracks `atom_sequence`.
    classes: Vec<std::cell::Cell<u8>>,
    dynamic_strings: Option<Box<FxHashMap<u64, Value>>>,
    /// The `typeof` result strings, one table indexed as `bytecode::TYPEOF_NAMES`, interned when the
    /// heap is made (`Vm::intern_typeof_names`). Rooted, so `typeof` neither hashes nor allocates, and a
    /// compiled body may name the table (`staged::value::typeof_string`).
    pub typeof_names: [Value; TYPEOF_NAMES],
    symbol_registry: FxHashMap<String, Value>,
    pub length: Atom,
    // Cached `prototype` atom; `NO_CACHED_ATOM` until first use after a program reset.
    prototype: Atom,
    to_fixed: Atom,
    to_precision: Atom,
    pub runtime: RuntimeAtoms,
}

impl AtomState {
    /// The state of a VM just made.
    fn new() -> Self {
        Self {
            name_memo: Default::default(),
            text: AtomTable::default(),
            array_index: IndexAtoms::default(),
            sequence: Rc::new(crate::bytecode::AtomSequence::new(Default::default())),
            concat_memo: Default::default(),
            classes: vec![],
            dynamic_strings: None,
            typeof_names: [Value::UNDEFINED; TYPEOF_NAMES],
            symbol_registry: FxHashMap::default(),
            length: u32::MAX,
            prototype: builtins::NO_CACHED_ATOM,
            to_fixed: u32::MAX,
            to_precision: u32::MAX,
            runtime: RuntimeAtoms::default(),
        }
    }
}

/// Field access sites' entries: adds, accessor and megamorphic reads, stubs and holder hints.
#[quench_macros::test_visible]
pub struct FieldSites {
    pub caches: site_table::CacheSiteTable<FieldCache>,
    /// Field load sites whose data property was found beyond the immediate prototype, by
    /// global site index; cleared with the field caches.
    /// Per cache site, the index of its inherited entry (`Dependencies::inherited`), or
    /// `NO_INHERITED_FIELD`.
    inherited_indices: site_table::CacheSiteTable<u32>,
    /// Per cache site, the index of its newest accessor entry in `accessor_fields`, or
    /// `NO_ACCESSOR_FIELD`.
    accessor_indices: site_table::CacheSiteTable<u32>,
    /// Accessor reads (`AccessorFieldCache`), each site's linked newest first through
    /// `next`, up to `ACCESSOR_FIELD_CACHE_WAYS` receiver shapes a site, as an inherited
    /// method's site sees one shape per subclass; cleared with the field caches.
    accessors: Vec<AccessorFieldCache>,
    pub add_indices: site_table::CacheSiteTable<u32>,
    add_sets: Vec<FieldAddCacheSet>,
    /// The prototype chains add entries name (`FieldAddCache::chain`), each once; cleared
    /// only with every entry (`field_add_sets` and `keyed_adds`).
    add_chains: crate::heap::InternedChains,
    /// Adds a keyed `[[Set]]` of a string naming an atom made (`Vm::keyed_add_hit`): a keyed
    /// site's keys vary, so the entries are shared, indexed by source shape and atom
    /// (`keyed_add_index`); cleared with the field caches.
    keyed_adds: lazy_table::LazyEntries<FieldAddCache, KEYED_ADD_ENTRIES>,
    megamorphic_indices: site_table::CacheSiteTable<u32>,
    /// The cache sites whose per-site entries (`field_caches`, `megamorphic_field_indices`,
    /// `field_add_indices`, `inherited_field_indices`) were written since the last
    /// `invalidate_field_caches`, which then resets only those; `None` once they outnumber
    /// `FIELD_CACHE_SPARSE_RESET_SHARE` of the sites, and every site resets.
    cache_writes: Option<Vec<u32>>,
    megamorphic: Vec<FieldCacheSet>,
    /// The megamorphic read stub cache (`field_stubs`): copies of the site entries that
    /// answered reads, by receiver shape and name, shared by every site; cleared with them.
    stubs: field_stubs::FieldStubs,
    /// The prototype-held reads polymorphic `GetField` records keep as their hints, each
    /// record its own, by index (`Vm::holder_hint_hit`). A hint names its prototype by record
    /// id, so a collection that sweeps that prototype drops the hint's value, and one that
    /// renumbers shapes every hint.
    holder_hints: PrototypeHints,
}

impl FieldSites {
    /// The state of a VM just made.
    fn new() -> Self {
        Self {
            caches: Default::default(),
            inherited_indices: Default::default(),
            accessor_indices: Default::default(),
            accessors: Vec::new(),
            add_indices: Default::default(),
            add_sets: vec![],
            add_chains: Default::default(),
            keyed_adds: lazy_table::LazyEntries::new(FieldAddCache::EMPTY),
            megamorphic_indices: Default::default(),
            cache_writes: Some(Vec::new()),
            megamorphic: vec![],
            stubs: Default::default(),
            holder_hints: Default::default(),
        }
    }
}

/// Method call sites' entries and the atoms they read.
#[quench_macros::test_visible]
#[derive(Default)]
pub struct MethodSites {
    caches: method_cache::MethodCacheTable,
    megamorphic: Vec<MethodCacheSet>,
    pub cache_atoms: method_cache::MethodCacheAtoms,
    /// The inline method-cache sites that may hold an entry for each atom: a superset, pushed
    /// when a site first records the atom, so invalidating an atom visits only its sites.
    cache_sites: FxHashMap<Atom, Vec<u32>>,
    #[cfg(feature = "profile-aggregate")]
    invalidated: FxHashMap<MethodCacheKey, InvalidatedMethod>,
}

/// Job queue state: the running queue's programs and flags, async waiters and kept-alive targets.
#[quench_macros::test_visible]
pub struct JobState {
    /// The async function a microtask drain resumed whose activation the running lane run is
    /// rooted in (`Vm::resume_job`), else undefined: its `await` of a settled value continues in
    /// place when no other job is queued (`await_miss`).
    pub queue_resumed: Value,
    /// Whether the innermost running job queue has entered the host's context for unobserved
    /// Promise jobs (`Host::enter_unobserved_job`): its consecutive jobs share that entry.
    unobserved_entered: bool,
    /// The programs the running job queues return to, innermost last (`Vm::run_job_queue`):
    /// an await's job leaves its function's program active for the queue's next jobs, so a
    /// collection keeps each of these, which the queue makes active again when it ends.
    queue_programs: Vec<ProgramId>,
    /// Whether the innermost running job queue drains with no stopping condition
    /// (`Vm::run_job_queue`), so an await's job it runs may chain the queue's next ones in its
    /// lane run (`Vm::chain_next_job`).
    queue_chains: bool,
    /// Whether the running job is an unobserved Promise job of a queue that chains
    /// (`Vm::run_promise_job`), until the await resumption it runs takes it
    /// (`Vm::resume_queued_await`).
    chainable: bool,
    /// ECMAScript [[KeptAlive]] targets, held until the host ends a job turn.
    /// The roots `keep_alive` holds until the job ends, by the kept value's bits: one lookup per
    /// `new WeakRef`, where a scan of the list made N of them in one job cost O(N²).
    kept_alive: rustc_hash::FxHashMap<u64, RootId>,
    test262_agent: Test262AgentState,
    shared_async_waiters: Vec<atomics::SharedAsyncWaiter>,
}

impl JobState {
    /// The state of a VM just made.
    fn new() -> Self {
        Self {
            queue_resumed: Value::UNDEFINED,
            unobserved_entered: false,
            queue_programs: Vec::new(),
            queue_chains: false,
            chainable: false,
            kept_alive: rustc_hash::FxHashMap::default(),
            test262_agent: Default::default(),
            shared_async_waiters: Vec::new(),
        }
    }
}

/// Per-program state beside the program store: contexts, cache layouts and first-call chunks.
#[quench_macros::test_visible]
pub struct ProgramState {
    /// Functions lowered from tier 0 whose unlowered copy the next full collection drops
    /// (`Vm::release_lowered_tier0`).
    /// By residual address, which the collection matches against the live programs'.
    lowered_tier0: std::cell::RefCell<Vec<(usize, u32)>>,
    cache_layouts: Vec<ProgramCacheLayout>,
    /// The cache-site ranges of reclaimed programs, by their site counts, which the next
    /// program with the same counts takes over (`append_cache_layout`): a loop of `eval` or
    /// `new Function` makes programs alike, and each had appended ranges that never shrink.
    free_cache_layouts: FxHashMap<crate::bytecode::CacheSiteCounts, Vec<ProgramCacheLayout>>,
    /// Each program's context by its index (`program_context`), derived on its first use.
    contexts: Vec<crate::vm::pinned::Pinned<ProgramContext>>,
    /// The context active before any program is, which `active_context` names until then.
    idle_context: Box<ProgramContext>,
    /// The compiled chunk of each first-call stub, by its program and function, while both live.
    first_chunks: first_call_chunk::FirstChunks,
    streamed_stubs: first_call_chunk::StreamedStubs,
}

impl ProgramState {
    /// The state of a VM just made.
    fn new() -> Self {
        Self {
            lowered_tier0: Default::default(),
            cache_layouts: Vec::new(),
            free_cache_layouts: FxHashMap::default(),
            contexts: Vec::new(),
            idle_context: Box::new(ProgramContext::idle()),
            first_chunks: Default::default(),
            streamed_stubs: Default::default(),
        }
    }
}

/// The build an image belongs to, which `native_link` checks a runtime library against.
pub(crate) use engine_types::AHEAD_BUILD_ID_PREFIX;
