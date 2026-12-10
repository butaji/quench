//! Setup of a VM for a program: global declarations, runtime atoms and program constants.

use super::*;

#[path = "vm_setup/global_declarations.rs"]
mod global_declarations;

impl Vm {
    pub(super) fn instantiate_global_declarations(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        if program.is_module() {
            return Ok(());
        }
        if program.functions.first().is_none() {
            return Ok(());
        }
        self.check_global_lexical_conflicts(program)?;
        self.declare_global_lexical_names(program)?;
        self.declare_global_functions(program)?;
        self.declare_global_vars(program)?;
        self.map_global_lexical_slots(program);
        Ok(())
    }

    /// A global lexical name was declared: it may shadow a global property that a global name
    /// read's hint names (`dispatch_fast::name_row`), so every such hint is
    /// dropped (`LaneView::clear_name_hints`), and code holding one retires (`note_global_shadowing`).
    pub(super) fn note_global_lexical_names(&self) {
        self.programs.clear_global_name_hints();
        self.note_global_shadowing();
    }

    #[quench_macros::test_visible]
    pub(super) fn initialize(&mut self, program: &ResidualProgram) -> Result<(), JsError> {
        self.initialize_shared(&Rc::new(program.clone()), builtins::RealmScope::Complete)
    }

    pub fn initialize_shared(
        &mut self,
        program: &Rc<ResidualProgram>,
        scope: builtins::RealmScope,
    ) -> Result<(), JsError> {
        self.specialized = program.specialized;
        // Every intrinsic names a value of the heap the reset discards; a new realm can reuse
        // a discarded realm's identity, which must not find the old one's intrinsics.
        self.reset_realm_intrinsics();
        self.reset_shapes_and_proofs();
        self.reset_atom_tables(program);
        self.reset_call_and_field_caches(program);
        self.reset_program_tables(program);
        self.install_fresh_realm(program, scope)
    }
    /// Resets the realm's intrinsics and its prototype-free state for the new program.
    fn reset_realm_intrinsics(&mut self) {
        self.realm.intrinsics = Default::default();
        // The snapshot contains heap values, shapes and atom ids from one realm.
        // A host may build a builtin before sealing the replacement realm.
        self.startup_intrinsics = Default::default();
        self.job.shared_async_waiters.clear();
        // Reset reuses environment locators and collection counters. Retire raw
        // capture views at this boundary before either identity can appear again.
        self.call.capture_walks.clear();
        // SAFETY: initialization runs outside any native body, before reuse.
        unsafe {
            self.programs.retire_native_calls();
        }
        self.heap.reset();
        self.forget_learned_receivers();
        self.native.table = Default::default();
        self.frames.clear();
        self.reuse.frames.clear();
        self.realm.jobs.clear();
        self.realm.global_lexical_declarations.clear();
        self.realm.global_lexical_bindings.clear();
        self.realm.immutable_global_lexical_bindings.clear();
        self.with_stack.clear();
        self.eval.direct = false;
        self.eval.parameter = false;
        self.eval.script_context = false;
        self.set_construct_target(None);
        self.realm.promise = Default::default();
        self.atom.meta_hooks.index_mutated = false;
        self.atom.meta_hooks.last_deleted_named = None;
        self.call.coroutines.clear();
        self.call.extra_returns.clear();
        self.call.last_return_count = 1;
        self.call.return_gen = 0;
    }

