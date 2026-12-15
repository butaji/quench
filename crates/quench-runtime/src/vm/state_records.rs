use quench_rows::SlotIndex;

use super::*;

/// Facts derived from shapes, which shape compaction and retirement (`Vm::retire_dependency`) reset.
#[quench_macros::test_visible]
pub struct ShapeLayouts {
    /// Each shape's constructor (`ShapeTransition::Constructed` on its chain), derived for
    /// the shapes created since the last collection: a shape's parent precedes it, so a
    /// collection extends this instead of walking every shape. Reset with the shape table.
    pub(super) constructors: Vec<Value>,
    /// The getters and setters of shapes' accessor descriptors (`ShapeAttributes`).
    pub(super) accessors: Vec<ShapeAccessors>,
    pub(super) transitions: shape_transitions::ShapeTransitionIndex,
    pub(super) slot_memo: shape_memo::ShapeSlotMemo,
    pub(super) attribute_memo: shape_memo::ShapeAttributeMemo,
    pub(super) plain_copy: shape_memo::PlainCopyShapeMemo,
    pub(super) plain_assign: shape_memo::PlainAssignShapeMemo,
    /// The shapes an empty target takes when it adopts a plain source (`adopt_source_shape`).
    pub(super) adopted: shape_memo::AdoptedShapeMemo,
    /// The final shapes of host records, by their names list (`create_embedding_record`).
    pub(super) embedding_record: FxHashMap<usize, u32>,
    /// The geometry accessors typed array reads resolve to (`typed_array_geometry_read`).
    pub(super) typed_array_geometry: typed_array::TypedArrayGeometryProofs,
    pub(super) function_name: provenance::FunctionNameShapes,
    /// An array shape with no own `@@iterator`, independent of the prototype fuses
    /// (`Vm::array_iteration_intact`).
    pub(super) array_iteration: Option<quench_edge::ShapeId>,
    /// A Set or Map shape with no own `@@iterator` (`Vm::intact_iteration_kind`).
    pub(super) collection_iteration: Option<quench_edge::ShapeId>,
    /// Per iteration kind, the holders of its fuses it was proved at, held on the fuses
    /// (`Vm::iteration_fuses_intact`).
    pub(super) iteration_fuses: [Option<crate::vm::cache_dependents::HeldCache<(Value, Value)>>;
        iterators::IterationSource::COUNT],
    pub(super) for_in: object_static::ForInMemo,
    /// What `JSON.stringify`'s plain writer keeps between calls: its text buffer, which a
    /// payload's text would otherwise regrow from empty on each call, and its member plans
    /// (`json::JsonPlainCache`).
    pub(super) json_plain: json::JsonPlainCache,
    /// The `then` a resolution read from promises of one layout (`Vm::memoized_resolution_then`).
    pub(super) promise_then_memo: std::rc::Rc<std::cell::RefCell<Option<promise::PromiseThenMemo>>>,
    pub(super) enumerable_keys: enumerable_key_memo::EnumerableKeyMemo,
    /// Each shape's own enumerable string keys: their atoms (`Vm::own_enumerable_keys_cached`)
    /// and, once made, their string values (`Vm::own_enumerable_key_values_of_shape`).
    pub(super) enumerable_key_table: object_keys::ShapeKeyTable,
    /// The slots of a bound function's target, receiver and arguments in the shape its
    /// environment object has (`Vm::bound_function_parts`): every `bind` gives its environment
    /// the three in one order, so they share it. Shape compaction renumbers shapes and empties it.
    pub(super) bound_parts_layout: std::cell::Cell<Option<(quench_edge::ShapeId, [SlotIndex; 3])>>,
    /// The layouts and strings JSON parses share within a collection epoch.
    pub(super) json_parse_cache: json::JsonParseCache,
    /// The shapes an ordinary closure's own properties step through, without and with a
    /// `prototype` (`construction::ClosureShapes`); derived from shapes, so field-cache
    /// invalidation clears it.
    pub(super) closure: construction::ClosureShapes,
    /// The shapes a bound function's own `length` and `name` and its environment's target,
    /// receiver and bound values reach (`Vm::bind_function`), the first one's adds recorded;
    /// derived from shapes, so field-cache invalidation clears it.
    pub(super) bound_function: Option<(u32, u32)>,
    /// The header of an iterator result `{ value, done }` (`Vm::iterator_result`) and the
    /// prototype it was derived for; derived from shapes, so field-cache invalidation clears it.
    pub(super) iterator_result_header: Option<(Value, crate::heap::InlineObjectHeader)>,
    /// The shapes of a complete data and accessor property descriptor object
    /// (`Vm::property_descriptor_object`), indexed by `accessor`; derived from shapes, so
    /// field-cache invalidation clears them.
    pub(super) descriptor: [Option<u32>; 2],
    /// The field slots of the descriptor shape `ToPropertyDescriptor` last read
    /// (`object_descriptors::DescriptorLayout`); derived from shapes.
    pub(super) descriptor_layout: Option<object_descriptors::DescriptorLayout>,
    /// Each object literal site's run header (`Vm::object_site_header`), which holds its shape.
    pub(super) object: site_table::CacheSiteTable<crate::heap::InlineObjectHeader>,
}

