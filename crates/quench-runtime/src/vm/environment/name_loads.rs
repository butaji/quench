//! Vm environment: name loads.

use super::*;

impl Vm {
    pub(in crate::vm) fn load_name_binding(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        binding: crate::bytecode::EvalBinding,
    ) -> Result<Value, JsError> {
        match binding.location {
            crate::bytecode::EvalBindingLocation::Capture { depth, slot } => {
                self.capture(p, owner, depth, slot)
            }
            crate::bytecode::EvalBindingLocation::Local(slot) => {
                self.load_local_binding(p, owner, usize::from(slot), Some(binding.atom))
            }
        }
    }

    pub(in crate::vm) fn load_resolved_name(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        strict: bool,
    ) -> Result<Value, JsError> {
        if object == UNRESOLVABLE_NAME_REFERENCE {
            return Err(self.name_not_defined(p, atom));
        }
        if object == GLOBAL_LEXICAL_NAME_REFERENCE {
            return self.load_global_lexical_binding(p, atom);
        }
        if let Some((environment, slot, _)) = self.binding_reference(object) {
            return self.load_environment_binding(p, environment, slot);
        }
        if let Some(loaded) = self.load_dynamic_scope_name(p, object, atom, strict) {
            return loaded;
        }
        if object == self.core.realm.globals {
            let owner = self.running_owner();
            let location = self.locate_name_without_with(p, owner, atom);
            return self.read_name_location(p, owner, atom, location, None, false);
        }
        let key = self.core.heap.alloc_string(self.atom_name(atom).into());
        if !self.has_property(p, object, key)? {
            if strict {
                return Err(self.name_not_defined(p, atom));
            }
            return Ok(Value::UNDEFINED);
        }
        self.get_property(p, object, atom)
    }

    /// A load of a name a dynamic scope record (`eval`'s var scope) holds: its binding, `undefined` (or a
    /// reference error when strict) for a missing one. `None` when `object` is no such record.
    fn load_dynamic_scope_name(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        strict: bool,
    ) -> Option<Result<Value, JsError>> {
        let dynamic_bindings = self.core.heap.environment_bindings(object)?;
        let value = dynamic_bindings
            .iter()
            .rev()
            .find_map(|(candidate, value)| (*candidate == atom).then_some(*value));
        Some(match value {
            Some(value) => self.checked_binding_read(p, atom, value),
            None if !strict => Ok(Value::UNDEFINED),
            None => Err(self.name_not_defined(p, atom)),
        })
    }

    #[inline(always)]
    pub(super) fn load_environment_binding(
        &mut self,
        p: &ResidualProgram,
        env: Value,
        slot: u16,
    ) -> Result<Value, JsError> {
        // Global var, global lexical and module-import projections exist only for a program's
        // root function, so any other initialized environment slot, and a root slot of a
        // program without projections, is the binding itself.
        if let Some(crate::heap::EnvironmentRecord {
            function, scope, ..
        }) = self.core.heap.environment(env)
            && (*function != super::super::ROOT_FUNCTION_ID
                || self.root_environment_slot_is_binding(scope.program(), slot))
            && let Some(value) = self.core.heap.environment_slot(env, usize::from(slot))
            && !value.is_deleted()
        {
            return Ok(value);
        }
        self.load_projected_environment_binding(p, env, slot)
    }

    /// Reads a root-function projection (global var, global lexical or module import) or
    /// reports an uninitialized binding.
    #[inline(never)]
    pub(super) fn load_projected_environment_binding(
        &mut self,
        p: &ResidualProgram,
        env: Value,
        slot: u16,
    ) -> Result<Value, JsError> {
        let crate::heap::EnvironmentRecord {
            function, scope, ..
        } = self
            .heap
            .environment(env)
            .ok_or_else(|| JsError("invalid capture".into()))?;
        let program = scope.program();
        let function = *function;
        let slot = usize::from(slot);
        let owner_id = program
            .map(super::super::ProgramId::from_raw)
            .unwrap_or(self.program_state.active_program);
        let owner = self.program_state.programs.residual(owner_id).unwrap_or(p);
        let atom = self.root_global_var_atom(owner, owner_id, function, slot);
        let lexical_atom = self.root_global_lexical_atom(owner, function, slot);
        if let Some(atom) = atom {
            return self.get_property(p, self.core.realm.globals, atom);
        }
        if let Some(atom) = lexical_atom
            && let Some(value) = self.core.realm.global_lexical_bindings.get(&atom).copied()
        {
            return self.checked_binding_read(p, atom, value);
        }
        let value = self.projected_value(env, program, function, slot)?;
        if value.is_deleted() {
            let atom = self.projected_local_atom(p, program, function, slot);
            return Err(self.uninitialized_binding_error(p, atom));
        }
        Ok(value)
    }

    /// The value of a projected slot: a module import's value, else the environment's own slot.
    fn projected_value(
        &mut self,
        env: Value,
        program: Option<u32>,
        function: u32,
        slot: usize,
    ) -> Result<Value, JsError> {
        program
            .and_then(|program| {
                self.module_import_value(
                    super::super::program_store::ProgramId::from_raw(program),
                    function,
                    slot,
                )
            })
            .or_else(|| self.core.heap.environment_slot(env, slot))
            .ok_or_else(|| JsError("invalid capture slot".into()))
    }

