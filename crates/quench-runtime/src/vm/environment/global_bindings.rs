//! Vm environment: global bindings.

use super::*;

impl Vm {
    pub(in crate::vm) fn root_global_var_atom(
        &self,
        program: &ResidualProgram,
        program_id: super::super::ProgramId,
        function: u32,
        slot: usize,
    ) -> Option<Atom> {
        if program.root_variables_are_local()
            || function != super::super::ROOT_FUNCTION_ID
            || self.program_state.direct_eval_var_program == Some(program_id)
        {
            return None;
        }
        let root = program.functions.first()?;
        root.slot_declaration(slot)
            .global_var
            .then(|| root.local_atoms[slot])
    }

    pub(in crate::vm) fn global_object_var_atom(
        &self,
        caller: &dyn CallerView,
        slot: usize,
    ) -> Option<Atom> {
        if caller.function() != super::super::ROOT_FUNCTION_ID {
            return None;
        }
        let program = self.program_state.programs.get(caller.program())?;
        self.root_global_var_atom(&program, caller.program(), caller.function(), slot)
    }

    pub(in crate::vm) fn root_global_lexical_atom(
        &self,
        program: &ResidualProgram,
        function: u32,
        slot: usize,
    ) -> Option<Atom> {
        if program.kind != crate::bytecode::ProgramKind::Script
            || function != super::super::ROOT_FUNCTION_ID
        {
            return None;
        }
        let root = program.functions.first()?;
        root.slot_declaration(slot)
            .global_lexical
            .then(|| root.local_atoms[slot])
    }

    pub(in crate::vm) fn root_global_lexical_value(
        &self,
        program: &ResidualProgram,
        function: u32,
        slot: usize,
    ) -> Option<Value> {
        self.root_global_lexical_atom(program, function, slot)
            .and_then(|atom| self.core.realm.global_lexical_bindings.get(&atom).copied())
    }

    /// Runs the root activation `root` of `p` to completion, recorded in `active_roots` while it
    /// runs. The root's frame is pushed at the frame count taken here, so deferred lane activations
    /// are materialized first: they would otherwise land below the root.
    pub(in crate::vm) fn call_root(
        &mut self,
        p: &ResidualProgram,
        root: Value,
        this: Value,
    ) -> Result<Value, JsError> {
        self.materialize_deferred_lane();
        self.call_stack
            .active_roots
            .push(self.call_stack.frames.len());
        let result = self.call_value(p, root, this, &[]);
        self.call_stack.active_roots.pop();
        result
    }

    pub(super) fn root_declares_binding(&self, program: &ResidualProgram, atom: Atom) -> bool {
        program.functions.first().is_some_and(|root| {
            root.declares_global_var(atom) || root.declares_global_lexical(atom)
        })
    }

    pub(in crate::vm) fn root_local_var_binding(
        &self,
        p: &ResidualProgram,
        function: u32,
        atom: Atom,
    ) -> bool {
        p.root_variables_are_local()
            && function == super::super::ROOT_FUNCTION_ID
            && p.function(super::super::ROOT_FUNCTION_ID as usize)
                .global_var_atoms()
                .contains(&atom)
    }

    /// A root body's slot that stands for a binding outside its activation: a direct eval's var
    /// redirected to its caller, a global lexical or var binding, or a module import. Every
    /// other function's slot is its own.
    pub(super) fn root_body_binding(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        slot: usize,
    ) -> Result<Option<Value>, JsError> {
        if self.owner_view(owner).function() != super::super::ROOT_FUNCTION_ID {
            return Ok(None);
        }
        if let Some(value) = self.direct_eval_var_binding(owner, slot) {
            return Ok(Some(value));
        }
        match self.root_binding(self.owner_view(owner), slot) {
            Some(RootBinding::GlobalLexical(value) | RootBinding::Import(value)) => Ok(Some(value)),
            Some(RootBinding::GlobalVar(atom)) => self
                .get_property(p, self.core.realm.globals, atom)
                .map(Some),
            None => Ok(None),
        }
    }

