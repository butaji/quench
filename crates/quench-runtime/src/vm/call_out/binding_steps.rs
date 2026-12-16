//! The binding steps: the running activation's locals and arguments (`local_step`), and global names
//! (`global_name_step`), by the binding
//! rules of the running activation.

use super::*;
use crate::staged::{Sloppy, Strict, Strictness};

impl Vm {
    /// The step `step` over the running activation's locals at `site`, by its binding rules; `operand` is the
    /// value a store takes or the index an `arguments` element reads. The value it defines, if any: a store
    /// defines the stored value unless it is a sloppy assignment to a function's own name.
    pub fn local_step(
        &mut self,
        p: &ResidualProgram,
        site: CallSite,
        step: LocalStep,
        operand: Option<Value>,
    ) -> Result<Option<Value>, JsError> {
        let (owner, value) = (site.owner, operand.unwrap_or(Value::UNDEFINED));
        match step {
            LocalStep::Load { slot } => self
                .load_local_binding(p, owner, usize::from(slot), None)
                .map(Some),
            LocalStep::Store { slot, initialize } => Ok(self
                .store_env_local(p, owner, usize::from(slot), value, initialize)?
                .then_some(value)),
            LocalStep::ArgumentsLength { slot } => {
                self.owner_arguments_read(p, owner, slot, None).map(Some)
            }
            LocalStep::Argument { slot } => self
                .owner_arguments_read(p, owner, slot, Some(value))
                .map(Some),
            LocalStep::Clone { plan } => self.clone_environment(p, owner, plan).map(|()| None),
            rest => self.local_slot_step(p, owner, rest, value),
        }
    }

    /// The steps over a local slot wherever the activation keeps it: its frame's slots, or the
    /// environment of a captured one.
    fn local_slot_step(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        step: LocalStep,
        value: Value,
    ) -> Result<Option<Value>, JsError> {
        match step {
            LocalStep::Read { slot } => self
                .load_local_binding(p, owner, usize::from(slot), None)
                .map(Some),
            LocalStep::Assign { slot, initialize } => self
                .store_local_value(p, owner, usize::from(slot), Some(initialize), value)
                .map(|()| Some(value)),
            LocalStep::Open { slot } => {
                *self
                    .owner_binding_mut(p, owner, usize::from(slot))
                    .ok_or_else(|| JsError("invalid local slot".into()))? = Value::DELETED;
                Ok(None)
            }
            _ => unreachable!("local_step answers the environment and arguments steps"),
        }
    }

    /// The frame's own clone of its environment by plan `plan`, as the environment-clone row makes it and the
    /// lane's clone did: the frame's environment becomes its iteration copy where a closure captured it.
    fn clone_environment(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        plan: u32,
    ) -> Result<(), JsError> {
        let frame = self.owner_frame(owner).expect("a clone names its frame");
        let body = p.function(self.frames[frame].function as usize);
        let clones = &body.environment_clones;
        let clone = clones
            .get(plan as usize)
            .expect("a clone's plan belongs to the running function");
        self.clone_frame_environment(frame, &clone.fresh, clones.resets(clone))
    }

    /// The length (`key` `None`) or element of the running activation `owner`'s `arguments`
    /// binding in local `slot`. A window whose binding is the unmade marker answers from the
    /// values it kept (`window_kept_argument`); any other binding is the object it holds. An
    /// unmade binding of a frame or record, and a window key its kept values do not hold, take the frame.
    fn owner_arguments_read(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        slot: u16,
        key: Option<Value>,
    ) -> Result<Value, JsError> {
        let binding = self.load_local_binding(p, owner, usize::from(slot), None)?;
        match owner {
            VarOwner::Frame(frame) => self.read_arguments_binding(p, frame, binding, key),
            _ if binding != Value::UNMATERIALIZED_ARGUMENTS => {
                self.arguments_object_read(p, binding, key)
            }
            VarOwner::Window => match self.window_kept_argument(key) {
                Some(value) => Ok(value),
                None => self.own_frame_arguments_read(p, slot, key),
            },
            _ => self.own_frame_arguments_read(p, slot, key),
        }
    }