    /// The name of local `slot` of `function`, read from the environment's program (or `p` when that
    /// program is gone); the default name when neither has the local.
    fn projected_local_atom(
        &self,
        p: &ResidualProgram,
        program: Option<u32>,
        function: u32,
        slot: usize,
    ) -> Atom {
        program
            .and_then(|program| {
                self.program_state
                    .programs
                    .get(super::super::program_store::ProgramId::from_raw(program))
            })
            .and_then(|program| {
                program
                    .function_get(function as usize)
                    .and_then(|metadata| metadata.local_atoms.get(slot))
                    .copied()
            })
            .or_else(|| {
                p.function_get(function as usize)
                    .and_then(|metadata| metadata.local_atoms.get(slot))
                    .copied()
            })
            .unwrap_or_default()
    }

    pub(in crate::vm) fn load_name(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        atom: Atom,
        cache: Option<u16>,
    ) -> Result<Value, JsError> {
        self.load_name_call(p, owner, atom, cache, false)
            .map(|(value, _)| value)
    }

    /// Where a by-name read of `atom` in `owner` lands, with the `with` objects searched first.
    /// This is the one lookup the by-name loads share (`load_name_call`).
    pub(in crate::vm) fn locate_name(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        atom: Atom,
    ) -> Result<NameLocation, JsError> {
        if let Some((object, key)) = self.find_with_binding(p, owner, atom)? {
            return Ok(NameLocation::WithObject(object, key));
        }
        Ok(self.locate_name_without_with(p, owner, atom))
    }

    /// `locate_name` without the object environments: an internal name's intrinsic, else the
    /// static and dynamic layers (`resolve_name_source`).
    pub(in crate::vm) fn locate_name_without_with(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        atom: Atom,
    ) -> NameLocation {
        if self.atom_class(atom).contains(AtomClass::INTERNAL)
            && let Some(value) = self.intrinsic_name_value(atom)
        {
            return NameLocation::Intrinsic(value);
        }
        self.resolve_name_source(p, owner, atom)
    }

    /// The value a located by-name read of `atom` yields. `cache` and `allow_unresolvable` apply
    /// to the global object only (`load_global_object_name`).
    pub(super) fn read_name_location(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        atom: Atom,
        location: NameLocation,
        cache: Option<u16>,
        allow_unresolvable: bool,
    ) -> Result<Value, JsError> {
        let value = match location {
            NameLocation::WithObject(object, key) => {
                return self.get_with_binding_value(p, owner, object, key, atom);
            }
            NameLocation::Intrinsic(value) => return Ok(value),
            NameLocation::Named(binding) => return self.load_name_binding(p, owner, binding),
            NameLocation::Global => {
                return self.load_global_object_name(p, atom, cache, allow_unresolvable);
            }
            NameLocation::FrameLocal(slot) => self.owner_locals(owner)[slot],
            NameLocation::EnvironmentSlot(env, slot) => self
                .heap
                .environment_slot(env, slot)
                .unwrap_or(Value::UNDEFINED),
            NameLocation::Dynamic(slot) => self
                .dynamic_slot_value(self.owner_view(owner), slot)
                .ok_or_else(|| JsError("invalid dynamic binding".into()))?,
            NameLocation::GlobalLexical(name) => *self
                .realm
                .global_lexical_bindings
                .get(&name)
                .ok_or_else(|| JsError("invalid global lexical binding".into()))?,
        };
        self.checked_binding_read(p, atom, value)
    }

    pub(in crate::vm) fn load_name_call(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        atom: Atom,
        cache: Option<u16>,
        allow_unresolvable: bool,
    ) -> Result<(Value, Value), JsError> {
        if self.lanes.scope_names.probe.is_some() {
            self.settle_name_probe(p, atom);
        }
        let location = self.locate_name(p, owner, atom)?;
        let this = match location {
            NameLocation::WithObject(object, _) => object,
            _ => Value::UNDEFINED,
        };
        let value = self.read_name_location(p, owner, atom, location, cache, allow_unresolvable)?;
        Ok((value, this))
    }

    /// `load_name_call` where an unresolvable global reads as `undefined` (`typeof name`). It
    /// shares `load_name_call`'s single locate-then-read, so nothing is looked up twice.
    pub(in crate::vm) fn load_name_typeof(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        atom: Atom,
        cache: u16,
    ) -> Result<Value, JsError> {
        self.load_name_call(p, owner, atom, Some(cache), true)
            .map(|(value, _)| value)
    }

    pub(in crate::vm) fn checked_binding_read(
        &mut self,
        p: &ResidualProgram,
        atom: Atom,
        value: Value,
    ) -> Result<Value, JsError> {
        if value.is_deleted() {
            return Err(self.uninitialized_binding_error(p, atom));
        }
        Ok(value)
    }
}
