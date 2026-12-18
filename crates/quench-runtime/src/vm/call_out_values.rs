//! The host's side of the by-name, environment, string and iteration-cleanup call-out rows (`staged::protocol_values`): each step runs
//! the interpreter's own helper for its opcode.
use super::*;
use crate::bytecode::{IteratorWindow, Register, RegisterWindow};
use crate::staged::protocol_values::ValueStep;
use crate::staged::{Sloppy, Strict};

impl Vm {
    /// The by-name, environment, string and iteration-cleanup `step` of its operand values (`first` is the first operand register's
    /// value, `second` the second's): the value it defines, if any.
    #[inline(never)]
    pub(super) fn value_step(
        &mut self,
        p: &ResidualProgram,
        site: super::call_out::CallSite,
        step: ValueStep,
        first: Option<Value>,
        second: Option<Value>,
    ) -> Result<Option<Value>, JsError> {
        let operand = second.unwrap_or(Value::UNDEFINED);
        let first = first.unwrap_or(Value::UNDEFINED);
        match step {
            ValueStep::ResolveName { .. } | ValueStep::DeleteName { .. } => {
                self.name_binding_step(p, site, step).map(Some)
            }
            ValueStep::LoadResolvedName { atom, strict } => {
                self.load_resolved_name(p, operand, atom, strict).map(Some)
            }
            ValueStep::StoreResolvedName { atom, strict } => {
                self.store_resolved_step(p, operand, atom, first, strict).map(|()| None)
            }
            ValueStep::CloneEnv { plan } => self.clone_env_step(p, plan).map(|()| None),
            ValueStep::CloseScope { window } => {
                self.close_scope_step(p, window, first).map(|()| None)
            }
            _ => self.iteration_value_step(p, step, operand),
        }
    }

    /// The iteration, string and iterator-call `step` of its operand values: the value it defines, if any.
    fn iteration_value_step(&mut self, p: &ResidualProgram, step: ValueStep, operand: Value) -> Result<Option<Value>, JsError> {
        match step {
            ValueStep::IteratorCleanupPush { .. } | ValueStep::IteratorCleanupPop => {
                self.iterator_cleanup_step(step).map(|()| None)
            }
            ValueStep::GetAsyncIterator => self.get_async_iterator(p, operand).map(Some),
            ValueStep::RequireIteratorResult => self.require_iterator_result(p, operand).map(|()| None),
            ValueStep::StringConcat { .. } | ValueStep::StringCaseIndex { .. } => {
                self.string_value_step(p, step, operand).map(Some)
            }
            ValueStep::IteratorCall { base, count } => {
                self.iterator_call_step(p, base, count).map(|()| None)
            }
            _ => unreachable!("`value_step` lists the other value steps"),
        }
    }

    /// The store of `value` to the resolved name `atom` of the object `object`, by the strictness
    /// of the store.
    fn store_resolved_step(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        value: Value,
        strict: bool,
    ) -> Result<(), JsError> {
        match strict {
            true => self.store_resolved_name::<Strict>(p, object, atom, value),
            false => self.store_resolved_name::<Sloppy>(p, object, atom, value),
        }
    }

    /// `IteratorCall` of the running frame's window at `base`: the `next` there called with the state and the
    /// control at `base + 1` and `base + 2`, its results written from `base + 4`, `count` of them, nil past the last.
    fn iterator_call_step(
        &mut self,
        p: &ResidualProgram,
        base: Register,
        count: u16,
    ) -> Result<(), JsError> {
        let owner = VarOwner::Frame(self.own_frame());
        let window = IteratorWindow::from_validated(base, count);
        let [next, state, control] = window.inputs().map(|reg| self.owner_register(owner, reg));
        let first = self.call_value(p, next, Value::UNDEFINED, &[state, control])?;
        let extra = self.take_extra_returns();
        let mut results = std::iter::once(first).chain(extra);
        for target in window.results().registers() {
            let value = results.next().unwrap_or(Value::UNDEFINED);
            self.set_owner_register(owner, target, value);
        }
        Ok(())
    }