    /// Resets the shape table to its root and forgets the shape proofs and memos.
    fn reset_shapes_and_proofs(&mut self) {
        self.shapes.truncate(1);
        self.shape.constructors.clear();
        // The kept root forgets its transitions along with the index.
        self.shapes[0].last_child.set(NO_LAST_CHILD);
        self.shapes[0].facts = self.shapes[0].facts.with_children(0);
        self.shape.transitions.clear();
        self.shape.slot_memo.clear();
        self.shape.attribute_memo.clear();
        self.shape.plain_copy.clear();
        self.shape.plain_assign.clear();
        self.shape.adopted.clear();
        self.shape.embedding_record.clear();
        self.shape.function_name.clear();
        self.proof.symbol_write.clear();
        self.proof.symbol_load.clear();
        self.private.site_homes.clear();
        self.shape.array_iteration = None;
        self.shape.collection_iteration = None;
        self.proof.array_species = None;
        self.proof.concat_spreadable = None;
        self.shape.for_in.forget_snapshot();
        self.proof.species_slot.set(None);
        self.proof.iterator_absence.set(None);
        self.proof.then_absence = None;
        self.proof.promise_species.take();
        self.shape.promise_then_memo.take();
        self.heap.dependencies_mut().retire_all();
        self.shape.enumerable_keys.clear();
        self.shape.enumerable_key_lists.clear();
        self.shape.enumerable_key_value_lists.clear();
        self.heap.clear_string_atoms();
        self.atom.concat_memo.clear();
    }

    /// Resets the atom tables to the program's atoms and interns the runtime's own.
    fn reset_atom_tables(&mut self, program: &Rc<ResidualProgram>) {
        // The sealed holders and their shapes belong to the discarded heap.
        self.startup_intrinsics = Default::default();
        self.atom.text = program.atoms.clone();
        self.atom.sequence = Rc::new(crate::bytecode::AtomSequence::new(self.atom.text.clone()));
        self.atoms.clear();
        self.shape.json_parse_cache = Default::default();
        self.shape.json_plain = Default::default();
        self.atom.name_memo.clear();
        self.atom.array_index.clear();
        self.atom.classes.clear();
        self.native.intrinsics.clear();
        self.regexp.subjects.clear();
        self.regexp.matchers.clear();
        self.atom
            .classes
            .resize_with(self.atom.text.len(), Default::default);
        self.atom.dynamic_strings = None;
        self.intern_typeof_names();
        self.atom.symbol_registry.clear();
        self.well_known_symbols.clear();
        self.atom.meta_hooks.atoms = None;
        self.clear_call_targets();
        self.lane_stack.clear_script_targets();
        let atom_text = self.atom.text.clone();
        for (id, name) in atom_text.iter().enumerate() {
            self.index_atom(Self::atom_hash_str(name), id as Atom, name);
        }
        self.atom.runtime = self.intern_runtime_atoms();
    }

    /// Resets the call target, field and method caches for the program's sites.
    fn reset_call_and_field_caches(&mut self, program: &Rc<ResidualProgram>) {
        self.reset_field_caches(program);
        self.atom.length = self.intern_atom("length");
        self.atom.prototype = self.intern_atom("prototype");
        self.atom.to_fixed = self.intern_atom("toFixed");
        self.atom.to_precision = self.intern_atom("toPrecision");
        self.method.caches =
            method_cache::MethodCacheTable::with_empty(program.method_sites.capacity());
        self.method.megamorphic.clear();
        self.method.cache_atoms.clear();
        self.method.cache_sites.clear();
        self.shape.object = site_table::CacheSiteTable::with_empty(program.object_sites.capacity());
        self.descriptors.clear();
        self.call.function_values.clear();
        self.module.functions.clear();
        self.module.wasm_exported_functions.clear();
        self.private.homes.clear();
        // The heap reset discards every class closure, and so every private home.
        self.private.classes.clear();
    }

    /// Resets the property-access caches of `program`'s sites and the inherited, accessor and add tables.
    fn reset_field_caches(&mut self, program: &Rc<ResidualProgram>) {
        self.field.caches =
            site_table::CacheSiteTable::with_empty(usize::from(program.cache_sites.capacity()));
        self.field.cache_writes = Some(Vec::new());
        program.prime_loop_decoding();
        self.heap.dependencies_mut().clear_inherited();
        self.field.inherited_indices =
            site_table::CacheSiteTable::with_empty(usize::from(program.cache_sites.capacity()));
        self.field.accessor_indices =
            site_table::CacheSiteTable::with_empty(usize::from(program.cache_sites.capacity()));
        self.field.accessors.clear();
        self.field.add_indices =
            site_table::CacheSiteTable::with_empty(usize::from(program.cache_sites.capacity()));
        self.field.add_sets.clear();
        self.field.keyed_adds.clear();
        self.field.add_chains.clear();
        self.field.megamorphic_indices =
            site_table::CacheSiteTable::with_empty(usize::from(program.cache_sites.capacity()));
        self.field.megamorphic.clear();
        self.field.stubs.clear();
        self.field.holder_hints.clear();
    }