impl ShapeLayouts {
    /// The state of a VM just made.
    pub(super) fn new() -> Self {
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
            iteration_fuses: Default::default(),
            for_in: Default::default(),
            json_plain: Default::default(),
            promise_then_memo: Default::default(),
            enumerable_keys: Default::default(),
            enumerable_key_table: Default::default(),
            bound_parts_layout: std::cell::Cell::new(None),
            json_parse_cache: Default::default(),
            closure: Default::default(),
            bound_function: None,
            iterator_result_header: None,
            descriptor: [None; DESCRIPTOR_SHAPE_SLOTS],
            descriptor_layout: None,
            object: Default::default(),
        }
    }
}

/// The atom tables, the atoms the VM names and the strings it interns.
#[quench_macros::test_visible]
pub struct AtomState {
    pub(super) name_memo: name_atom_memo::NameAtomMemo,
    pub(super) text: AtomTable,
    /// The atoms that spell canonical array indices, by index: index-keyed lookups find
    /// them without formatting and hashing the decimal text.
    pub(super) array_index: IndexAtoms,
    /// Every atom name in id order (`atom_text`, then the names the VM appends), shared by
    /// the dynamic and module programs whose atoms are a prefix of the VM's.
    pub sequence: Rc<crate::bytecode::AtomSequence>,
    /// The atoms concatenations of atom strings and integers spelled (`Vm::memoized_concat`).
    pub(super) concat_memo: string_cache::ConcatMemo,
    // One lazily derived class byte per atom; length tracks `atom_sequence`.
    pub(super) classes: Vec<std::cell::Cell<u8>>,
    pub(super) dynamic_strings: Option<Box<FxHashMap<u64, Value>>>,
    /// The `typeof` result strings, one table indexed as `bytecode::TYPEOF_NAMES`, interned when the
    /// heap is made (`Vm::intern_typeof_names`). Rooted, so `typeof` neither hashes nor allocates, and a
    /// compiled body may name the table (`staged::value::typeof_string`).
    pub typeof_names: [Value; TYPEOF_NAMES],
    pub(super) symbol_registry: FxHashMap<String, Value>,
    pub length: Atom,
    // Cached `prototype` atom; `NO_CACHED_ATOM` until first use after a program reset.
    pub(super) prototype: Atom,
    pub(super) to_fixed: Atom,
    pub(super) to_precision: Atom,
    pub runtime: RuntimeAtoms,
    pub(in crate::vm) meta_hooks: meta_hooks::MetaHookState,
}

