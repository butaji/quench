//! The host's side of the by-name, environment, string and iteration-cleanup call-out rows (`staged::protocol_values`): each step runs
//! the interpreter's own helper for its opcode.
use super::*;
use crate::staged::protocol_values::ValueStep;

impl Vm {
    /// The by-name, environment, string and iteration-cleanup `step` of its operand values (`first` is the first operand register's
    /// value, `second` the second's): the value it defines, if any.
    pub(super) fn value_step(
        &mut self,
        p: &ResidualProgram,
        site: super::call_out::CallSite,
        step: ValueStep,
        first: Option<Value>,
        second: Option<Value>,
    ) -> Result<Option<Value>, JsError> {
        let operand = second.unwrap_or(Value::UNDEFINED);
        match step {
            ValueStep::ResolveName { .. } | ValueStep::DeleteName { .. } => {
                self.name_binding_step(p, site, step).map(Some)
            }
            ValueStep::IteratorCleanupPush { .. } | ValueStep::IteratorCleanupPop => {
                self.iterator_cleanup_step(step).map(|()| None)
            }
            ValueStep::LoadResolvedName { atom, strict } => {
                self.load_resolved_name(p, operand, atom, strict).map(Some)
            }
            ValueStep::StoreResolvedName { atom, strict } => {
                let value = first.unwrap_or(Value::UNDEFINED);
                self.store_resolved_name(p, operand, atom, value, strict)?;
                Ok(None)
            }
            ValueStep::CloneEnv { plan } => self.clone_env_step(p, plan).map(|()| None),
            ValueStep::GetAsyncIterator => self.get_async_iterator(p, operand).map(Some),
            ValueStep::RequireIteratorResult => {
                self.require_iterator_result(p, operand)?;
                Ok(None)
            }
            ValueStep::StringConcat { .. } | ValueStep::StringCaseIndex { .. } => {
                self.string_value_step(p, step, operand).map(Some)
            }
        }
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
                    .constants(self.call_stack.frames[f].program)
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
            .function(self.call_stack.frames[f].function as usize)
            .environment_clones;
        let plan = &clones[plan];
        self.clone_frame_environment(f, &plan.fresh, clones.resets(plan))
    }

    /// The running frame's iterator cleanup stack after an `IteratorCleanupPush` or `IteratorCleanupPop` `step`, as the
    /// interpreter's arms edit it; a pop of an empty stack is the interpreter's underflow error.
    fn iterator_cleanup_step(&mut self, step: ValueStep) -> Result<(), JsError> {
        let f = self.own_frame();
        match step {
            ValueStep::IteratorCleanupPush { iterator, done } => self.call_stack.frames[f]
                .active_iterators
                .push(ActiveIterator { iterator, done }),
            ValueStep::IteratorCleanupPop => {
                self.call_stack.frames[f]
                    .active_iterators
                    .pop()
                    .ok_or_else(|| JsError("iterator cleanup stack underflow".into()))?;
            }
            _ => unreachable!("only the iterator cleanup steps edit the cleanup stack"),
        }
        Ok(())
    }
}