    /// Installs the program's table and the first cache layout.
    fn reset_program_tables(&mut self, program: &Rc<ResidualProgram>) {
        self.programs.reset(program.clone());
        self.proof.instanceof_constructor_layouts = [None; INSTANCEOF_CONSTRUCTOR_LAYOUTS];
        self.proof.instanceof_inheriting_holders = [None; INSTANCEOF_CONSTRUCTOR_LAYOUTS];
        self.proof.instanceof =
            std::array::from_fn(|_| (Value::UNDEFINED, crate::heap::ProtoLink::NULL, None));
        self.proof.in_presences = [None; in_presence::IN_PRESENCES];
        self.shape.closure = [None; CLOSURE_SHAPE_SLOTS];
        self.shape.resolver_function = None;
        self.shape.function_name.clear();
        self.call.closure_templates.clear();
        self.shape.iterator_result_header = None;
        self.reuse.iterator_result = Value::UNDEFINED;
        self.reuse.entry_pair = Value::UNDEFINED;
        self.reuse.await_state = Value::UNDEFINED;
        self.shape.descriptor = [None; DESCRIPTOR_SHAPE_SLOTS];
        self.shape.descriptor_layout = None;
        self.regexp.object_header = None;
        self.regexp.last_index_layouts.clear();
        self.regexp.builtin_layouts.clear();
        self.regexp.symbol_layouts.clear();
        self.set_instanceof_has_instance_holder(Value::NULL);
        self.program.cache_layouts.clear();
        self.program.free_cache_layouts.clear();
        self.programs.bump_context_epoch();
        self.program.cache_layouts.push(ProgramCacheLayout {
            shared_uncached_field: ProgramCacheLayout::shared_uncached_field(
                0,
                program.cache_sites.capacity(),
            ),
            ..ProgramCacheLayout::default()
        });
        // The new table moved every pointer into the old one; the layouts now locate its sites.
        self.active.program = ProgramId::MAIN;
        self.field_caches_moved();
    }

    /// Installs the fresh realm: its global object, its program constants and its builtins.
    fn install_fresh_realm(
        &mut self,
        program: &Rc<ResidualProgram>,
        scope: builtins::RealmScope,
    ) -> Result<(), JsError> {
        self.proto.typed_array = Value::NULL;
        self.proto.finalization_registry = Value::NULL;
        self.proto.temporal_plain_date = Value::NULL;
        self.proto.temporal_plain_time = Value::NULL;
        self.proto.temporal_plain_month_day = Value::NULL;
        self.proto.temporal_plain_year_month = Value::NULL;
        self.native.random_state = fresh_random_seed();
        self.proof.realm_native.forget();
        self.realm.globals = self.heap.alloc_object(Self::empty_object(Value::NULL));
        if self.proto.main_realm.is_null() {
            self.proto.main_realm = self.realm.globals;
        }
        #[cfg(feature = "profile-memory")]
        self.report_memory_if_enabled("vm_shell");
        self.materialize_program_constants(ProgramId::MAIN, program);
        #[cfg(feature = "profile-memory")]
        self.report_memory_if_enabled("program_constants");
        self.install_builtins(program, scope)?;
        #[cfg(feature = "profile-memory")]
        self.report_memory_if_enabled("runtime_builtins");
        self.initialize_host()?;
        #[cfg(feature = "profile-memory")]
        self.report_memory_if_enabled("host_bootstrap");
        Ok(())
    }

