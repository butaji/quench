//! Vm environment: name resolution.

use super::*;

/// What one environment record's scope says about a name.
enum ScopeName {
    /// The scope binds the name.
    Bound(crate::bytecode::EvalBinding),
    /// The scope declares the name as an environment atom without a binding: the walk stops.
    Opaque,
    /// The scope does not mention the name.
    Unbound,
}

/// The binding of `atom` that the binding site `site_pc` of `metadata` declares, if any.
fn site_binding(
    metadata: &crate::bytecode::Function,
    site_pc: u32,
    atom: Atom,
) -> Option<crate::bytecode::EvalBinding> {
    let index = metadata
        .binding_sites
        .binary_search_by_key(&site_pc, |site| site.resume_pc)
        .ok()?;
    metadata.binding_sites[index]
        .bindings
        .iter()
        .find(|binding| binding.atom == atom)
        .copied()
}

/// `binding` as seen `depth` environments out: a local becomes a capture of that depth, and a capture's
/// depth grows by it. `None` when the depth overflows.
fn binding_from_depth(
    mut binding: crate::bytecode::EvalBinding,
    depth: u16,
) -> Option<crate::bytecode::EvalBinding> {
    binding.location = match binding.location {
        crate::bytecode::EvalBindingLocation::Local(slot) => {
            crate::bytecode::EvalBindingLocation::Capture { depth, slot }
        }
        crate::bytecode::EvalBindingLocation::Capture {
            depth: inherited,
            slot,
        } => crate::bytecode::EvalBindingLocation::Capture {
            depth: depth.checked_add(1)?.checked_add(inherited)?,
            slot,
        },
    };
    Some(binding)
}

impl Vm {
    pub(in crate::vm) fn name_binding(
        &self,
        caller: &dyn CallerView,
        atom: Atom,
    ) -> Option<crate::bytecode::EvalBinding> {
        let program = self.programs.get(caller.program())?;
        let metadata = program.function_get(caller.function() as usize)?;
        if let Some(binding) = caller
            .binding_site()
            .and_then(|site_pc| site_binding(metadata, site_pc, atom))
        {
            return Some(binding);
        }
        if let Some(binding) = metadata.name_bindings.get(atom) {
            return Some(binding);
        }
        if metadata.declares_environment_atom(atom) {
            return None;
        }
        // An eval-capable parent deliberately prevents static source captures.
        // Its lexical fallback remains authoritative after that parent returns.
        let depth = 0u16;
        let environment = self.caller_capture_env(caller, depth)?;
        self.environment_chain_binding(environment, depth, atom)
    }

    /// The binding of `atom` that the environments from `environment` on declare, `depth` environments out.
    fn environment_chain_binding(
        &self,
        mut environment: Value,
        mut depth: u16,
        atom: Atom,
    ) -> Option<crate::bytecode::EvalBinding> {
        while let Some(crate::heap::EnvironmentRecord {
            parent,
            function,
            scope,
            ..
        }) = self.heap.environment(environment)
        {
            match self.record_scope_name(scope.program(), *function, scope.binding_site_pc(), atom)
            {
                ScopeName::Bound(binding) => return binding_from_depth(binding, depth),
                ScopeName::Opaque => return None,
                ScopeName::Unbound => {}
            }
            environment = self.skip_with_environment_layers(*parent)?;
            depth = depth.checked_add(1)?;
        }
        None
    }

    /// What the scope of an environment record, its program `program` and function `function`, says
    /// about `atom`, at the record's binding site `binding_site_pc` when it has one.
    fn record_scope_name(
        &self,
        program: Option<u32>,
        function: u32,
        binding_site_pc: Option<u32>,
        atom: Atom,
    ) -> ScopeName {
        let Some(program) = program.and_then(|id| {
            self.programs
                .get(super::super::program_store::ProgramId::from_raw(id))
        }) else {
            return ScopeName::Unbound;
        };
        let Some(metadata) = program.function_get(function as usize) else {
            return ScopeName::Unbound;
        };
        let scoped_binding = binding_site_pc.and_then(|pc| site_binding(metadata, pc, atom));
        if scoped_binding.is_none() && metadata.declares_environment_atom(atom) {
            return ScopeName::Opaque;
        }
        match scoped_binding.or_else(|| metadata.name_bindings.get(atom)) {
            Some(binding) => ScopeName::Bound(binding),
            None => ScopeName::Unbound,
        }
    }

