//! Vm environment: name stores to the global object and to frames' locals, the resolved-name store's
//! targets: a dynamic scope record, a non-global object environment, the global object's frame-declared names.

use super::*;

impl Vm {
    /// A store to a name a dynamic scope record (`eval`'s var scope) holds: its binding, or a new one
    /// in sloppy code. `None` when `object` is no such record.
    pub(super) fn store_dynamic_scope_name(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        value: Value,
        strict: bool,
    ) -> Option<Result<(), JsError>> {
        let dynamic_bindings = self.core.heap.environment_bindings_mut(object)?;
        if let Some((_, binding)) = dynamic_bindings
            .iter_mut()
            .rev()
            .find(|(candidate, _)| *candidate == atom)
        {
            *binding = value;
            return Some(Ok(()));
        }
        if !strict {
            dynamic_bindings.push((atom, value));
            self.note_dynamic_scope_name(atom);
            return Some(Ok(()));
        }
        Some(Err(self.name_not_defined(p, atom)))
    }

    /// A store to a property of the non-global object environment `object` (a `with` object or a
    /// module namespace-like record), which `ResolveName` selected before the RHS ran.
    pub(super) fn store_object_environment_name(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        key: Value,
        atom: Atom,
        value: Value,
        strict: bool,
    ) -> Result<(), JsError> {
        let still_exists = self.has_property(p, object, key)?;
        if strict && !still_exists {
            return Err(self.name_not_defined(p, atom));
        }
        if let Some(success) = self.set_through_typed_array_prototype(p, object, atom, value)? {
            if !success && strict {
                return Err(self.type_error(p, "cannot write typed array index".into()));
            }
            return Ok(());
        }
        self.set_property_with_program_mode(p, object, atom, value, strict)
    }

    /// A store to a name resolved against the global object: a `with` object that holds it, a global
    /// lexical declaration, a local of the running frame, an outer scope, or else the global object.
    pub(super) fn store_global_name(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        key: Value,
        atom: Atom,
        value: Value,
        strict: bool,
    ) -> Result<(), JsError> {
        if self.with_binding_holds(p, object, key, atom)? {
            return self.set_property_with_program_mode(p, object, atom, value, strict);
        }

        // A global environment reference consults its declarative record at
        // PutValue, including declarations installed while evaluating the RHS.
        if self.core.realm.global_lexical_declarations.contains(&atom) {
            return self.store_global_lexical_assignment(p, atom, value);
        }

        if self.store_frame_declared_name(p, atom, value, strict)? {
            return Ok(());
        }
        if let Some(frame_index) = self.call_stack.frames.len().checked_sub(1)
            && let Some((env, slot)) = self.outer_environment_binding(
                self.captured_parent_environment(self.frame_caller(frame_index)),
                atom,
            )
        {
            return self.store_environment_binding(
                p,
                VarOwner::Frame(frame_index),
                env,
                slot as u16,
                value,
            );
        }
        self.store_resolved_global(p, atom, value, strict)
    }

    /// Whether one of the `with` objects of the running frame, innermost first, holds `atom` for
    /// the reference's `object` (`with_binding`).
    fn with_binding_holds(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        key: Value,
        atom: Atom,
    ) -> Result<bool, JsError> {
        let with_base = self
            .frames
            .last()
            .map_or(self.call_stack.with_stack.len(), |frame| frame.with_base)
            .min(self.call_stack.with_stack.len());
        let with_objects = self.call_stack.with_stack[with_base..].to_vec();
        for candidate in with_objects.into_iter().rev() {
            if candidate == object && self.with_binding(p, candidate, key, atom)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The frame-local arm of `store_global_name`: a name the running frame's function declares,
    /// stored in the frame's slot. `Ok(false)` when the frame does not declare it.
    fn store_frame_declared_name(
        &mut self,
        p: &ResidualProgram,
        atom: Atom,
        value: Value,
        strict: bool,
    ) -> Result<bool, JsError> {
        let Some(frame_index) = self.call_stack.frames.len().checked_sub(1) else {
            return Ok(false);
        };
        if !self.frame_declares_name(p, frame_index, atom) {
            return Ok(false);
        }
        let Some(slot) =
            self.local_binding_slot(p, self.call_stack.frames[frame_index].function, atom)
        else {
            return Ok(false);
        };
        self.store_frame_slot(p, frame_index, slot, atom, value, strict)
    }

    /// Whether the function of frame `frame_index` declares `atom` as a local, a global lexical, a
    /// global var, or a root local var binding (the names a frame-local store may name).
    fn frame_declares_name(&self, p: &ResidualProgram, frame_index: usize, atom: Atom) -> bool {
        self.call_stack.frames[frame_index].function != 0
            || p.function(self.call_stack.frames[frame_index].function as usize)
                .declares_global_lexical(atom)
            || p.function(self.call_stack.frames[frame_index].function as usize)
                .declares_global_var(atom)
            || self.root_local_var_binding(p, self.call_stack.frames[frame_index].function, atom)
    }

    /// Stores `value` into `slot` of frame `frame_index`, which declares `atom`: a mirrored global var
    /// is written through the global object first. Returns `Ok(true)` when the store is done.
    fn store_frame_slot(
        &mut self,
        p: &ResidualProgram,
        frame_index: usize,
        slot: usize,
        atom: Atom,
        value: Value,
        strict: bool,
    ) -> Result<bool, JsError> {
        let function = self.call_stack.frames[frame_index].function;
        let mirrors_global_var = self
            .root_global_var_atom(
                p,
                self.call_stack.frames[frame_index].program,
                function,
                slot,
            )
            .is_some();
        if p.function(function as usize)
            .declares_global_immutable(atom)
        {
            return Err(self.type_error(p, "Assignment to constant variable.".into()));
        }
        if mirrors_global_var
            && !self.set_property_with_receiver(
                p,
                self.core.realm.globals,
                atom,
                value,
                self.core.realm.globals,
            )?
        {
            return if strict {
                Err(self.type_error(p, "cannot assign to read-only global binding".into()))
            } else {
                Ok(true)
            };
        }
        self.write_frame_local(frame_index, slot, value);
        self.mapped_argument_store(p, VarOwner::Frame(frame_index), slot, value);
        Ok(true)
    }

    /// Writes `value` to `slot` of frame `frame_index`: into its environment when the frame is captured.
    fn write_frame_local(&mut self, frame_index: usize, slot: usize, value: Value) {
        if self.call_stack.frames[frame_index].captured {
            let env = self.call_stack.frames[frame_index].env;
            if let Some(binding) = self.core.heap.environment_slot_mut(env, slot) {
                *binding = value;
            }
        } else {
            self.call_stack.frames[frame_index].locals[slot] = value;
        }
    }
}
