//! Setup of a VM for a program: global declarations, runtime atoms and program constants.

use super::*;
use crate::vm::static_atoms::atom;

mod global_declarations;

impl Vm {
    pub(super) fn instantiate_global_declarations(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        if program.is_module() {
            return Ok(());
        }
        if program.functions.is_empty() {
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
        self.initialize_shared(&program.into(), builtins::RealmScope::Complete)
    }

    pub fn initialize_shared(
        &mut self,
        program: &Rc<ResidualProgram>,
        scope: builtins::RealmScope,
    ) -> Result<(), JsError> {
        // Every intrinsic names a value of the heap the reset discards; a new realm can reuse
        // a discarded realm's identity, which must not find the old one's intrinsics.
        self.reset_realm_intrinsics();
        self.reset_shapes_and_proofs();
        self.discard_atom_tables();
        self.discard_call_and_field_caches();
        self.discard_program_tables();
        self.install_program(program, scope)
    }

    /// Construction and replacement both supply an empty realm with permanent string roots.
    fn install_program(
        &mut self,
        program: &Rc<ResidualProgram>,
        scope: builtins::RealmScope,
    ) -> Result<(), JsError> {
        self.install_program_with_projection(program, scope, None)
    }

    fn install_program_with_projection(
        &mut self,
        program: &Rc<ResidualProgram>,
        scope: builtins::RealmScope,
        projection: Option<ScalarRealmProof>,
    ) -> Result<(), JsError> {
        self.specialized = program.specialized;
        self.reset_atom_index(&program.atoms, crate::bytecode::AtomSequence::FIRST_CHUNK);
        self.atom.runtime = Self::runtime_atoms();
        self.install_sites(program);
        self.programs.insert_main(program.clone());
        self.install_main_layout(program);
        self.install_fresh_realm(program, scope, projection)
    }
    /// A reset or restored heap can assign old object indices to unrelated values.
    pub(super) fn forget_heap_slots(&mut self) {
        self.call.constructed_shapes.clear();
        self.region_records = Default::default();
        // Program and function indices can also be reused by the new realm.
        self.placements.clear();
        self.unpublished_placements.get_mut().clear();
        self.forget_learned_receivers();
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
        self.discard_global_lexical_state();
        self.heap.reset();
        self.forget_heap_slots();
        self.native.table = Default::default();
        self.frames.clear();
        self.reuse.frames.clear();
        self.realm.jobs.clear();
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
        self.shape.embedding_record.clear();
        self.shape.function_name.clear();
        self.proof.symbol_write.clear();
        self.proof.symbol_load.clear();
        self.private.site_homes.clear();
        self.shape.array_iteration = None;
        self.shape.collection_iteration = None;
        self.shape.iteration_fuses = Default::default();
        self.proof.array_species.take();
        self.proof.concat_spreadable.take();
        self.shape.for_in.forget_snapshot();
        *self.proof.species_slot.get_mut() = None;
        self.proof.iterator_absence.take();
        self.proof.then_absence = None;
        self.proof.promise_species.take();
        self.shape.promise_then_memo.take();
        self.heap.dependencies_mut().retire_all();
        self.shape.enumerable_keys.clear();
        self.shape.enumerable_key_table.clear();
        self.atom.concat_memo.clear();
    }

    fn discard_atom_tables(&mut self) {
        self.shape.json_parse_cache = Default::default();
        self.shape.json_plain = Default::default();
        self.regexp.subjects.clear();
        self.regexp.matchers.clear();
        self.atom.typeof_names = AtomState::allocate_typeof_names(&mut self.heap);
        self.atom.symbol_registry.clear();
        self.well_known_symbols.clear();
        self.atom.meta_hooks.atoms = None;
        self.clear_call_targets();
        self.lane_stack.clear_script_targets();
    }

    fn install_sites(&mut self, program: &Rc<ResidualProgram>) {
        self.field
            .replace_all(usize::from(program.cache_sites.capacity()));
        self.field.cache_writes = Some(Vec::new());
        self.atom.length = const { atom("length") };
        self.atom.prototype = const { atom("prototype") };
        self.atom.to_fixed = const { atom("toFixed") };
        self.atom.to_precision = const { atom("toPrecision") };
        *self.method.caches.borrow_mut() =
            method_cache::MethodCacheTable::with_empty(program.method_sites.capacity());
        self.shape.object = site_table::CacheSiteTable::with_empty(program.object_sites.capacity());
    }

    fn discard_call_and_field_caches(&mut self) {
        self.field.clear_fact_entries();
        self.field.megamorphic.clear();
        self.specializations().borrow_mut().flush_field_stubs();
        self.field.holder_hints.clear();
        self.method.megamorphic.borrow_mut().clear();
        self.method.facts.clear();
        self.descriptors.clear();
        self.call.function_values.clear();
        self.module.functions.clear();
        self.module.wasm_exported_functions.clear();
        self.private.homes.clear();
        // The heap reset discards every class closure, and so every private home.
        self.private.classes.clear();
    }

    fn discard_program_tables(&mut self) {
        self.programs.discard_programs();
        self.proof.instanceof_constructor_layouts.clear();
        self.proof.instanceof_inheriting_holders.clear();
        self.proof.instanceof_own_holders.clear();
        self.proof.instanceof.clear();
        self.proof.in_presences.clear();
        self.shape.closure = Default::default();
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
    }

    fn install_main_layout(&mut self, program: &ResidualProgram) {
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
        projection: Option<ScalarRealmProof>,
    ) -> Result<(), JsError> {
        self.proto.weak_set = Value::NULL;
        self.proto.weak_ref = Value::NULL;
        self.proto.typed_array = Value::NULL;
        self.proto.finalization_registry = Value::NULL;
        self.proto.temporal_plain_date = Value::NULL;
        self.proto.temporal_plain_time = Value::NULL;
        self.proto.temporal_plain_month_day = Value::NULL;
        self.proto.temporal_plain_year_month = Value::NULL;
        self.native.reset_random_state();
        self.proof.realm_native.forget();
        let globals = self.allocate_globals(scope);
        if self.proto.main_realm.is_null() {
            self.proto.main_realm = self.realm.globals;
        }
        self.materialize_program_constants(ProgramId::MAIN, program);
        let start = self.heap.begin_builtins();
        if projection.is_some() && scope != builtins::RealmScope::Bare {
            self.install_scalar_realm(program)?;
        } else {
            self.install_builtins(program, scope)?;
        }
        self.heap.finish_builtins(start);
        crate::host::phase_end(crate::host::PhaseEnd::RealmBuilt);
        match projection {
            Some(projection) if scope == builtins::RealmScope::Bare => {
                self.initialize_host(globals, Some(projection.initialize))?;
            }
            Some(projection) => {
                let mut context = crate::NativeContext::new(self);
                (projection.initialize)(&mut context)
                    .map_err(|error| context.finish_error(error))?;
            }
            None => self.initialize_host(globals, None)?,
        }
        Ok(())
    }

    /// The atoms the runtime reads by name: static atoms, so each is a constant id.
    fn runtime_atoms() -> RuntimeAtoms {
        RuntimeAtoms {
            lexical_this: const { atom(LEXICAL_THIS_BINDING) },
            new_target: const { atom(NEW_TARGET_BINDING) },
            regexp_exec: const { atom("exec") },
            regexp_flags: const { atom("flags") },
            last_index: const { atom("lastIndex") },
            regexp_flag_accessors: None,
            then: const { atom("then") },
            constructor: const { atom("constructor") },
            value_of: const { atom("valueOf") },
            to_string: const { atom("toString") },
            next: const { atom("next") },
            name: const { atom("name") },
            empty: const { atom("") },
            value: const { atom("value") },
            done: const { atom("done") },
            iterator_return: const { atom("return") },
            writable: const { atom("writable") },
            enumerable: const { atom("enumerable") },
            configurable: const { atom("configurable") },
            get: const { atom("get") },
            set: const { atom("set") },
            copy_within: const { atom("copyWithin") },
            proxy_traps: [None; proxy::PROXY_TRAP_COUNT],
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

impl<'a> crate::api::FirstRealm<'a> {
    /// Consume the exclusive first entry before host code can observe or modify the VM.
    pub(crate) fn install(
        self,
        program: &Rc<ResidualProgram>,
        scope: builtins::RealmScope,
    ) -> Result<&'a mut Vm, JsError> {
        self.install_with_projection(program, scope, None)
    }

    pub(crate) fn install_with_projection(
        self,
        program: &Rc<ResidualProgram>,
        scope: builtins::RealmScope,
        candidate: Option<crate::entry_runtime::ScalarEntryInitializer>,
    ) -> Result<&'a mut Vm, JsError> {
        let projection = candidate
            .filter(|_| crate::staged::scalar_realm::prove(program))
            .map(|initialize| ScalarRealmProof { initialize });
        self.install_checked(program, scope, projection)
    }

    pub(crate) fn install_bare_with_projection(
        self,
        program: &Rc<ResidualProgram>,
        alias: &'static str,
        initialize: crate::entry_runtime::ScalarEntryInitializer,
    ) -> Result<&'a mut Vm, JsError> {
        let projection = crate::staged::scalar_realm::prove_bare(program, &*self.vm().host, alias)
            .then_some(ScalarRealmProof { initialize });
        self.install_checked(program, builtins::RealmScope::Bare, projection)
    }

    fn install_checked(
        self,
        program: &Rc<ResidualProgram>,
        scope: builtins::RealmScope,
        projection: Option<ScalarRealmProof>,
    ) -> Result<&'a mut Vm, JsError> {
        let vm = self.into_vm();
        vm.install_program_with_projection(program, scope, projection)?;
        Ok(vm)
    }
}

/// A scalar projection proven for this exact residual entry and host callback.
/// Kept private so it cannot be used as a general realm scope.
struct ScalarRealmProof {
    initialize: for<'a> fn(&mut crate::NativeContext<'a>) -> Result<(), crate::RootedError>,
}
