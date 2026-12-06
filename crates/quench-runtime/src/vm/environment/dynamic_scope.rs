//! Vm environment: dynamic scope.

use super::*;

impl Vm {
    pub(super) fn outer_dynamic_binding(
        &self,
        caller: &dyn CallerView,
        atom: Atom,
    ) -> Option<(Value, usize)> {
        self.outer_dynamic_binding_in(&NameLookup::new(caller, atom))
    }

    /// The environment a captured name's binding is read from: the environment `named` reaches
    /// `depth` out of `caller`, for a capture; `None` for a local or no binding.
    pub(super) fn named_capture_owner(
        &self,
        caller: &dyn CallerView,
        named: Option<crate::bytecode::EvalBinding>,
    ) -> Option<Value> {
        named.and_then(|binding| match binding.location {
            crate::bytecode::EvalBindingLocation::Capture { depth, .. } => {
                self.caller_capture_env(caller, depth)
            }
            _ => None,
        })
    }

    pub(super) fn outer_dynamic_binding_in(&self, lookup: &NameLookup) -> Option<(Value, usize)> {
        let (caller, atom) = (lookup.caller, lookup.atom);
        let mut env = self.captured_parent_environment(caller);
        let named = lookup.named(self);
        if named.is_some_and(|binding| {
            matches!(
                binding.location,
                crate::bytecode::EvalBindingLocation::Local(_)
            )
        }) {
            return None;
        }
        let named_owner = self.named_capture_owner(caller, named);
        let lexical_capture = named.is_some_and(|binding| {
            binding.declaration != crate::bytecode::EvalBindingDeclaration::Variable
                && binding.kind != crate::bytecode::LexicalBindingKind::FunctionName
        });
        let static_owner = lookup.static_owner(self).map(|(env, _)| env);
        while let Some(crate::heap::EnvironmentRecord { parent, .. }) =
            self.core.heap.environment(env)
        {
            if lexical_capture && named_owner == Some(env) {
                return None;
            }
            let dynamic_bindings = self.core.heap.environment_bindings(env)?;
            if let Some(index) = dynamic_bindings
                .iter()
                .rposition(|(candidate, _)| *candidate == atom)
            {
                return Some((self.core.heap.environment_binding_owner(env)?, index));
            }
            if static_owner == Some(env) || named_owner == Some(env) {
                return None;
            }
            env = *parent;
        }
        None
    }

    pub(in crate::vm) fn store_outer_dynamic_binding(
        &mut self,
        owner: VarOwner,
        atom: Atom,
        value: Value,
    ) -> bool {
        let Some((env, index)) = self.outer_dynamic_binding(self.owner_view(owner), atom) else {
            return false;
        };
        let Some(dynamic_bindings) = self.core.heap.environment_bindings_mut(env) else {
            return false;
        };
        dynamic_bindings[index].1 = value;
        true
    }

    pub fn dynamic_binding(&self, caller: &dyn CallerView, atom: Atom) -> Option<Value> {
        self.dynamic_binding_in(&NameLookup::new(caller, atom))
    }

    pub(in crate::vm) fn dynamic_binding_in(&self, lookup: &NameLookup) -> Option<Value> {
        self.dynamic_slot_value(lookup.caller, self.dynamic_binding_slot_in(lookup)?)
    }

    /// The dynamic binding `lookup`'s name has: the activation's own (last declared), else the
    /// outer one, unless the activation declares the name statically.
    pub(in crate::vm) fn dynamic_binding_slot_in(
        &self,
        lookup: &NameLookup,
    ) -> Option<DynamicSlot> {
        let (caller, atom) = (lookup.caller, lookup.atom);
        if let Some(index) = self.own_dynamic_bindings(caller).and_then(|bindings| {
            bindings
                .iter()
                .rposition(|(candidate, _)| *candidate == atom)
        }) {
            return Some(DynamicSlot::Own(index));
        }
        if self.activation_has_static_binding(caller, atom) {
            return None;
        }
        let (env, index) = self.outer_dynamic_binding_in(lookup)?;
        Some(DynamicSlot::Outer(env, index))
    }

    /// The value at `slot` of the dynamic bindings `caller` reads it from (`dynamic_binding_slot_in`).
    pub(in crate::vm) fn dynamic_slot_value(
        &self,
        caller: &dyn CallerView,
        slot: DynamicSlot,
    ) -> Option<Value> {
        match slot {
            DynamicSlot::Own(index) => self
                .own_dynamic_bindings(caller)?
                .get(index)
                .map(|(_, value)| *value),
            DynamicSlot::Outer(env, index) => self
                .heap
                .environment_bindings(env)?
                .get(index)
                .map(|(_, value)| *value),
        }
    }
}