/// Field access sites' entries: adds, accessor and megamorphic reads, and holder hints.
#[quench_macros::test_visible]
pub struct FieldSites {
    pub caches: site_table::CacheSiteTable<FieldCache>,
    /// Field load sites whose data property was found beyond the immediate prototype, by
    /// global site index; cleared with the field caches.
    /// Per cache site, the index of its newest inherited entry in `FieldFactTables::inherited`, or
    /// `NO_INHERITED_FIELD`.
    pub(super) inherited_indices: site_table::CacheSiteTable<u32>,
    /// Per cache site, the index of its newest accessor entry in `accessor_fields`, or
    /// `NO_ACCESSOR_FIELD`.
    pub(super) accessor_indices: site_table::CacheSiteTable<u32>,
    /// Accessor reads (`AccessorFieldCache`), each site's linked newest first through
    /// `next`, up to `ACCESSOR_FIELD_CACHE_WAYS` receiver shapes a site, as an inherited
    /// method's site sees one shape per subclass; cleared with the field caches.
    pub add_indices: site_table::CacheSiteTable<u32>,
    /// The prototype chains add entries name (`FieldAddCache::chain`), each once; they name shape
    /// ids, so only `clear_fact_entries` drops them.
    pub(super) add_chains: crate::heap::InternedChains,
    /// The add sets, keyed adds, accessor and inherited entries, behind one cell: a fact's dependent
    /// (`Vm::field_fact_dependent`) holds it weakly and empties the entries resting on its fact.
    pub(super) tables: Rc<std::cell::RefCell<FieldFactTables>>,
    /// The live dependent of each fact key (`FieldKey`), by key.
    pub(super) owners: std::cell::RefCell<FxHashMap<FieldKey, Rc<super::cache_dependents::ClearOnRetire>>>,
    pub(super) megamorphic_indices: site_table::CacheSiteTable<u32>,
    /// The cache sites whose per-site entries (`field_caches`, `megamorphic_field_indices`,
    /// `field_add_indices`, `inherited_field_indices`) were written since the last retirement,
    /// which then resets only those (`reset_written`); `None` once they outnumber
    /// `FIELD_CACHE_SPARSE_RESET_SHARE` of the sites, and every site resets.
    pub(super) cache_writes: Option<Vec<u32>>,
    pub(super) megamorphic: Vec<FieldCacheSet>,
    /// The prototype-held reads polymorphic `GetField` records keep as their hints, each
    /// record its own, by index (`Vm::holder_hint_hit`). A hint names its prototype by record
    /// id, so a collection that sweeps that prototype drops the hint's value, and one that
    /// renumbers shapes every hint.
    pub(super) holder_hints: PrototypeHints,
}

/// Runs `$body` on each per-site table of `$sites` (a `FieldSites`), in layout order, with
/// `$table` bound to the table and `$empty` to its empty entry (`_` where unused). This is the
/// one list of the tables: the destructuring names every field, so a new field must be listed
/// here, as a table or as `_`.
macro_rules! each_field_site_table {
    ($sites:expr, |$table:ident, $empty:pat_param| $body:expr) => {{
        let FieldSites {
            caches,
            add_indices,
            megamorphic_indices,
            inherited_indices,
            accessor_indices,
            tables: _,
            owners: _,
            add_chains: _,
            cache_writes: _,
            megamorphic: _,
            holder_hints: _,
        } = $sites;
        {
            let $table = caches;
            let $empty = EMPTY_CACHE;
            $body
        }
        {
            let $table = add_indices;
            let $empty = NO_FIELD_ADD_SET;
            $body
        }
        {
            let $table = megamorphic_indices;
            let $empty = NO_MEGAMORPHIC_FIELD;
            $body
        }
        {
            let $table = inherited_indices;
            let $empty = NO_INHERITED_FIELD;
            $body
        }
        {
            let $table = accessor_indices;
            let $empty = NO_ACCESSOR_FIELD;
            $body
        }
    }};
}

impl FieldSites {
    /// The state of a VM just made.
    pub(super) fn new() -> Self {
        Self {
            caches: Default::default(),
            inherited_indices: Default::default(),
            accessor_indices: Default::default(),
            add_indices: Default::default(),
            add_chains: Default::default(),
            tables: Rc::new(std::cell::RefCell::new(FieldFactTables::new())),
            owners: Default::default(),
            megamorphic_indices: Default::default(),
            cache_writes: Some(Vec::new()),
            megamorphic: vec![],
            holder_hints: Default::default(),
        }
    }

    /// Drops every add set, keyed add, accessor and inherited entry, resting record and owner, and the interned add chains. They name
    /// shape ids, so shape compaction renumbers them away (`forget_shape_keyed_caches`), and a program's install
    /// replaces the cache sites they index (`reset_field_caches`).
    pub(in crate::vm) fn clear_fact_entries(&mut self) {
        self.owners.get_mut().clear();
        *self.tables.borrow_mut() = FieldFactTables::new();
        self.add_chains.clear();
    }

    /// Empties the per-site tables the cache sites written since the last retirement occupy, else every site, which
    /// starts the tracking (`cache_writes`). The one sparse reset, called by the retirement path only.
    pub(in crate::vm) fn reset_written(&mut self) {
        // The written sites are taken out while they reset, so the tables can be borrowed whole.
        match self.cache_writes.take() {
            Some(mut sites) => {
                for &site in &sites {
                    self.reset_site(site as usize);
                }
                sites.clear();
                self.cache_writes = Some(sites);
            }
            None => {
                self.reset_all();
                self.cache_writes = Some(Vec::new());
            }
        }
    }

    /// Empties the entry of `site` in every per-site table, to that table's empty entry.
    pub(super) fn reset_site(&mut self, site: usize) {
        each_field_site_table!(self, |table, empty| table.set(site, empty));
    }

