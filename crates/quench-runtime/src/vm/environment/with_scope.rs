//! Vm environment: with scope.

use super::*;

impl Vm {
    pub(in crate::vm) fn with_binding(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        key: Value,
        atom: Atom,
    ) -> Result<bool, JsError> {
        if !self.has_property(p, object, key)? {
            return Ok(false);
        }
        let Some(unscopables) = self
            .atom_state
            .well_known_symbols
            .get(WellKnownSymbol::Unscopables)
        else {
            return Ok(true);
        };
        let exclusions = self.get_index(p, object, unscopables)?;
        if self.is_object_like(exclusions) {
            let excluded = self.get_property(p, exclusions, atom)?;
            if self.truthy(excluded) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Object environments participate only before the selected declarative
    /// binding. Captured scopes retain their position in the parent chain;
    /// scopes entered by the current activation are its innermost suffix.
    pub fn with_objects_before_binding(&self, caller: &dyn CallerView, atom: Atom) -> Vec<Value> {
        let parent = self.captured_parent_environment(caller);
        let own_dynamic = self
            .own_dynamic_bindings(caller)
            .is_some_and(|bindings| bindings.iter().any(|(candidate, _)| *candidate == atom));
        let named = self.name_binding(caller, atom);
        let local = own_dynamic
            || self.own_static_binding(caller, atom)
            || named.is_some_and(|binding| {
                matches!(
                    binding.location,
                    crate::bytecode::EvalBindingLocation::Local(_)
                )
            });
        let named_owner = self.named_capture_owner(caller, named);
        let boundary = self
            .outer_dynamic_binding(caller, atom)
            .map(|(env, _)| env)
            .or(named_owner)
            .or_else(|| {
                self.outer_environment_binding(parent, atom)
                    .map(|(env, _)| env)
            });
        let (mut objects, inherited_count) =
            self.with_objects_before_boundary(parent, boundary, local);
        let chain = caller.scope_chain(&self.call_stack.with_stack);
        objects.extend_from_slice(&chain[inherited_count.min(chain.len())..]);
        // A lexical declaration inside an active with scope precedes that
        // object environment. Later entered with scopes still precede it.
        let declaration_depth = match named.filter(|_| local || boundary == named_owner) {
            Some(binding) => self.declaration_with_depth(binding, named_owner),
            None => 0,
        };
        objects.drain(..declaration_depth.min(objects.len()));
        objects
    }

    /// Whether the running activation declares `atom` as a static binding that is not a global var.
    fn own_static_binding(&self, caller: &dyn CallerView, atom: Atom) -> bool {
        self.activation_has_static_binding(caller, atom)
            && self
                .activation_binding_slot(caller, atom)
                .is_some_and(|slot| self.global_object_var_atom(caller, slot).is_none())
    }

    /// The with objects of the environments from `parent` outward, innermost first, that come before
    /// `boundary` (a local binding's walk stops there, a non-local one's runs to the end), and the
    /// count of every with object the walk passed.
    fn with_objects_before_boundary(
        &self,
        parent: Value,
        boundary: Option<Value>,
        local: bool,
    ) -> (Vec<Value>, usize) {
        let mut layers = Vec::new();
        let mut inherited_count = 0;
        let mut before_binding = !local;
        let mut environment = parent;
        while let Some(crate::heap::EnvironmentRecord { parent, scope, .. }) =
            self.core.heap.environment(environment)
        {
            let with_objects = scope.with_objects();
            inherited_count += with_objects.len();
            before_binding &= boundary != Some(environment);
            if before_binding && !with_objects.is_empty() {
                layers.push(with_objects);
            }
            environment = *parent;
        }
        let objects = layers
            .into_iter()
            .rev()
            .flatten()
            .copied()
            .collect::<Vec<_>>();
        (objects, inherited_count)
    }

    /// The `with` depth a lexical declaration of `binding` takes: the depth its binding site in
    /// `named_owner` records for the local slot the binding captures, else the binding's own.
    fn declaration_with_depth(
        &self,
        binding: crate::bytecode::EvalBinding,
        named_owner: Option<Value>,
    ) -> usize {
        let owner_depth = named_owner.and_then(|owner| {
            let crate::heap::EnvironmentRecord { function, scope, .. } = self.core.heap.environment(owner)?;
            let pc = &scope.binding_site_pc()?;
            let program = self.program_state.programs.get(super::super::ProgramId::from_raw(scope.program()?))?;
            let metadata = program.function_get(*function as usize)?;
            let site = &metadata.binding_sites[metadata.binding_sites.binary_search_by_key(pc, |site| site.resume_pc).ok()?];
            let crate::bytecode::EvalBindingLocation::Capture { slot, .. } = binding.location else { return None; };
            site.bindings.iter().find(|candidate| {
                matches!(candidate.location, crate::bytecode::EvalBindingLocation::Local(candidate_slot) if candidate_slot == slot)
            }).map(|candidate| candidate.with_depth)
        });
        usize::from(owner_depth.unwrap_or(binding.with_depth))
    }

    pub(super) fn find_with_binding(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        atom: Atom,
    ) -> Result<Option<(Value, Value)>, JsError> {
        // Object environments exist only after some `with` statement was entered.
        if !self.call_stack.with_scope_entered
            || self.atom_class(atom).contains(AtomClass::INTERNAL)
        {
            return Ok(None);
        }
        let objects = self.with_objects_before_binding(self.owner_view(owner), atom);
        self.first_with_binding(p, &objects, atom)
    }

    /// The innermost of the scope chain `objects` (outermost first) that has a binding for
    /// `atom`, with the key it was found by: the one has-binding test over a chain, which a
    /// frame's name lookups (`find_with_binding`) make.
    pub(in crate::vm) fn first_with_binding(
        &mut self,
        p: &ResidualProgram,
        objects: &[Value],
        atom: Atom,
    ) -> Result<Option<(Value, Value)>, JsError> {
        if objects.is_empty() {
            return Ok(None);
        }
        let key = self.core.heap.alloc_string(self.atom_name(atom).into());
        self.with_call_roots(std::iter::once(key).chain(objects.iter().copied()), |vm| {
            for object in objects.iter().rev().copied() {
                if vm.with_binding(p, object, key, atom)? {
                    return Ok(Some((object, key)));
                }
            }
            Ok(None)
        })
    }

    /// `first_with_binding` where no object's test can run guest code, which a window
    /// activation's name lookup (`LaneStack::with_chain`) makes in place: the innermost of
    /// `objects` that has `atom` and its value there, or `Some(None)` where none has it. `None`
    /// before any effect, leaves a chain the shapes alone do not decide (a Proxy, an accessor,
    /// an exotic object) to `first_with_binding`.
    pub fn plain_first_with_binding(
        &self,
        objects: &[Value],
        atom: Atom,
    ) -> Option<Option<(Value, Value)>> {
        for object in objects.iter().rev().copied() {
            if let Some(value) = self.plain_with_binding(object, atom)? {
                return Some(Some((object, value)));
            }
        }
        Some(None)
    }

    /// `with_binding` where neither the has test nor the `@@unscopables` read can run guest
    /// code: the value `atom` has on `object`, `Some(None)` where it has no binding for it.
    /// `None` leaves the object to `with_binding`.
    pub(super) fn plain_with_binding(&self, object: Value, atom: Atom) -> Option<Option<Value>> {
        let key = PropertyKey::string(atom);
        let Some(value) = self.plain_property_lookup(object, key)? else {
            return Some(None);
        };
        let Some(unscopables) = self
            .atom_state
            .well_known_symbols
            .get(WellKnownSymbol::Unscopables)
        else {
            return Some(Some(value));
        };
        let Some(exclusions) =
            self.plain_property_lookup(object, PropertyKey::symbol(unscopables))?
        else {
            return Some(Some(value));
        };
        if !self.is_object_like(exclusions) {
            return Some(Some(value));
        }
        let excluded = self.plain_property_lookup(exclusions, key)?;
        Some(
            excluded
                .is_none_or(|excluded| !self.truthy(excluded))
                .then_some(value),
        )
    }

    pub(in crate::vm) fn store_with_binding(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        atom: Atom,
        value: Value,
        strict: bool,
    ) -> Result<bool, JsError> {
        let Some((object, _)) = self.find_with_binding(p, owner, atom)? else {
            return Ok(false);
        };
        self.set_property_with_program_mode(p, object, atom, value, strict)?;
        Ok(true)
    }

    pub(super) fn get_with_binding_value(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        object: Value,
        key: Value,
        atom: Atom,
    ) -> Result<Value, JsError> {
        if !self.has_property(p, object, key)? {
            let strict = p
                .function(self.owner_view(owner).function() as usize)
                .strict;
            if strict {
                return Err(self.name_not_defined(p, atom));
            }
            return Ok(Value::UNDEFINED);
        }
        self.get_property(p, object, atom)
    }

    #[inline(always)]
    pub(super) fn skip_with_environment_layers(&self, env: Value) -> Option<Value> {
        // With-object and lexical-this wrappers are allocated function-less, and environment
        // clones keep their source's function, so a function's own layer ends the walk before
        // its boxed scope is read.
        match self.core.heap.reachable_environment(env) {
            Some(crate::heap::EnvironmentRecord { function, .. }) if *function == u32::MAX => {
                self.skip_function_less_layers(env)
            }
            _ => Some(env),
        }
    }
}