    /// `owner_arguments_read` by the running function's own frame, where the activation keeps no
    /// arguments the read can answer from.
    fn own_frame_arguments_read(
        &mut self,
        p: &ResidualProgram,
        slot: u16,
        key: Option<Value>,
    ) -> Result<Value, JsError> {
        let frame = self.own_frame();
        self.owner_arguments_read(p, VarOwner::Frame(frame), slot, key)
    }

    /// The length (`key` `None`) or element `key` of a window's `arguments` the marker stands for, from the values
    /// its activation kept after its locals (`EnvironmentWindow::arguments`): `None` where the kept values do not
    /// hold the key.
    fn window_kept_argument(&self, key: Option<Value>) -> Option<Value> {
        let window = self.lane.running_window.as_ref()?;
        let Some(key) = key else {
            return Some(Value::integer(i32::from(window.kept)));
        };
        let index = self.array_index_key(key)?;
        if index >= u32::from(window.kept) {
            return None;
        }
        // SAFETY: the window's locals are followed by the `argc` values the environment entry kept.
        Some(unsafe { *window.locals.add(window.local_count + index as usize) })
    }

    /// The global-name step `name` at `site`, by the binding rules of the running activation; `value` is
    /// the operand a store takes. The value it defines, if any.
    pub fn global_name_step(
        &mut self,
        p: &ResidualProgram,
        site: CallSite,
        name: GlobalName,
        value: Option<Value>,
    ) -> Result<Option<Value>, JsError> {
        let (CallSite { owner, resume, .. }, value) = (site, value.unwrap_or(Value::UNDEFINED));
        #[cfg(any(test, feature = "test-support"))]
        if matches!(name, GlobalName::Write { .. } | GlobalName::Typeof { .. }) {
            counts::bump(&counts::GLOBAL_CALL_OUTS);
        }
        match name {
            // Open activations have no closed host bindings.
            GlobalName::Argument(_) => Ok(None),
            GlobalName::Typeof { atom, site } => self
                .at_binding_site(owner, resume, |vm| {
                    vm.load_name_typeof(p, owner, atom, site)
                })
                .map(Some),
            GlobalName::Load { atom, site } => self
                .at_binding_site(owner, resume, |vm| vm.load_name(p, owner, atom, Some(site)))
                .map(Some),
            GlobalName::LexicalLoad { declaration, site } => self
                .global_lexical_load(p, owner, (declaration, site), resume)
                .map(Some),
            _ => self.global_name_store(p, site, name, value).map(|()| None),
        }
    }

    /// A call's read of the name `atom` through cache `cache` at `site`, by the binding rules of the
    /// running activation: the callee and its `this`.
    pub fn name_call_step(
        &mut self,
        p: &ResidualProgram,
        CallSite { owner, resume, .. }: CallSite,
        (atom, cache): (Atom, u16),
    ) -> Result<(Value, Value), JsError> {
        self.at_binding_site(owner, resume, |vm| {
            vm.load_name_call(p, owner, atom, Some(cache), false)
        })
    }

    /// `global_name_step` of the stores: of `value` to a global name, or to a script-top-level lexical binding.
    fn global_name_store(
        &mut self,
        p: &ResidualProgram,
        CallSite { owner, resume, .. }: CallSite,
        name: GlobalName,
        value: Value,
    ) -> Result<(), JsError> {
        match name {
            GlobalName::Write {
                atom,
                site,
                initialize,
            } => self.at_binding_site(owner, resume, |vm| {
                vm.store_name(p, owner, atom, value, site, initialize)
            }),
            GlobalName::LexicalStore {
                declaration,
                site,
                initialize,
            } => {
                self.global_lexical_store(p, owner, (declaration, site, initialize), value, resume)
            }
            _ => unreachable!("{name:?} is no global name store"),
        }
    }

