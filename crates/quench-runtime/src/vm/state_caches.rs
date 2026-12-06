//! Property, atom, string and object caches of a Vm.

use super::*;

/// The property-access caches: field, accessor, add and method sites.
#[quench_macros::test_visible]
pub struct FieldCaches {
    pub field_caches: site_table::CacheSiteTable<FieldCache>,
    /// Field load sites whose data property was found beyond the immediate prototype, by
    /// global site index; cleared with the field caches.
    /// Per cache site, the index of its inherited entry (`Dependencies::inherited`), or
    /// `NO_INHERITED_FIELD`.
    pub(super) inherited_field_indices: site_table::CacheSiteTable<u32>,
    /// Per cache site, the index of its newest accessor entry in `accessor_fields`, or
    /// `NO_ACCESSOR_FIELD`.
    pub(super) accessor_field_indices: site_table::CacheSiteTable<u32>,
    /// Accessor reads (`AccessorFieldCache`), each site's linked newest first through
    /// `next`, up to `ACCESSOR_FIELD_CACHE_WAYS` receiver shapes a site, as an inherited
    /// method's site sees one shape per subclass; cleared with the field caches.
    pub(super) accessor_fields: Vec<AccessorFieldCache>,
    pub field_add_indices: site_table::CacheSiteTable<u32>,
    pub(super) field_add_sets: Vec<FieldAddCacheSet>,
    /// The prototype chains add entries name (`FieldAddCache::chain`), each once; cleared
    /// only with every entry (`field_add_sets` and `keyed_adds`).
    pub(super) field_add_chains: crate::heap::InternedChains,
    /// Adds a keyed `[[Set]]` of a string naming an atom made (`Vm::keyed_add_hit`): a keyed
    /// site's keys vary, so the entries are shared, indexed by source shape and atom
    /// (`keyed_add_index`); cleared with the field caches.
    pub(super) keyed_adds: lazy_table::LazyEntries<FieldAddCache, KEYED_ADD_ENTRIES>,
    pub(super) megamorphic_field_indices: site_table::CacheSiteTable<u32>,
    /// The cache sites whose per-site entries (`field_caches`, `megamorphic_field_indices`,
    /// `field_add_indices`, `inherited_field_indices`) were written since the last
    /// `invalidate_field_caches`, which then resets only those; `None` once they outnumber
    /// `FIELD_CACHE_SPARSE_RESET_SHARE` of the sites, and every site resets.
    pub(super) field_cache_writes: Option<Vec<u32>>,
    pub(super) megamorphic_fields: Vec<FieldCacheSet>,
    /// The megamorphic read stub cache (`field_stubs`): copies of the site entries that
    /// answered reads, by receiver shape and name, shared by every site; cleared with them.
    pub(super) field_stubs: field_stubs::FieldStubs,
    /// The prototype-held reads polymorphic `GetField` records keep as their hints, each
    /// record its own, by index (`Vm::holder_hint_hit`). A hint names its prototype by record
    /// id, so a collection that sweeps that prototype drops the hint's value, and one that
    /// renumbers shapes every hint.
    pub(super) holder_hints: PrototypeHints,
    pub(super) megamorphic_methods: Vec<MethodCacheSet>,
    pub(super) method_caches: method_cache::MethodCacheTable,
    pub method_cache_atoms: method_cache::MethodCacheAtoms,
    /// The inline method-cache sites that may hold an entry for each atom: a superset, pushed
    /// when a site first records the atom, so invalidating an atom visits only its sites.
    pub(super) method_cache_sites: FxHashMap<Atom, Vec<u32>>,
    #[cfg(feature = "profile-aggregate")]
    pub(super) invalidated_methods: FxHashMap<MethodCacheKey, InvalidatedMethod>,
    /// Recent capture walks (`Vm::walked_capture_slots`), direct-mapped by start environment
    /// and depth.
    pub(super) capture_walks: lazy_table::LazyEntries<CaptureWalk, CAPTURE_WALKS>,
    /// The layouts and strings JSON parses share within a collection epoch.
    pub(super) json_parse_cache: json::JsonParseCache,
}