    /// The atoms the runtime reads by name, interned in the reset realm.
    pub(super) fn intern_runtime_atoms(&mut self) -> RuntimeAtoms {
        let lexical_this = self.intern_atom(LEXICAL_THIS_BINDING);
        let new_target = self.intern_atom(NEW_TARGET_BINDING);
        let regexp_flag_accessors =
            std::array::from_fn(|index| self.intern_atom(regexp::REGEXP_FLAG_ACCESSORS[index].0));
        RuntimeAtoms {
            lexical_this,
            new_target,
            regexp_exec: self.intern_atom("exec"),
            regexp_flags: self.intern_atom("flags"),
            last_index: self.intern_atom("lastIndex"),
            regexp_flag_accessors,
            then: self.intern_atom("then"),
            constructor: self.intern_atom("constructor"),
            value_of: self.intern_atom("valueOf"),
            to_string: self.intern_atom("toString"),
            next: self.intern_atom("next"),
            name: self.intern_atom("name"),
            empty: self.intern_atom(""),
            value: self.intern_atom("value"),
            done: self.intern_atom("done"),
            iterator_return: self.intern_atom("return"),
            writable: self.intern_atom("writable"),
            enumerable: self.intern_atom("enumerable"),
            configurable: self.intern_atom("configurable"),
            get: self.intern_atom("get"),
            set: self.intern_atom("set"),
            bound_target: self.intern_atom(BOUND_TARGET_KEY),
            bound_this: self.intern_atom(BOUND_THIS_KEY),
            bound_args: self.intern_atom(BOUND_ARGS_KEY),
            copy_within: self.intern_atom("copyWithin"),
            proxy_traps: proxy::PROXY_TRAP_NAMES.map(|name| self.intern_atom(name)),
        }
    }

    pub(in crate::vm) fn scalar_constant_value(&mut self, constant: &Constant) -> Option<Value> {
        Some(match constant {
            Constant::Number(v) => Value::number(*v),
            Constant::ExactInt64(v) => self.exact_int64(*v),
            Constant::Float64(v) => Value::from_float_bits64(v.to_bits()),
            Constant::Boolean(b) => Value::boolean(*b),
            Constant::Null => Value::NULL,
            Constant::Undefined => Value::UNDEFINED,
            _ => return None,
        })
    }

    pub(super) fn materialize_constant(&mut self, constant: &Constant) -> Value {
        if let Some(value) = self.scalar_constant_value(constant) {
            return value;
        }
        match constant {
            Constant::WasmBits64(bits) => self.encode_bits64(*bits),
            Constant::WasmV128(bits) => self.heap.alloc_v128(*bits),
            Constant::String(v) => self
                .typeof_constant(v)
                .unwrap_or_else(|| self.heap.alloc_string(JsString::from_shared_text(v))),
            Constant::StringUnits(v) => self.heap.alloc_string(JsString::from_units(v)),
            Constant::BigInt(v) => self.heap.alloc(Cell::bigint((**v).clone())),
            _ => unreachable!("scalar constants handled above"),
        }
    }

    pub(super) fn materialize_program_constants(
        &mut self,
        id: ProgramId,
        program: &ResidualProgram,
    ) {
        let mut constants = Vec::with_capacity(program.constants.len());
        // Equal string constants share one cell, as engines intern literals: a string is an
        // immutable primitive, so which cell holds it is unobservable, and `===` between
        // literals from different sites then decides by identity before comparing text.
        let mut strings: FxHashMap<StringConstantKey<'_>, Value> = FxHashMap::default();
        for constant in &program.constants {
            let key = match constant {
                Constant::String(text) => StringConstantKey::Text(text),
                Constant::StringUnits(units) => StringConstantKey::Units(units),
                _ => {
                    constants.push(self.materialize_constant(constant));
                    continue;
                }
            };
            let value = match strings.entry(key) {
                std::collections::hash_map::Entry::Occupied(shared) => *shared.get(),
                std::collections::hash_map::Entry::Vacant(slot) => {
                    *slot.insert(self.materialize_constant(constant))
                }
            };
            constants.push(value);
        }
        self.programs.set_constants(
            id,
            constants,
            program.constants.capacity() - program.constants.len(),
        );
        // The dropped views' record addresses name private-name sites' entries.
        self.private.site_homes.clear();
        // Lane views carry constants, so call targets naming the old views are stale.
        self.lane_stack.clear_script_targets();
        if id == self.active.program {
            self.set_active_program(id);
        }
    }
}