    /// A store to the global object past every scope that may bind `atom`: a global `var`, else the property (required if strict).
    pub(super) fn store_resolved_global(
        &mut self,
        p: &ResidualProgram,
        atom: Atom,
        value: Value,
        strict: bool,
    ) -> Result<(), JsError> {
        if self.store_global_var_binding(
            p,
            atom,
            value,
            self.owner_is_strict(p, VarOwner::Frame(self.call_stack.frames.len() - 1)),
        )? {
            return Ok(());
        }
        if strict {
            self.require_global_assignment_binding(p, atom)?;
        }
        self.set_property_with_program_mode(p, self.core.realm.globals, atom, value, strict)
    }

    /// Whether the function the activation `owner` runs is strict.
    pub(super) fn owner_is_strict(&self, p: &ResidualProgram, owner: VarOwner) -> bool {
        p.function_get(self.owner_view(owner).function() as usize)
            .is_some_and(|function| function.strict)
    }

    pub(super) fn require_global_assignment_binding(
        &mut self,
        p: &ResidualProgram,
        atom: Atom,
    ) -> Result<(), JsError> {
        if self.has_global_object_binding(p, atom)? {
            Ok(())
        } else {
            Err(self.name_not_defined(p, atom))
        }
    }

    pub(in crate::vm) fn has_global_object_binding(
        &mut self,
        p: &ResidualProgram,
        atom: Atom,
    ) -> Result<bool, JsError> {
        if self.own_property(self.core.realm.globals, atom).is_some() {
            return Ok(true);
        }
        let key = self.core.heap.alloc_string(self.atom_name(atom).into());
        self.has_property(p, self.core.realm.globals, key)
    }

    pub(super) fn load_global_lexical_binding(
        &mut self,
        p: &ResidualProgram,
        atom: Atom,
    ) -> Result<Value, JsError> {
        let Some(value) = self.core.realm.global_lexical_bindings.get(&atom).copied() else {
            return Err(self.uninitialized_binding_error(p, atom));
        };
        self.checked_binding_read(p, atom, value)
    }

    pub(super) fn store_global_lexical_assignment(
        &mut self,
        p: &ResidualProgram,
        atom: Atom,
        value: Value,
    ) -> Result<(), JsError> {
        self.load_global_lexical_binding(p, atom)?;
        if self
            .core
            .realm
            .immutable_global_lexical_bindings
            .contains(&atom)
        {
            return Err(self.type_error(p, "Assignment to constant variable.".into()));
        }
        self.bind_global_lexical(atom, value);
        Ok(())
    }

    /// Whether `slot` of a root environment owned by `program` (the active program when
    /// `None`) is the binding itself rather than a projection.
    #[inline(always)]
    pub(super) fn root_environment_slot_is_binding(&self, program: Option<u32>, slot: u16) -> bool {
        let owner = program.map_or(
            self.program_state.active_program,
            super::super::ProgramId::from_raw,
        );
        match self.program_state.programs.root_slot(owner, slot) {
            crate::bytecode::RootSlotRule::Binding => true,
            // A live script owns its slots until its bindings are retained in the
            // realm. Captures must then read the realm record, even in later scripts.
            crate::bytecode::RootSlotRule::GlobalLexical(atom) => {
                !self.core.realm.global_lexical_bindings.contains_key(&atom)
            }
            crate::bytecode::RootSlotRule::GlobalVar(_) | crate::bytecode::RootSlotRule::Import => {
                false
            }
        }
    }

    /// Whether `atom` loaded by name in the executing activation can only denote a global
    /// object property: its function is nested and, with every enclosing function, free of
    /// dynamic scope access, so the compiler resolved every lexical binding statically; the
    /// code runs in the global environment, as script code or a global-scope eval; and the
    /// realm declares no global lexical binding of that name, which every started script
    /// records before it runs. None of the dynamic layers `locate_name_without_with` searches
    /// can then hold the name.
    #[inline(always)]
    pub(in crate::vm) fn names_resolve_to_global_object(
        &self,
        p: &ResidualProgram,
        owner: VarOwner,
        atom: Atom,
    ) -> bool {
        !self.core.realm.global_lexical_declarations.contains(&atom)
            && self.global_scope_names_resolve_statically(p, owner)
    }