impl FieldCaches {
    pub(super) fn new() -> Self {
        Self {
            field_caches: Default::default(),
            inherited_field_indices: Default::default(),
            accessor_field_indices: Default::default(),
            accessor_fields: Vec::new(),
            field_add_indices: Default::default(),
            field_add_sets: vec![],
            field_add_chains: Default::default(),
            keyed_adds: lazy_table::LazyEntries::new(FieldAddCache::EMPTY),
            megamorphic_field_indices: Default::default(),
            field_cache_writes: Some(Vec::new()),
            megamorphic_fields: vec![],
            field_stubs: Default::default(),
            holder_hints: Default::default(),
            megamorphic_methods: vec![],
            method_caches: Default::default(),
            method_cache_atoms: Default::default(),
            method_cache_sites: Default::default(),
            #[cfg(feature = "profile-aggregate")]
            invalidated_methods: FxHashMap::default(),
            capture_walks: lazy_table::LazyEntries::new(CaptureWalk::EMPTY),
            json_parse_cache: Default::default(),
        }
    }
}

/// The atom table, interned names and symbols, and the native and intrinsic name tables.
#[quench_macros::test_visible]
pub struct AtomState {
    pub(super) atom_text: AtomTable,
    /// Every atom, hashed by its text (`atom_keys::text_hash`); equal hashes are told apart
    /// by comparing the texts, which the atom tables hold.
    pub(super) atoms: hashbrown::HashTable<Atom>,
    /// The atoms that spell canonical array indices, by index: index-keyed lookups find
    /// them without formatting and hashing the decimal text.
    pub(super) array_index_atoms: IndexAtoms,
    /// Every atom name in id order (`atom_text`, then the names the VM appends), shared by
    /// the dynamic and module programs whose atoms are a prefix of the VM's.
    pub atom_sequence: Rc<crate::bytecode::AtomSequence>,
    // One lazily derived class byte per atom; length tracks `atom_sequence`.
    pub(super) atom_classes: Vec<std::cell::Cell<u8>>,
    pub runtime_atoms: RuntimeAtoms,
    pub length_atom: Atom,
    // Cached `prototype` atom; `NO_CACHED_ATOM` until first use after a program reset.
    pub(super) prototype_atom: Atom,
    pub(super) to_fixed_atom: Atom,
    pub(super) to_precision_atom: Atom,
    pub(super) name_atom_memo: name_atom_memo::NameAtomMemo,
    /// The native each intrinsic name read so far stands for (`bytecode::intrinsic_name_native`),
    /// indexed by atom and recorded by its first read (`load_name_resolve_miss`); it lives as long
    /// as the atoms.
    pub intrinsic_natives: Vec<Option<Native>>,
    /// Each native's family, by discriminant, derived on its first call (`Vm::native_family_of`).
    pub(super) native_families: Vec<operations::NativeFamily>,
    /// The compiled chunk of each first-call stub, by its program and function, while both live.
    pub(super) first_chunks: first_call_chunk::FirstChunks,
    pub(super) streamed_stubs: first_call_chunk::StreamedStubs,
    /// The slots of a bound function's target, receiver and arguments in the shape its
    /// environment object has (`Vm::bound_function_parts`): every `bind` gives its environment
    /// the three in one order, so they share it. Shape compaction renumbers shapes and empties it.
    pub(super) bound_parts_layout: std::cell::Cell<Option<(u32, [u16; 3])>>,
    pub(super) symbol_registry: FxHashMap<String, Value>,
    pub well_known_symbols: WellKnownSymbols,
    /// The `typeof` result strings, one table indexed as `bytecode::TYPEOF_NAMES`, interned when the
    /// heap is made (`Vm::intern_typeof_names`). Rooted, so `typeof` neither hashes nor allocates, and a
    /// compiled body may name the table (`staged::value::typeof_string`).
    pub typeof_names: [Value; TYPEOF_NAMES],
    pub(super) dynamic_strings: Option<Box<FxHashMap<u64, Value>>>,
}

impl AtomState {
    pub(super) fn new() -> Self {
        Self {
            atom_text: AtomTable::default(),
            atoms: hashbrown::HashTable::new(),
            array_index_atoms: IndexAtoms::default(),
            atom_sequence: Rc::new(crate::bytecode::AtomSequence::new(Default::default())),
            atom_classes: vec![],
            runtime_atoms: RuntimeAtoms::default(),
            length_atom: u32::MAX,
            prototype_atom: super::builtins::NO_CACHED_ATOM,
            to_fixed_atom: u32::MAX,
            to_precision_atom: u32::MAX,
            name_atom_memo: Default::default(),
            intrinsic_natives: Vec::new(),
            native_families: Vec::new(),
            first_chunks: Default::default(),
            streamed_stubs: Default::default(),
            bound_parts_layout: std::cell::Cell::new(None),
            symbol_registry: FxHashMap::default(),
            well_known_symbols: WellKnownSymbols::default(),
            typeof_names: [Value::UNDEFINED; super::TYPEOF_NAMES],
            dynamic_strings: None,
        }
    }
}

