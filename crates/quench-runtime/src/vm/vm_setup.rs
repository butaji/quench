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
        self.program_state.programs.clear_global_name_hints();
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
        self.core.specialized = program.specialized;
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
        self.core.realm.intrinsics = Default::default();
        // The snapshot contains heap values, shapes and atom ids from one realm.
        // A host may build a builtin before sealing the replacement realm.
        self.core.startup_intrinsics = Default::default();
        self.job_queue.shared_async_waiters.clear();
        // Reset reuses environment locators and collection counters. Retire raw
        // capture views at this boundary before either identity can appear again.
        self.field_state.capture_walks.clear();
        // SAFETY: initialization runs outside any native body, before reuse.
        unsafe {
            self.program_state.programs.retire_native_calls();
        }
        self.core.heap.reset();
        self.forget_learned_receivers();
        self.core.natives = Default::default();
        self.call_stack.frames.clear();
        self.call_stack.frame_pool.clear();
        self.core.realm.jobs.clear();
        self.core.realm.global_lexical_declarations.clear();
        self.core.realm.global_lexical_bindings.clear();
        self.core.realm.immutable_global_lexical_bindings.clear();
        self.call_stack.with_stack.clear();
        self.program_state.direct_eval = false;
        self.program_state.parameter_eval = false;
        self.program_state.eval_script_context = false;
        self.set_construct_target(None);
        self.core.realm.promise = Default::default();
    }

    /// Resets the shape table to its root and forgets the shape proofs and memos.
    fn reset_shapes_and_proofs(&mut self) {
        self.shape_state.shapes.truncate(1);
        self.shape_state.shape_constructors.clear();
        // The kept root forgets its transitions along with the index.
        self.shape_state.shapes[0].last_child.set(NO_LAST_CHILD);
        self.shape_state.shapes[0].facts = self.shape_state.shapes[0].facts.with_children(0);
        self.shape_state.transitions.clear();
        self.shape_state.shape_slot_memo.clear();
        self.shape_state.shape_attribute_memo.clear();
        self.shape_state.plain_copy_shapes.clear();
        self.shape_state.plain_assign_shapes.clear();
        self.shape_state.adopted_shapes.clear();
        self.shape_state.embedding_record_shapes.clear();
        self.shape_state.function_name_shapes.clear();
        self.shape_proofs.symbol_write_proofs.clear();
        self.shape_proofs.symbol_load_proofs.clear();
        self.shape_proofs.private_site_homes.clear();
        self.shape_proofs.array_iteration_shape = None;
        self.shape_proofs.collection_iteration_shape = None;
        self.shape_proofs.array_species_proof = None;
        self.shape_proofs.concat_spreadable_proof = None;
        self.object_tables.for_in.forget_snapshot();
        self.shape_proofs.species_slot_proof.set(None);
        self.shape_proofs.iterator_absence_proof.set(None);
        self.shape_proofs.then_absence_proof = None;
        self.shape_proofs.promise_species_proof.take();
        self.shape_proofs.promise_then_memo.take();
        self.core.heap.dependencies_mut().retire_all();
        self.object_tables.enumerable_keys.clear();
        self.object_tables.enumerable_key_lists.clear();
        self.object_tables.enumerable_key_value_lists.clear();
        self.core.heap.clear_string_atoms();
        self.string_state.concat_memo.clear();
    }

    /// Resets the atom tables to the program's atoms and interns the runtime's own.
    fn reset_atom_tables(&mut self, program: &Rc<ResidualProgram>) {
        // The sealed holders and their shapes belong to the discarded heap.
        self.core.startup_intrinsics = Default::default();
        self.atom_state.atom_text = program.atoms.clone();
        self.atom_state.atom_sequence = Rc::new(crate::bytecode::AtomSequence::new(
            self.atom_state.atom_text.clone(),
        ));
        self.atom_state.atoms.clear();
        self.field_state.json_parse_cache = Default::default();
        self.object_tables.json_plain = Default::default();
        self.atom_state.name_atom_memo.clear();
        self.atom_state.array_index_atoms.clear();
        self.atom_state.atom_classes.clear();
        self.atom_state.intrinsic_natives.clear();
        self.string_state.regexp_subjects.clear();
        self.string_state.regexp_matchers.clear();
        self.atom_state
            .atom_classes
            .resize_with(self.atom_state.atom_text.len(), Default::default);
        self.atom_state.dynamic_strings = None;
        self.intern_typeof_names();
        self.atom_state.symbol_registry.clear();
        self.atom_state.well_known_symbols.clear();
        self.clear_call_targets();
        self.lanes.lane_stack.clear_script_targets();
        let atom_text = self.atom_state.atom_text.clone();
        for (id, name) in atom_text.iter().enumerate() {
            self.index_atom(Self::atom_hash_str(name), id as Atom, name);
        }
        self.atom_state.runtime_atoms = self.intern_runtime_atoms();
    }

    /// Resets the call target, field and method caches for the program's sites.
    fn reset_call_and_field_caches(&mut self, program: &Rc<ResidualProgram>) {
        self.reset_field_caches(program);
        self.atom_state.length_atom = self.intern_atom("length");
        self.atom_state.prototype_atom = self.intern_atom("prototype");
        self.atom_state.to_fixed_atom = self.intern_atom("toFixed");
        self.atom_state.to_precision_atom = self.intern_atom("toPrecision");
        self.field_state.method_caches =
            method_cache::MethodCacheTable::with_empty(program.method_sites.capacity());
        self.field_state.megamorphic_methods.clear();
        self.field_state.method_cache_atoms.clear();
        self.field_state.method_cache_sites.clear();
        self.shape_state.object_shapes =
            site_table::CacheSiteTable::with_empty(program.object_sites.capacity());
        self.object_tables.descriptors.clear();
        self.object_tables.function_values.clear();
        self.object_tables.module_functions.clear();
        self.object_tables.wasm_exported_functions.clear();
        self.object_tables.private_homes.clear();
        // The heap reset discards every class closure, and so every private home.
        self.shape_proofs.private_classes.clear();
    }

    /// Resets the property-access caches of `program`'s sites and the inherited, accessor and add tables.
    fn reset_field_caches(&mut self, program: &Rc<ResidualProgram>) {
        self.field_state.field_caches =
            site_table::CacheSiteTable::with_empty(usize::from(program.cache_sites.capacity()));
        self.field_state.field_cache_writes = Some(Vec::new());
        program.prime_loop_decoding();
        self.core.heap.dependencies_mut().clear_inherited();
        self.field_state.inherited_field_indices =
            site_table::CacheSiteTable::with_empty(usize::from(program.cache_sites.capacity()));
        self.field_state.accessor_field_indices =
            site_table::CacheSiteTable::with_empty(usize::from(program.cache_sites.capacity()));
        self.field_state.accessor_fields.clear();
        self.field_state.field_add_indices =
            site_table::CacheSiteTable::with_empty(usize::from(program.cache_sites.capacity()));
        self.field_state.field_add_sets.clear();
        self.field_state.keyed_adds.clear();
        self.field_state.field_add_chains.clear();
        self.field_state.megamorphic_field_indices =
            site_table::CacheSiteTable::with_empty(usize::from(program.cache_sites.capacity()));
        self.field_state.megamorphic_fields.clear();
        self.field_state.field_stubs.clear();
        self.field_state.holder_hints.clear();
    }

    /// Installs the program's table and the first cache layout.
    fn reset_program_tables(&mut self, program: &Rc<ResidualProgram>) {
        self.program_state.programs.reset(program.clone());
        self.shape_proofs.instanceof_constructor_layouts = [None; INSTANCEOF_CONSTRUCTOR_LAYOUTS];
        self.shape_proofs.instanceof_inheriting_holders = [None; INSTANCEOF_CONSTRUCTOR_LAYOUTS];
        self.shape_proofs.instanceof_proofs =
            std::array::from_fn(|_| (Value::UNDEFINED, crate::heap::ProtoLink::NULL, None));
        self.shape_proofs.in_presences = [None; in_presence::IN_PRESENCES];
        self.shape_state.closure_shapes = [None; CLOSURE_SHAPE_SLOTS];
        self.shape_state.resolver_function_shape = None;
        self.shape_state.function_name_shapes.clear();
        self.shape_proofs.closure_templates.clear();
        self.shape_proofs.iterator_result_header = None;
        self.shape_proofs.reused_iterator_result = Value::UNDEFINED;
        self.shape_proofs.shared_entry_pair = Value::UNDEFINED;
        self.shape_proofs.spare_await_state = Value::UNDEFINED;
        self.shape_state.descriptor_shapes = [None; DESCRIPTOR_SHAPE_SLOTS];
        self.shape_state.descriptor_layout = None;
        self.string_state.regexp_object_header = None;
        self.string_state.regexp_last_index_layouts.clear();
        self.string_state.regexp_builtin_layouts.clear();
        self.string_state.regexp_symbol_layouts.clear();
        self.set_instanceof_has_instance_holder(Value::NULL);
        self.program_state.program_cache_layouts.clear();
        self.program_state.free_cache_layouts.clear();
        self.program_state.programs.bump_context_epoch();
        self.program_state
            .program_cache_layouts
            .push(ProgramCacheLayout {
                shared_uncached_field: ProgramCacheLayout::shared_uncached_field(
                    0,
                    program.cache_sites.capacity(),
                ),
                ..ProgramCacheLayout::default()
            });
        // The new table moved every pointer into the old one; the layouts now locate its sites.
        self.program_state.active_program = ProgramId::MAIN;
        self.field_caches_moved();
    }

    /// Installs the fresh realm: its global object, its program constants and its builtins.
    fn install_fresh_realm(
        &mut self,
        program: &Rc<ResidualProgram>,
        scope: builtins::RealmScope,
    ) -> Result<(), JsError> {
        self.prototypes.typed_array_proto = Value::NULL;
        self.prototypes.finalization_registry_proto = Value::NULL;
        self.prototypes.temporal_plain_date_proto = Value::NULL;
        self.prototypes.temporal_plain_time_proto = Value::NULL;
        self.prototypes.temporal_plain_month_day_proto = Value::NULL;
        self.prototypes.temporal_plain_year_month_proto = Value::NULL;
        self.core.random_state = fresh_random_seed();
        self.lanes.realm_native_proofs.forget();
        self.core.realm.globals = self.core.heap.alloc_object(Self::empty_object(Value::NULL));
        if self.core.main_realm.is_null() {
            self.core.main_realm = self.core.realm.globals;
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

    pub(super) fn materialize_constant(&mut self, constant: &Constant) -> Value {
        match constant {
            Constant::Number(v) => Value::number(*v),
            Constant::WasmBits64(bits) => self.encode_bits64(*bits),
            Constant::WasmV128(bits) => self.core.heap.alloc_v128(*bits),
            Constant::String(v) => self
                .typeof_constant(v)
                .unwrap_or_else(|| self.core.heap.alloc_string(JsString::from_shared_text(v))),
            Constant::StringUnits(v) => self.core.heap.alloc_string(JsString::from_units(v)),
            Constant::BigInt(v) => self.core.heap.alloc(Cell::bigint((**v).clone())),
            Constant::Boolean(true) => Value::TRUE,
            Constant::Boolean(false) => Value::FALSE,
            Constant::Null => Value::NULL,
            Constant::Undefined => Value::UNDEFINED,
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
        self.program_state.programs.set_constants(
            id,
            constants,
            program.constants.capacity() - program.constants.len(),
        );
        // The dropped views' record addresses name private-name sites' entries.
        self.shape_proofs.private_site_homes.clear();
        // Lane views carry constants, so call targets naming the old views are stale.
        self.lanes.lane_stack.clear_script_targets();
        if id == self.program_state.active_program {
            self.set_active_program(id);
        }
    }
}
