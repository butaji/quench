//! Setup of a VM for a program: global declarations, runtime atoms and program constants.

use super::*;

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

    /// Fails the instantiation when a global lexical name exists already or conflicts with a restricted property.
    fn check_global_lexical_conflicts(&mut self, program: &ResidualProgram) -> Result<(), JsError> {
        let Some(root) = program.functions.first() else {
            return Ok(());
        };
        for atom in root.global_lexical_atoms().iter().copied() {
            if self.realm.global_lexical_declarations.contains(&atom) {
                return self
                    .syntax_error_result(program, "global lexical declaration already exists")
                    .map(|_| ());
            }
            let key = PropertyKey::string(atom);
            if self.own_property(self.realm.globals, atom).is_some()
                && self
                    .property_attributes(self.realm.globals, key)
                    .is_some_and(|attributes| !attributes.configurable)
            {
                return self
                    .syntax_error_result(
                        program,
                        "global lexical declaration conflicts with restricted property",
                    )
                    .map(|_| ());
            }
        }
        Ok(())
    }

    /// Declares the script's or module's lexical names, and checks them against its var names.
    fn declare_global_lexical_names(&mut self, program: &ResidualProgram) -> Result<(), JsError> {
        let Some(root) = program.functions.first() else {
            return Ok(());
        };
        let declared = root
            .global_lexical_atoms()
            .iter()
            .fold(false, |declared, &atom| {
                self.realm.global_lexical_declarations.insert(atom) | declared
            });
        if declared {
            self.note_global_lexical_names();
        }
        self.realm.immutable_global_lexical_bindings.extend(
            root.global_immutable_atoms()
                .iter()
                .copied()
                .filter(|atom| root.global_lexical_atoms().contains(atom)),
        );
        if root
            .global_var_atoms()
            .iter()
            .any(|atom| self.realm.global_lexical_declarations.contains(atom))
        {
            return self
                .syntax_error_result(
                    program,
                    "global var declaration conflicts with lexical binding",
                )
                .map(|_| ());
        }
        // A script's lexical bindings exist from instantiation, in their temporal dead zone until the
        // declaration initializes them (`StoreGlobalLexical` with `initialize`). They are created once
        // the var conflict check passes, so a script refused for a conflicting name creates none.
        if program.kind == crate::bytecode::ProgramKind::Script {
            for atom in root.global_lexical_atoms().iter().copied() {
                self.bind_global_lexical(atom, Value::DELETED);
            }
        }
        Ok(())
    }

    /// Declares a global function whose name the global object lacks: a writable, enumerable data property.
    fn create_global_function(
        &mut self,
        program: &ResidualProgram,
        atom: Atom,
        key: PropertyKey,
    ) -> Result<(), JsError> {
        if self
            .object_data(self.realm.globals)
            .is_some_and(|object| !object.is_extensible())
        {
            return Err(self.type_error(program, "cannot declare global function".into()));
        }
        self.set_property(self.realm.globals, atom, Value::UNDEFINED)?;
        self.set_property_attributes(
            self.realm.globals,
            key,
            PropertyAttributes {
                writable: true,
                enumerable: true,
                configurable: false,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
        Ok(())
    }

    /// Declares the script's or module's global functions on the global object.
    fn declare_global_functions(&mut self, program: &ResidualProgram) -> Result<(), JsError> {
        let Some(root) = program.functions.first() else {
            return Ok(());
        };
        for atom in root.global_function_atoms().iter().copied() {
            let key = PropertyKey::string(atom);
            let Some(attributes) = self.property_attributes(self.realm.globals, key) else {
                self.create_global_function(program, atom, key)?;
                continue;
            };
            if attributes.configurable {
                self.set_property_attributes(
                    self.realm.globals,
                    key,
                    PropertyAttributes {
                        writable: true,
                        enumerable: true,
                        configurable: false,
                        accessor: false,
                        getter: None,
                        setter: None,
                    },
                );
            } else if !attributes.permits_global_function_declaration() {
                return Err(self.type_error(program, "cannot declare global function".into()));
            }
        }
        Ok(())
    }

    /// Declares the script's or module's global vars on the global object.
    fn declare_global_vars(&mut self, program: &ResidualProgram) -> Result<(), JsError> {
        let Some(root) = program.functions.first() else {
            return Ok(());
        };
        for atom in root.global_var_atoms().iter().copied() {
            if self.own_property(self.realm.globals, atom).is_some() {
                continue;
            }
            if self
                .object_data(self.realm.globals)
                .is_some_and(|object| !object.is_extensible())
            {
                return Err(self.type_error(program, "cannot declare global var".into()));
            }
            self.set_property_with_attributes(
                self.realm.globals,
                atom,
                Value::UNDEFINED,
                PropertyAttributes {
                    writable: true,
                    enumerable: true,
                    configurable: false,
                    accessor: false,
                    getter: None,
                    setter: None,
                },
            )?;
        }
        Ok(())
    }

    /// A global lexical name was declared: it may shadow a global property that a global name
    /// read's hint names (`dispatch_fast::name_row`), so every such hint is
    /// dropped (`LaneView::clear_name_hints`), and code holding one retires (`note_global_shadowing`).
    pub(super) fn note_global_lexical_names(&self) {
        self.programs.clear_global_name_hints();
        self.note_global_shadowing();
    }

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
        self.shared_async_waiters.clear();
        // Reset reuses environment locators and collection counters. Retire raw
        // capture views at this boundary before either identity can appear again.
        self.capture_walks.clear();
        #[cfg(feature = "profile-lane-exits")]
        eprintln!("capture-reset {:p}", self.capture_walks.as_ptr());
        // SAFETY: initialization runs outside any native body, before reuse.
        unsafe {
            self.programs.retire_native_calls();
        }
        self.heap.reset();
        self.forget_learned_receivers();
        self.natives = Default::default();
        self.frames.clear();
        self.frame_pool.clear();
        self.realm.jobs.clear();
        self.realm.global_lexical_declarations.clear();
        self.realm.global_lexical_bindings.clear();
        self.realm.immutable_global_lexical_bindings.clear();
        self.with_stack.clear();
        self.direct_eval = false;
        self.parameter_eval = false;
        self.eval_script_context = false;
        self.set_construct_target(None);
        self.realm.promise = Default::default();
    }

    /// Resets the shape table to its root and forgets the shape proofs and memos.
    fn reset_shapes_and_proofs(&mut self) {
        self.shapes.truncate(1);
        self.shape_constructors.clear();
        // The kept root forgets its transitions along with the index.
        self.shapes[0].last_child.set(NO_LAST_CHILD);
        self.shapes[0].facts = self.shapes[0].facts.with_children(0);
        self.transitions.clear();
        self.shape_slot_memo.clear();
        self.shape_attribute_memo.clear();
        self.plain_copy_shapes.clear();
        self.plain_assign_shapes.clear();
        self.adopted_shapes.clear();
        self.embedding_record_shapes.clear();
        self.function_name_shapes.clear();
        self.symbol_write_proofs.clear();
        self.symbol_load_proofs.clear();
        self.private_site_homes.clear();
        self.array_iteration_shape = None;
        self.collection_iteration_shape = None;
        self.array_species_proof = None;
        self.concat_spreadable_proof = None;
        self.for_in.forget_snapshot();
        self.species_slot_proof.set(None);
        self.iterator_absence_proof.set(None);
        self.then_absence_proof = None;
        self.promise_species_proof.take();
        self.promise_then_memo.take();
        self.heap.dependencies_mut().retire_all();
        self.enumerable_keys.clear();
        self.enumerable_key_lists.clear();
        self.enumerable_key_value_lists.clear();
        self.heap.clear_string_atoms();
        self.concat_memo.clear();
    }

    /// Resets the atom tables to the program's atoms and interns the runtime's own.
    fn reset_atom_tables(&mut self, program: &Rc<ResidualProgram>) {
        // The sealed holders and their shapes belong to the discarded heap.
        self.startup_intrinsics = Default::default();
        self.atom_text = program.atoms.clone();
        self.atom_sequence = Rc::new(crate::bytecode::AtomSequence::new(self.atom_text.clone()));
        self.atoms.clear();
        self.json_parse_cache = Default::default();
        self.json_plain = Default::default();
        self.name_atom_memo.clear();
        self.array_index_atoms.clear();
        self.atom_classes.clear();
        self.intrinsic_natives.clear();
        self.regexp_subjects.clear();
        self.regexp_matchers.clear();
        self.atom_classes
            .resize_with(self.atom_text.len(), Default::default);
        self.dynamic_strings = None;
        self.intern_typeof_names();
        self.symbol_registry.clear();
        self.well_known_symbols.clear();
        self.clear_call_targets();
        self.lane_stack.clear_script_targets();
        let atom_text = self.atom_text.clone();
        for (id, name) in atom_text.iter().enumerate() {
            self.index_atom(Self::atom_hash_str(name), id as Atom, name);
        }
        self.runtime_atoms = self.intern_runtime_atoms();
    }

    /// Resets the call target, field and method caches for the program's sites.
    fn reset_call_and_field_caches(&mut self, program: &Rc<ResidualProgram>) {
        self.reset_field_caches(program);
        self.length_atom = self.intern_atom("length");
        self.prototype_atom = self.intern_atom("prototype");
        self.to_fixed_atom = self.intern_atom("toFixed");
        self.to_precision_atom = self.intern_atom("toPrecision");
        self.method_caches =
            method_cache::MethodCacheTable::with_empty(program.method_sites.capacity());
        self.megamorphic_methods.clear();
        self.method_cache_atoms.clear();
        self.method_cache_sites.clear();
        self.object_shapes =
            site_table::CacheSiteTable::with_empty(program.object_sites.capacity());
        self.descriptors.clear();
        self.function_values.clear();
        self.module_functions.clear();
        self.wasm_exported_functions.clear();
        self.private_homes.clear();
        // The heap reset discards every class closure, and so every private home.
        self.private_classes.clear();
    }

    /// Resets the property-access caches of `program`'s sites and the inherited, accessor and add tables.
    fn reset_field_caches(&mut self, program: &Rc<ResidualProgram>) {
        self.field_caches =
            site_table::CacheSiteTable::with_empty(usize::from(program.cache_sites.capacity()));
        self.field_cache_writes = Some(Vec::new());
        program.prime_loop_decoding();
        self.heap.dependencies_mut().clear_inherited();
        self.inherited_field_indices =
            site_table::CacheSiteTable::with_empty(usize::from(program.cache_sites.capacity()));
        self.accessor_field_indices =
            site_table::CacheSiteTable::with_empty(usize::from(program.cache_sites.capacity()));
        self.accessor_fields.clear();
        self.field_add_indices =
            site_table::CacheSiteTable::with_empty(usize::from(program.cache_sites.capacity()));
        self.field_add_sets.clear();
        self.keyed_adds.clear();
        self.field_add_chains.clear();
        self.megamorphic_field_indices =
            site_table::CacheSiteTable::with_empty(usize::from(program.cache_sites.capacity()));
        self.megamorphic_fields.clear();
        self.field_stubs.clear();
        self.holder_hints.clear();
    }

    /// Installs the program's table and the first cache layout.
    fn reset_program_tables(&mut self, program: &Rc<ResidualProgram>) {
        self.programs.reset(program.clone());
        self.instanceof_constructor_layouts = [None; INSTANCEOF_CONSTRUCTOR_LAYOUTS];
        self.instanceof_inheriting_holders = [None; INSTANCEOF_CONSTRUCTOR_LAYOUTS];
        self.instanceof_proofs =
            std::array::from_fn(|_| (Value::UNDEFINED, crate::heap::ProtoLink::NULL, None));
        self.in_presences = [None; in_presence::IN_PRESENCES];
        self.closure_shapes = [None; CLOSURE_SHAPE_SLOTS];
        self.resolver_function_shape = None;
        self.function_name_shapes.clear();
        self.closure_templates.clear();
        self.iterator_result_header = None;
        self.reused_iterator_result = Value::UNDEFINED;
        self.shared_entry_pair = Value::UNDEFINED;
        self.spare_await_state = Value::UNDEFINED;
        self.descriptor_shapes = [None; DESCRIPTOR_SHAPE_SLOTS];
        self.descriptor_layout = None;
        self.regexp_object_header = None;
        self.regexp_last_index_layouts.clear();
        self.regexp_builtin_layouts.clear();
        self.regexp_symbol_layouts.clear();
        self.set_instanceof_has_instance_holder(Value::NULL);
        self.program_cache_layouts.clear();
        self.free_cache_layouts.clear();
        self.programs.bump_context_epoch();
        self.program_cache_layouts.push(ProgramCacheLayout {
            shared_uncached_field: ProgramCacheLayout::shared_uncached_field(
                0,
                program.cache_sites.capacity(),
            ),
            ..ProgramCacheLayout::default()
        });
        // The new table moved every pointer into the old one; the layouts now locate its sites.
        self.active_program = ProgramId::MAIN;
        self.field_caches_moved();
    }

    /// Installs the fresh realm: its global object, its program constants and its builtins.
    fn install_fresh_realm(
        &mut self,
        program: &Rc<ResidualProgram>,
        scope: builtins::RealmScope,
    ) -> Result<(), JsError> {
        self.typed_array_proto = Value::NULL;
        self.finalization_registry_proto = Value::NULL;
        self.temporal_plain_date_proto = Value::NULL;
        self.temporal_plain_time_proto = Value::NULL;
        self.temporal_plain_month_day_proto = Value::NULL;
        self.temporal_plain_year_month_proto = Value::NULL;
        self.random_state = fresh_random_seed();
        self.realm_native_proofs.forget();
        self.realm.globals = self.heap.alloc_object(Self::empty_object(Value::NULL));
        if self.main_realm.is_null() {
            self.main_realm = self.realm.globals;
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
            proxy_traps: proxy::PROXY_TRAP_NAMES.map(|name| self.intern_atom(name)),
        }
    }

    pub(super) fn materialize_constant(&mut self, constant: &Constant) -> Value {
        match constant {
            Constant::Number(v) => Value::number(*v),
            Constant::WasmBits64(bits) => self.encode_bits64(*bits),
            Constant::WasmV128(bits) => self.heap.alloc_v128(*bits),
            Constant::String(v) => self
                .typeof_constant(v)
                .unwrap_or_else(|| self.heap.alloc_string(JsString::from_shared_text(v))),
            Constant::StringUnits(v) => self.heap.alloc_string(JsString::from_units(v)),
            Constant::BigInt(v) => self.heap.alloc(Cell::bigint((**v).clone())),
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
        self.programs.set_constants(
            id,
            constants,
            program.constants.capacity() - program.constants.len(),
        );
        // The dropped views' record addresses name private-name sites' entries.
        self.private_site_homes.clear();
        // Lane views carry constants, so call targets naming the old views are stale.
        self.lane_stack.clear_script_targets();
        if id == self.active_program {
            self.set_active_program(id);
        }
    }
}