/// The RegExp and string caches: subjects, matchers, match layouts and concatenation memos.
#[quench_macros::test_visible]
pub struct StringState {
    /// The strings most recently matched by a RegExp whose search decodes them, most recent
    /// first, each prepared once for repeated matching (`Vm::regexp_subject`).
    pub(super) regexp_subjects: regexp::SubjectCache,
    /// The atoms concatenations of atom strings and integers spelled (`Vm::memoized_concat`).
    pub(super) concat_memo: string_cache::ConcatMemo,
    pub(super) regexp_matchers: regexp::RegExpMatcherCache,
    /// The header of a new RegExp object of the paired prototype: inline storage in the shape
    /// its own `lastIndex` gives an empty object, as the first one recorded
    /// (`Vm::regexp_from_meta`); derived from shapes, so field-cache invalidation clears it.
    pub(super) regexp_object_header: Option<(Value, crate::heap::InlineObjectHeader)>,
    /// A RegExp receiver shape verified to hold an own writable data `lastIndex` at the paired
    /// slot; derived from shapes, so field-cache invalidation clears it.
    pub(super) regexp_last_index_layouts: Vec<(u32, u32)>,
    /// Derived from shapes, so field-cache invalidation clears it.
    pub(super) regexp_builtin_layouts: Vec<regexp::RegExpBuiltinLayout>,
    /// Derived from shapes, so field-cache invalidation clears it.
    pub(super) regexp_symbol_layouts: Vec<regexp::RegExpSymbolLayout>,
}

impl StringState {
    pub(super) fn new() -> Self {
        Self {
            regexp_subjects: Default::default(),
            concat_memo: Default::default(),
            regexp_matchers: Default::default(),
            regexp_object_header: None,
            regexp_last_index_layouts: Vec::new(),
            regexp_builtin_layouts: Vec::new(),
            regexp_symbol_layouts: Vec::new(),
        }
    }
}

/// Object-level tables: property descriptors, function and module records, and key enumeration memos.
#[quench_macros::test_visible]
pub struct ObjectTables {
    pub(super) descriptors: FxHashMap<(Value, property_key::PropertyKey), PropertyAttributes>,
    // Weak identities; captured environments remain authoritative in function cells.
    pub(super) function_values: function_cache::FunctionValues,
    /// The hoisted function declarations of each module instance, by function id (`ModuleFunctions`).
    pub(super) module_functions: function_cache::ModuleFunctions,
    /// The JavaScript wrapper of each exported Wasm closure, so every export of one
    /// function is one object. Weak: a wrapper nothing holds is made again on demand.
    pub(super) wasm_exported_functions: FxHashMap<Value, WeakHandle>,
    /// Private-name home objects found by `private_name_home`, kept while their starting
    /// environment is live.
    pub(super) private_homes: FxHashMap<PrivateHomeKey, Value>,
    /// The collation `String.prototype.localeCompare` resolves without locales or options
    /// (`Vm::locale_compare_collation`); the host's default locale fixes it.
    pub default_collation: Option<std::rc::Rc<intl_core::Collation>>,
    pub(super) wasm_js: wasm_js::WasmJsIntrinsics,
    pub(super) for_in: object_static::ForInMemo,
    /// What `JSON.stringify`'s plain writer keeps between calls: its text buffer, which a
    /// payload's text would otherwise regrow from empty on each call, and its member plans
    /// (`json::JsonPlainCache`).
    pub(super) json_plain: json::JsonPlainCache,
    pub(super) enumerable_keys: enumerable_key_memo::EnumerableKeyMemo,
    /// Each shape's own enumerable string keys as atoms, by shape id (`Vm::own_enumerable_keys_cached`).
    pub(super) enumerable_key_lists: Vec<Option<std::rc::Rc<[Atom]>>>,
    /// Each shape's own enumerable string keys as string values, by shape id
    /// (`Vm::own_enumerable_key_values_cached`). Not kept by the heap: cleared at every collection.
    pub(super) enumerable_key_value_lists: Vec<Option<std::rc::Rc<[Value]>>>,
}

impl ObjectTables {
    pub(super) fn new() -> Self {
        Self {
            descriptors: FxHashMap::default(),
            function_values: Default::default(),
            module_functions: Default::default(),
            wasm_exported_functions: FxHashMap::default(),
            private_homes: FxHashMap::default(),
            default_collation: None,
            wasm_js: Default::default(),
            for_in: Default::default(),
            json_plain: Default::default(),
            enumerable_keys: Default::default(),
            enumerable_key_lists: Vec::new(),
            enumerable_key_value_lists: Vec::new(),
        }
    }
}