    pub(super) fn name_not_defined(&mut self, p: &ResidualProgram, atom: Atom) -> JsError {
        self.reference_error(p, format!("{} is not defined", self.atom_name(atom)))
    }

    pub(in crate::vm) fn resolve_name(
        &mut self,
        p: &ResidualProgram,
        atom: Atom,
        strict: bool,
    ) -> Result<Value, JsError> {
        // Only the global object can bind the name, and owns it: no scope to walk (`names_resolve_to_global_object`).
        let global = strict
            && self.names_resolve_to_global_object(
                p,
                VarOwner::Frame(self.frames.len().saturating_sub(1)),
                atom,
            );
        if global && self.own_property(self.realm.globals, atom).is_some() {
            return Ok(self.realm.globals);
        }
        if strict && !self.has_name_binding(p, atom)? {
            return Ok(UNRESOLVABLE_NAME_REFERENCE);
        }
        Ok(self.resolve_name_reference(p, atom)?.0)
    }

    pub(super) fn has_name_binding(
        &mut self,
        p: &ResidualProgram,
        atom: Atom,
    ) -> Result<bool, JsError> {
        if self.atom_name(atom).starts_with('\0') {
            return Ok(true);
        }
        let frame = self.frames.len().checked_sub(1);
        if let Some(frame) = frame
            && self
                .find_with_binding(p, VarOwner::Frame(frame), atom)?
                .is_some()
        {
            return Ok(true);
        }
        let caller = frame.map(|frame| self.frame_caller(frame));
        Ok(caller
            .and_then(|caller| self.dynamic_binding(caller, atom))
            .is_some()
            || self.realm.global_lexical_declarations.contains(&atom)
            || self
                .frames
                .last()
                .is_some_and(|frame| self.function_environment_binding(p, frame.function, atom))
            || caller.is_some_and(|caller| self.name_binding(caller, atom).is_some())
            || self
                .outer_environment_binding(
                    self.captured_parent_environment(
                        self.frame_caller(self.frames.len().saturating_sub(1)),
                    ),
                    atom,
                )
                .is_some()
            || self.has_global_object_binding(p, atom)?)
    }

    pub(super) fn resolve_name_reference(
        &mut self,
        p: &ResidualProgram,
        atom: Atom,
    ) -> Result<(Value, bool), JsError> {
        if let Some(frame) = self.frames.len().checked_sub(1)
            && let Some((object, _)) = self.find_with_binding(p, VarOwner::Frame(frame), atom)?
        {
            return Ok((object, true));
        }
        if let Some(frame) = self.frames.len().checked_sub(1) {
            let caller = self.frame_caller(frame);
            if self
                .own_dynamic_bindings(caller)
                .is_some_and(|bindings| bindings.iter().any(|(candidate, _)| *candidate == atom))
            {
                return Ok((self.promote_frame_environment(frame), true));
            }
            if !self.activation_has_static_binding(caller, atom)
                && let Some((env, _)) = self.outer_dynamic_binding(caller, atom)
            {
                return Ok((env, true));
            }
        }
        if let Some(frame) = self.frames.len().checked_sub(1)
            && let Some(binding) = self.name_binding(self.frame_caller(frame), atom)
        {
            return Ok((self.eval_binding_reference(frame, binding)?, true));
        }
        if self.realm.global_lexical_declarations.contains(&atom) {
            return Ok((GLOBAL_LEXICAL_NAME_REFERENCE, false));
        }
        Ok((self.realm.globals, false))
    }

    /// The value an intrinsic name (`bytecode::intrinsic_name_native`, or the RegExp
    /// intrinsic) stands for, which no binding can shadow.
    pub fn intrinsic_name_value(&mut self, atom: Atom) -> Option<Value> {
        let name = self.atom_name(atom);
        if name == crate::bytecode::INTRINSIC_REGEXP_BINDING {
            return Some(self.regexp_intrinsic_constructor());
        }
        let native = crate::bytecode::intrinsic_name_native(name)?;
        Some(self.native_value(native))
    }
}