    /// Empties every per-site table.
    pub(super) fn reset_all(&mut self) {
        each_field_site_table!(self, |table, _| table.reset());
    }

    /// Drops the entries and mapping of every per-site table.
    pub(super) fn clear_all(&mut self) {
        each_field_site_table!(self, |table, _| table.clear());
    }

    /// Replaces every per-site table with `len` empty entries.
    pub(super) fn replace_all(&mut self, len: usize) {
        each_field_site_table!(self, |table, _| *table =
            site_table::CacheSiteTable::with_empty(len));
    }

    /// Appends `additional` empty entries to every per-site table.
    pub(super) fn extend_all(&mut self, additional: usize) {
        each_field_site_table!(self, |table, _| table.extend_empty(additional));
    }

    /// Empties the entries of `range` in every per-site table.
    pub(super) fn empty_range_all(&mut self, range: std::ops::Range<usize>) {
        each_field_site_table!(self, |table, _| table.empty_range(range.clone()));
    }
}

/// Method call sites' entries. The tables are shared with the dependents of the facts their entries rest on
/// (`MethodSites::dependent_of`), which empty the entries when those facts retire.
#[quench_macros::test_visible]
#[derive(Default)]
pub struct MethodSites {
    pub(super) caches: Rc<std::cell::RefCell<method_cache::MethodCacheTable>>,
    pub(super) megamorphic: Rc<std::cell::RefCell<Vec<MethodCacheSet>>>,
    /// The live dependent of each fact key (`method_cache::MethodKey`), by key.
    pub(super) owners: std::cell::RefCell<FxHashMap<method_cache::MethodKey, Rc<super::cache_dependents::ClearOnRetire>>>,
    /// The sites that recorded an entry resting on each fact key, each once: a retire visits only these.
    pub(super) resting: Rc<std::cell::RefCell<FxHashMap<method_cache::MethodKey, Vec<usize>>>>,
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
    pub(super) unobserved_entered: bool,
    /// The programs the running job queues return to, innermost last (`Vm::run_job_queue`):
    /// an await's job leaves its function's program active for the queue's next jobs, so a
    /// collection keeps each of these, which the queue makes active again when it ends.
    pub(super) queue_programs: Vec<ProgramId>,
    /// Whether the innermost running job queue drains with no stopping condition
    /// (`Vm::run_job_queue`), so an await's job it runs may chain the queue's next ones in its
    /// lane run (`Vm::chain_next_job`).
    pub(super) queue_chains: bool,
    /// Whether the running job is an unobserved Promise job of a queue that chains
    /// (`Vm::run_promise_job`), until the await resumption it runs takes it
    /// (`Vm::resume_queued_await`).
    pub(super) chainable: bool,
    /// ECMAScript [[KeptAlive]] targets, held until the host ends a job turn.
    /// The roots `keep_alive` holds until the job ends, by the kept value's bits: one lookup per
    /// `new WeakRef`, where a scan of the list made N of them in one job cost O(N²).
    pub(super) kept_alive: rustc_hash::FxHashMap<u64, RootId>,
    pub(super) test262_agent: Test262AgentState,
    pub(super) shared_async_waiters: Vec<atomics::SharedAsyncWaiter>,
}

impl JobState {
    /// The state of a VM just made.
    pub(super) fn new() -> Self {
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
    pub(super) lowered_tier0: std::cell::RefCell<Vec<(usize, u32)>>,
    pub(super) cache_layouts: Vec<ProgramCacheLayout>,
    /// The cache-site ranges of reclaimed programs, by their site counts, which the next
    /// program with the same counts takes over (`append_cache_layout`): a loop of `eval` or
    /// `new Function` makes programs alike, and each had appended ranges that never shrink.
    pub(super) free_cache_layouts:
        FxHashMap<crate::bytecode::CacheSiteCounts, Vec<ProgramCacheLayout>>,
    /// Each program's context by its index (`program_context`), derived on its first use.
    pub(super) contexts: Vec<crate::vm::pinned::Pinned<ProgramContext>>,
    /// The context active before any program is, which `active_context` names until then.
    pub(super) idle_context: Box<ProgramContext>,
    /// The compiled chunk of each first-call stub, by its program and function, while both live.
    pub(super) first_chunks: first_call_chunk::FirstChunks,
    pub(super) streamed_stubs: first_call_chunk::StreamedStubs,
}

impl ProgramState {
    /// The state of a VM just made.
    pub(super) fn new() -> Self {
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