    /// Whether the executing activation's names, with every enclosing function's, the compiler
    /// resolved statically where only global bindings lie beyond them
    /// (`ProgramStore::names_are_global`): a by-name load there can only denote a
    /// global binding.
    #[inline(always)]
    pub(in crate::vm) fn global_scope_names_resolve_statically(
        &self,
        p: &ResidualProgram,
        owner: VarOwner,
    ) -> bool {
        let view = self.owner_view(owner);
        self.names_resolve_globally(p, view.program(), view.function())
    }

    /// `global_scope_names_resolve_statically` of function `function` of program `program`, `p`'s code: the
    /// answer a tier reads for its own running activation, whose owner it does not make (`dispatch_fast`'s lane).
    #[inline]
    pub fn names_resolve_globally(
        &self,
        p: &ResidualProgram,
        program: super::super::ProgramId,
        function: u32,
    ) -> bool {
        self.program_state.programs.names_are_global(program)
            && p.function_get(function as usize)
                .is_some_and(|function| function.names_resolve_statically(p))
    }

    /// The global object step of a by-name load: the property, or a `ReferenceError` (or
    /// `undefined` for `typeof`) when the global object has no such binding.
    pub(super) fn load_global_object_name(
        &mut self,
        p: &ResidualProgram,
        atom: Atom,
        cache: Option<u16>,
        allow_unresolvable: bool,
    ) -> Result<Value, JsError> {
        if let Some(cache) = cache
            && let super::super::object::FieldCacheProbe::Hit(value) =
                self.cached_field_hit(p, self.core.realm.globals, cache)
        {
            return Ok(value);
        }
        if !self.has_global_object_binding(p, atom)? {
            if allow_unresolvable {
                return Ok(Value::UNDEFINED);
            }
            return Err(self.name_not_defined(p, atom));
        }
        match cache {
            Some(cache) => self.get_field_cached(p, self.core.realm.globals, atom, cache),
            None => self.get_property(p, self.core.realm.globals, atom),
        }
    }

    pub(super) fn store_global_var_binding(
        &mut self,
        p: &ResidualProgram,
        atom: Atom,
        value: Value,
        strict: bool,
    ) -> Result<bool, JsError> {
        // Script and eval roots are the only ROOT_FUNCTION_ID activations whose `this` is the
        // global object; both are recorded in `active_roots` (`call_root`, `call_eval_closure`).
        let Some(()) = self
            .call_stack
            .active_roots
            .iter()
            .rev()
            .find_map(|&index| {
                let frame = self.call_stack.frames.get(index)?;
                if frame.function != super::super::ROOT_FUNCTION_ID
                    || frame.this != self.core.realm.globals
                {
                    return None;
                }
                let program = self.program_state.programs.get(frame.program)?;
                let function = program.functions.first()?;
                (!program.root_variables_are_local() && function.declares_global_var(atom))
                    .then_some(())
            })
        else {
            return Ok(false);
        };
        if !self.set_property_with_receiver(
            p,
            self.core.realm.globals,
            atom,
            value,
            self.core.realm.globals,
        )? {
            return if strict {
                Err(self.type_error(p, "cannot assign to read-only global binding".into()))
            } else {
                Ok(true)
            };
        }
        Ok(true)
    }

    pub(in crate::vm) fn mirror_global_var_property_write(
        &mut self,
        object: Value,
        atom: Atom,
        value: Value,
    ) {
        if object != self.core.realm.globals {
            return;
        }
        // Each script/eval activation has its own local layout. The global
        // object owns the binding; refresh every active projection in this realm.
        // Only script and eval roots (`active_roots`) project global vars into their locals.
        for &index in &self.call_stack.active_roots {
            let Some(frame) = self.call_stack.frames.get_mut(index) else {
                continue;
            };
            if frame.function != super::super::ROOT_FUNCTION_ID || frame.this != object {
                continue;
            }
            let Some(program) = self.program_state.programs.get(frame.program) else {
                continue;
            };
            let Some(function) = program.functions.first() else {
                continue;
            };
            if program.root_variables_are_local() || !function.declares_global_var(atom) {
                continue;
            }
            let Some(slot) = function.local_slot(atom) else {
                continue;
            };
            if frame.captured {
                if let Some(binding) = self.core.heap.environment_slot_mut(frame.env, slot) {
                    *binding = value;
                }
            } else {
                frame.locals[slot] = value;
            }
        }
    }
}