    /// `CloseScope` of the running frame's window with error `err`: `__close(value, err)` on each of its values
    /// from the last register back, skipping nil and false.
    fn close_scope_step(
        &mut self,
        p: &ResidualProgram,
        window: RegisterWindow,
        err: Value,
    ) -> Result<(), JsError> {
        let owner = VarOwner::Frame(self.own_frame());
        for offset in (0..window.count).rev() {
            let value = self.owner_register(owner, window.base.offset(offset));
            if value.is_undefined() || value.is_null() || value.as_bool() == Some(false) {
                continue;
            }
            self.close_value(p, value, err)?;
        }
        Ok(())
    }

    /// Calls the `__close` metamethod of `value` with `(value, err)`; a value that has none raises.
    fn close_value(&mut self, p: &ResidualProgram, value: Value, err: Value) -> Result<(), JsError> {
        let atom = crate::vm::static_atoms::static_atom!("__close");
        let hook = match self.get_meta_descriptor(value) {
            Some(meta) => self.get_property(p, meta, atom)?,
            None => Value::UNDEFINED,
        };
        if hook.is_undefined() || hook.is_null() {
            return Err(self.non_closable_error());
        }
        self.call_value(p, hook, Value::UNDEFINED, &[value, err]).map(drop)
    }

    /// The error a `CloseScope` over a value with no `__close` raises: a thrown string, as the host's close raised it.
    fn non_closable_error(&mut self) -> JsError {
        const MESSAGE: &str = "variable got a non-closable value";
        let text = self.heap.alloc_string(JsString::from_text(MESSAGE));
        JsError::thrown(text, MESSAGE.into())
    }

    /// The by-name `step` (`ResolveName` or `DeleteName`) at the running frame's binding site.
    fn name_binding_step(
        &mut self,
        p: &ResidualProgram,
        site: super::call_out::CallSite,
        step: ValueStep,
    ) -> Result<Value, JsError> {
        match step {
            ValueStep::ResolveName { atom, strict } => {
                self.at_binding_site(site.owner, site.resume, |vm| {
                    vm.resolve_name(p, site.owner, atom, strict)
                })
            }
            ValueStep::DeleteName { atom } => self.at_binding_site(site.owner, site.resume, |vm| {
                vm.delete_name(p, site.owner, atom)
            }),
            _ => unreachable!("only the by-name steps resolve or delete a name"),
        }
    }

    /// The string `step` (`StringConcat` or `StringCaseIndex`) of the running frame, over the operand `operand`.
    fn string_value_step(
        &mut self,
        p: &ResidualProgram,
        step: ValueStep,
        operand: Value,
    ) -> Result<Value, JsError> {
        let f = self.own_frame();
        match step {
            ValueStep::StringConcat { window } => self.frame_string_concat(p, f, window),
            ValueStep::StringCaseIndex { start, count } => {
                let cases = self
                    .programs
                    .constants(self.frames[f].program)
                    .get(start..start + usize::from(count))
                    .ok_or_else(|| {
                        JsError::validation("switch cases are outside program".into())
                    })?;
                let index = self.string_case_index(operand, cases);
                Ok(Value::integer(index as i32))
            }
            _ => unreachable!("only the string steps concatenate or index a case"),
        }
    }

    /// The running frame's environment clone `plan`, as the `CloneEnv` step makes it.
    fn clone_env_step(&mut self, p: &ResidualProgram, plan: usize) -> Result<(), JsError> {
        let f = self.own_frame();
        let clones = &p
            .function(self.frames[f].function as usize)
            .environment_clones;
        let plan = &clones[plan];
        self.clone_frame_environment(f, &plan.fresh, clones.resets(plan))
    }

    /// The running frame's iterator cleanup stack after an `IteratorCleanupPush` or `IteratorCleanupPop` `step`, as the
    /// interpreter's arms edit it; a pop of an empty stack is the interpreter's underflow error.
    fn iterator_cleanup_step(&mut self, step: ValueStep) -> Result<(), JsError> {
        let f = self.own_frame();
        match step {
            ValueStep::IteratorCleanupPush { iterator, done } => self.frames[f]
                .active_iterators
                .push(ActiveIterator { iterator, done }),
            ValueStep::IteratorCleanupPop => {
                self.frames[f]
                    .active_iterators
                    .pop()
                    .ok_or_else(|| JsError("iterator cleanup stack underflow".into()))?;
            }
            _ => unreachable!("only the iterator cleanup steps edit the cleanup stack"),
        }
        Ok(())
    }
}