    /// The store of `value` to environment local `slot` of the activation `owner` names: a `with`
    /// scope's binding first, then the initialization, constant and function-name rules, a global
    /// `var`'s property, and at last the activation's binding. Whether the store
    /// defines the instruction's result: a sloppy assignment to a function's own name does not.
    pub(in crate::vm) fn store_env_local(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        slot: usize,
        value: Value,
        initialize: bool,
    ) -> Result<bool, JsError> {
        let (program, running) = (
            self.owner_view(owner).program(),
            self.owner_view(owner).function(),
        );
        let function = p.function(running as usize);
        let atom = function.local_atoms.get(slot).copied();
        if self.store_with_local(p, owner, function.strict, atom, value)? {
            return Ok(true);
        }
        self.check_local_assignment_initialized(p, owner, slot, initialize)?;
        if let Some(atom) = atom {
            self.refuse_immutable_store(p, function, atom, initialize)?;
        }
        if function.is_self_binding_slot(slot) {
            return self.store_self_binding(p, function);
        }
        if let Some(atom) = self.root_global_var_atom(p, program, running, slot) {
            self.store_global_var_local(p, function.strict, atom, value)?;
            return Ok(true);
        }
        *self
            .owner_binding_mut(p, owner, slot)
            .ok_or_else(|| JsError("invalid local environment".into()))? = value;
        self.mapped_argument_store(p, owner, slot, value);
        Ok(true)
    }

    /// The store of `value` to the `with` scope binding of `atom` under `owner`, when a `with`
    /// object holds it; whether it stored.
    fn store_with_local(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        strict: bool,
        atom: Option<Atom>,
        value: Value,
    ) -> Result<bool, JsError> {
        match atom {
            Some(atom) if strict => self.store_with_binding::<Strict>(p, owner, atom, value),
            Some(atom) => self.store_with_binding::<Sloppy>(p, owner, atom, value),
            None => Ok(false),
        }
    }

    /// The store of `value` to the root program's global `var` `atom`, by the strictness of the store.
    fn store_global_var_local(
        &mut self,
        p: &ResidualProgram,
        strict: bool,
        atom: Atom,
        value: Value,
    ) -> Result<(), JsError> {
        match strict {
            true => self.store_global_var::<Strict>(p, atom, value),
            false => self.store_global_var::<Sloppy>(p, atom, value),
        }
    }

    /// The store to a function's own name binding: an error in strict code, else no store.
    fn store_self_binding(
        &mut self,
        p: &ResidualProgram,
        function: &crate::bytecode::Function,
    ) -> Result<bool, JsError> {
        if function.strict {
            Err(self.expected_error(p, Expected::AssignmentToFunctionNameBinding))
        } else {
            Ok(false)
        }
    }

    /// The refusal of a store to a global immutable binding after its initialization.
    fn refuse_immutable_store(
        &mut self,
        p: &ResidualProgram,
        function: &crate::bytecode::Function,
        atom: Atom,
        initialize: bool,
    ) -> Result<(), JsError> {
        if function.declares_global_immutable(atom) && !initialize {
            return Err(self.expected_error(p, Expected::AssignmentToConstantVariable));
        }
        Ok(())
    }

    /// The store of `value` to the global `var` `atom`, which is the global object's property.
    fn store_global_var<S: Strictness>(
        &mut self,
        p: &ResidualProgram,
        atom: Atom,
        value: Value,
    ) -> Result<(), JsError> {
        let globals = self.realm.globals;
        let written = self.set_property_with_receiver(p, globals, atom, value, globals)?;
        if !written && S::STRICT {
            return Err(self.expected_error(p, Expected::CannotAssignToReadOnlyGlobalBinding));
        }
        Ok(())
    }

    /// The running function's own frame, for the steps that read state only a frame has (its
    /// `arguments` object). A step made beside frameless activations (`in_place_in_lane`) has the
    /// caller's frame innermost: the activations become frames first, as guest code would make them.
    pub(in crate::vm) fn own_frame(&mut self) -> usize {
        self.materialize_deferred_lane();
        self.frames.len() - 1
    }

    /// `action` with `resume` as the activation's binding-site PC, restored after.
    pub(in crate::vm) fn at_binding_site<T>(
        &mut self,
        owner: VarOwner,
        resume: usize,
        action: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let previous = self.replace_binding_site(owner, Some(resume as u32));
        let result = action(self);
        self.replace_binding_site(owner, previous);
        result
    }
}
