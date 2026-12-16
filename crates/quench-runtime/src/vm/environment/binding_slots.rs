//! Vm environment: binding slots.

use crate::heap::EnvironmentRead;
use super::*;
use crate::staged::Strictness;

impl Vm {
    pub(in crate::vm) fn local_binding_slot(
        &self,
        p: &ResidualProgram,
        function: u32,
        atom: Atom,
    ) -> Option<usize> {
        let name = self.atom_name(atom);
        p.function_get(function as usize)?
            .local_atoms
            .iter()
            .position(|candidate| {
                *candidate == atom
                    || self
                        .atom_name(*candidate)
                        .strip_prefix(name)
                        .is_some_and(|suffix| {
                            suffix.starts_with(crate::bytecode::SELF_BINDING_MARKER)
                        })
            })
    }

    /// The slot of `atom` among frame function `function`'s own bindings, which a by-name load, store or
    /// deletion in it reaches: a name a function's scope declares, a global lexical or a root's local var. A
    /// block-scoped local is no such binding: outside its block the name is the enclosing scope's. A script
    /// root's other declarations are the global object's properties, not its slots.
    pub(in crate::vm) fn own_binding_slot(
        &self,
        p: &ResidualProgram,
        function: u32,
        atom: Atom,
    ) -> Option<usize> {
        let metadata = p.function_get(function as usize)?;
        (function != super::super::ROOT_FUNCTION_ID && metadata.declares_environment_atom(atom)
            || metadata.declares_global_lexical(atom)
            || self.root_local_var_binding(p, function, atom))
        .then(|| self.local_binding_slot(p, function, atom))
        .flatten()
    }

    pub(in crate::vm) fn function_environment_binding(
        &self,
        p: &ResidualProgram,
        function: u32,
        atom: Atom,
    ) -> bool {
        p.function_get(function as usize)
            .is_some_and(|metadata| metadata.declares_environment_atom(atom))
    }

    pub(in crate::vm) fn activation_binding_slot(
        &self,
        caller: &dyn CallerView,
        atom: Atom,
    ) -> Option<usize> {
        let program = self.programs.get(caller.program())?;
        let metadata = program.function_get(caller.function() as usize)?;
        // Local storage also reserves slots for source names whose actual
        // binding lives in a catch scope or an enclosing environment.
        if !metadata.declares_environment_atom(atom) {
            return None;
        }
        metadata.local_slot(atom)
    }

    pub(super) fn binding_reference(
        &self,
        reference: Value,
    ) -> Option<(Value, u16, crate::bytecode::LexicalBindingKind)> {
        match self.heap.get(reference)? {
            Cell::BindingReference {
                environment,
                slot,
                kind,
            } => Some((*environment, *slot, *kind)),
            _ => None,
        }
    }

    pub(in crate::vm) fn check_named_binding_assignment<S: Strictness>(
        &mut self,
        p: &ResidualProgram,
        kind: crate::bytecode::LexicalBindingKind,
    ) -> Result<bool, JsError> {
        match kind {
            crate::bytecode::LexicalBindingKind::Mutable => Ok(true),
            crate::bytecode::LexicalBindingKind::Immutable
            | crate::bytecode::LexicalBindingKind::PrivateName => {
                Err(self.expected_error(p, Expected::AssignmentToImmutableBinding))
            }
            crate::bytecode::LexicalBindingKind::FunctionName if S::STRICT => {
                Err(self.type_error(p, "assignment to function name binding".into()))
            }
            crate::bytecode::LexicalBindingKind::FunctionName => Ok(false),
        }
    }

    pub(in crate::vm) fn check_local_assignment_initialized(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        slot: usize,
        initializing: bool,
    ) -> Result<(), JsError> {
        if initializing {
            return Ok(());
        }
        if let Some(value) = self.owner_binding(p, owner, slot)
            && value.is_deleted()
        {
            let atom = p
                .function(self.owner_view(owner).function() as usize)
                .local_atoms
                .get(slot)
                .copied()
                .ok_or_else(|| JsError("invalid local name".into()))?;
            self.checked_binding_read(p, atom, value)?;
        }
        Ok(())
    }

    /// All local execution views read the same binding owner before coercion.
    pub(in crate::vm) fn load_local_binding(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        slot: usize,
        source_atom: Option<Atom>,
    ) -> Result<Value, JsError> {
        let value = match self.root_body_binding(p, owner, slot)? {
            Some(value) => value,
            None => self
                .owner_binding(p, owner, slot)
                .ok_or_else(|| JsError("invalid local slot".into()))?,
        };
        if value.is_deleted() {
            let atom = source_atom
                .or_else(|| {
                    p.function(self.owner_view(owner).function() as usize)
                        .local_atoms
                        .get(slot)
                        .copied()
                })
                .ok_or_else(|| JsError("invalid local name".into()))?;
            self.checked_binding_read(p, atom, value)?;
        }
        Ok(self.mapped_argument_load(p, owner, slot, value))
    }

    pub(super) fn is_self_binding(&self, atom: Atom) -> bool {
        self.atom_class(atom).contains(AtomClass::SELF_BINDING)
    }

    pub(super) fn activation_has_static_binding(
        &self,
        caller: &dyn CallerView,
        atom: Atom,
    ) -> bool {
        let Some(program) = self.programs.get(caller.program()) else {
            return false;
        };
        let Some(metadata) = program.function_get(caller.function() as usize) else {
            return false;
        };
        metadata.declares_environment_atom(atom)
            && (!self.eval.parameter
                || caller.function() == super::super::ROOT_FUNCTION_ID
                || metadata.parameter_atoms.contains(&atom))
    }

    /// The initialized binding `slot` of `slots` holds, itself or through its owner.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn slot_binding(
        &self,
        slots: crate::heap::EnvironmentRun,
        slot: u16,
    ) -> Option<Value> {
        let value = match self.heap.environment_runs.state(slots, usize::from(slot))? {
            crate::heap::EnvironmentSlotState::Owned(value) => value,
            // A shared slot names its owner, which holds the slot itself.
            crate::heap::EnvironmentSlotState::Shared(owner) => {
                self.heap.environment_slot(owner, usize::from(slot))?
            }
        };
        (!value.is_deleted()).then_some(value)
    }
}
