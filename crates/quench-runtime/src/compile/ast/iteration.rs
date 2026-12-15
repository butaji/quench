use super::*;
mod closure_finder;
pub(super) use closure_finder::for_loop_may_capture_bindings;
use closure_finder::iteration_may_capture_bindings;

mod abrupt;
mod left;

use left::iteration_key_name;

impl FunctionCompiler<'_, '_> {
    /// The closures that may die with their iteration (`IterationClosureFinder`): in strict code
    /// alone, where no legacy `caller` hands one out.
    pub(super) fn iteration_call_only(&self) -> Option<&StartSet> {
        self.strict.then_some(&self.owner.prototype_unobservable)
    }

    pub(super) fn close_iterator(&mut self, iterator: Register) -> Register {
        // IteratorClose produces a result even when a synchronous caller
        // discards it. Register zero may hold a promoted parameter/local.
        let result = self.reg();
        self.emit(
            Op::IteratorClose,
            result,
            iterator,
            Register::from_raw(0),
            0,
        );
        result
    }

    pub(super) fn for_of_statement(&mut self, item: &ForOfStatement<'_>) {
        self.for_of_statement_labeled(item, None);
    }

    pub(super) fn for_of_statement_labeled(
        &mut self,
        item: &ForOfStatement<'_>,
        label: Option<Atom>,
    ) {
        self.clear_statement_completion();
        if item.r#await && !self.kind.is_async() {
            self.owner
                .reject(item.span, "for-await-of requires an async function");
            return;
        }
        let scoped = self.push_iteration_scope(&item.left);
        let source = self.expression(&item.right);
        let clone_environment = iteration_may_capture_bindings(
            &item.left,
            &item.right,
            &item.body,
            self.iteration_call_only(),
        );
        self.for_iterable(
            &item.left,
            &item.body,
            source,
            item.r#await,
            clone_environment,
            label,
        );
        if scoped {
            self.pop_lexical_scope();
        }
    }

    pub(super) fn for_in_statement(&mut self, item: &ForInStatement<'_>) {
        self.for_in_statement_labeled(item, None);
    }

    /// Binds the initializers of a `var` head, which a `for ... in` statement evaluates before its right side.
    fn bind_var_head_initializers(&mut self, left: &ForStatementLeft<'_>) {
        if let ForStatementLeft::VariableDeclaration(declaration) = left
            && declaration.kind == VariableDeclarationKind::Var
        {
            for item in &declaration.declarations {
                if let Some(initializer) = &item.init {
                    let value = self.initializer_value(initializer, &item.id);
                    self.bind_pattern(&item.id, value);
                }
            }
        }
    }

    pub(super) fn for_in_statement_labeled(
        &mut self,
        item: &ForInStatement<'_>,
        label: Option<Atom>,
    ) {
        self.clear_statement_completion();
        let scoped = self.push_iteration_scope(&item.left);
        self.bind_var_head_initializers(&item.left);
        let object = self.expression(&item.right);
        let state = self.reg();
        self.emit(Op::ForInStart, state, object, Register::from_raw(0), 0);
        let clone_environment = iteration_may_capture_bindings(
            &item.left,
            &item.right,
            &item.body,
            self.iteration_call_only(),
        );
        let listed = match &item.right {
            Expression::Identifier(name) => Some(name.name.as_str()),
            _ => None,
        };
        self.for_in_keys(
            &item.left,
            &item.body,
            (state, listed),
            clone_environment,
            label,
        );
        if scoped {
            self.pop_lexical_scope();
        }
    }

    /// Steps the for-in `state` (`Op::ForInNext`), which yields each snapshot key still an
    /// enumerable property: the snapshot is an internal array no script reaches, so no
    /// iterator protocol runs and no abrupt exit has anything to close.
    fn for_in_keys(
        &mut self,
        left: &ForStatementLeft<'_>,
        body: &Statement<'_>,
        (state, listed): (Register, Option<&str>),
        clone_environment: bool,
        label: Option<Atom>,
    ) {
        let state_atom = self.frame_temporary("for-in-state");
        self.store_atom(state_atom, state);
        let head = self.code.len() as u32;
        let state = self.load_atom(state_atom);
        let key = self.reg();
        let end_edge = self.emit(Op::ForInNext, key, state, Register::from_raw(0), 0);
        self.push_control(ControlKind::Loop, label);
        let cloned = self.iteration_environment_clone(left, clone_environment);
        self.bind_iteration_left(left, key);
        let enumerated = self.push_enumeration(left, listed, state_atom);
        self.iteration_body(body, cloned);
        if enumerated {
            self.enumerations.pop();
        }
        let control = self.controls.pop().unwrap();
        let update = self.code.len() as u32;
        self.patch_edges(&control.continues, update);
        self.emit(
            Op::Jump,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            head,
        );
        let end = self.code.len() as u32;
        self.patch_to(end_edge, end);
        self.patch_edges(&control.breaks, end);
        self.resolve_control_destinations(&control, end, Some(update));
    }

    /// Pushes the enumeration of `o[k]` in the body of `for (k in o)` (`listed` names `o`), read
    /// through the loop's `state` (`Op::GetEnumerated`); true when one was pushed.
    fn push_enumeration(
        &mut self,
        left: &ForStatementLeft<'_>,
        listed: Option<&str>,
        state: Atom,
    ) -> bool {
        let enumeration =
            listed
                .zip(iteration_key_name(left))
                .map(|(object, key)| super::Enumeration {
                    object: object.to_owned(),
                    key: key.to_owned(),
                    state,
                });
        let enumerated = enumeration.is_some();
        self.enumerations.extend(enumeration);
        enumerated
    }

    /// The environment copy each iteration of `left`'s loop takes, when the loop may capture its
    /// lexical bindings (`clone_lexical_environment`).
    fn iteration_environment_clone(
        &mut self,
        left: &ForStatementLeft<'_>,
        clone_environment: bool,
    ) -> Option<usize> {
        (clone_environment
            && matches!(left, ForStatementLeft::VariableDeclaration(declaration)
                if declaration.kind != VariableDeclarationKind::Var))
        .then(|| self.clone_lexical_environment())
        .flatten()
    }

    fn for_iterable(
        &mut self,
        left: &ForStatementLeft<'_>,
        body: &Statement<'_>,
        source: Register,
        await_values: bool,
        clone_environment: bool,
        label: Option<Atom>,
    ) {
        let (iterator_atom, next_method_atom) = self.open_for_of_iterator(source, await_values);
        let head = self.code.len() as u32;
        let step = self.for_of_step(iterator_atom, next_method_atom, left, await_values);
        let control = self.for_of_iteration(left, body, &step, clone_environment, label);
        self.finish_for_of(control, &step, head);
    }

    /// Makes the iterator of `source` (`GetAsyncIterator` when awaiting, else `GetIterator`) and
    /// keeps it and its `next` method in hidden locals, which the locals' atoms name.
    fn open_for_of_iterator(&mut self, source: Register, await_values: bool) -> (Atom, Atom) {
        let iterator_atom = self.frame_temporary("for-of-iterator");
        let iterator = self.reg();
        self.emit(
            if await_values {
                Op::GetAsyncIterator
            } else {
                Op::GetIterator
            },
            iterator,
            source,
            Register::from_raw(0),
            0,
        );
        self.store_atom(iterator_atom, iterator);
        let iterator = self.load_atom(iterator_atom);
        let next_atom = self.owner.atom("next");
        let next_cache = self.owner.cache_site();
        let next_method = self.reg();
        self.emit(
            Op::GetField,
            next_method,
            Register::from_raw(FieldBase::register(iterator).0),
            Register::from_raw(next_cache),
            next_atom.raw(),
        );
        let next_method_atom = self.frame_temporary("for-of-next-method");
        self.store_atom(next_method_atom, next_method);
        (iterator_atom, next_method_atom)
    }

    /// One step of the loop: calls `next` (awaiting its result for `for await`), requires an
    /// object result and reads its `done`, and when the step is not done reads its `value`.
    fn for_of_step(
        &mut self,
        iterator_atom: Atom,
        next_method_atom: Atom,
        left: &ForStatementLeft<'_>,
        await_values: bool,
    ) -> ForOfStep {
        let iterator = self.load_atom(iterator_atom);
        let next_method = self.load_atom(next_method_atom);
        let mut result = self.reg();
        self.emit(Op::Call, result, next_method, iterator, 0);
        if await_values {
            let awaited = self.reg();
            self.emit(Op::Await, awaited, result, Register::from_raw(0), 0);
            result = awaited;
        }
        let pattern_only = u16::from(!await_values && Self::value_only_to_array_pattern(left));
        self.emit(
            Op::RequireIteratorResult,
            Register::from_raw(pattern_only),
            result,
            Register::from_raw(0),
            0,
        );
        let done = self.load_result_field(result, "done");
        let body_edge = self.emit(
            Op::JumpFalse,
            done,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        let end_edge = self.emit(
            Op::Jump,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        self.patch(body_edge);
        let value = self.load_result_field(result, "value");
        ForOfStep {
            iterator_atom,
            iterator,
            done,
            value,
            await_values,
            end_edge,
        }
    }

    /// Reads the field `name` of the iterator result in `result` into a fresh register.
    fn load_result_field(&mut self, result: Register, name: &str) -> Register {
        let dst = self.reg();
        let atom = self.owner.atom(name);
        let cache = self.owner.cache_site();
        self.emit(
            Op::GetField,
            dst,
            Register::from_raw(FieldBase::register(result).0),
            Register::from_raw(cache),
            atom.raw(),
        );
        dst
    }

    /// The body of one iteration, bound to the step's value, under the iterator cleanup record
    /// that covers it and, for a `using` head, its disposal. Returns the loop's control target.
    fn for_of_iteration(
        &mut self,
        left: &ForStatementLeft<'_>,
        body: &Statement<'_>,
        step: &ForOfStep,
        clone_environment: bool,
        label: Option<Atom>,
    ) -> ControlTarget {
        let iteration_body_start = self.code.len() as u32;
        self.emit(
            Op::IteratorCleanupPush,
            step.iterator,
            step.done,
            Register::from_raw(0),
            0,
        );
        self.iterations.closures.push(IteratorClosure {
            iterator: step.iterator_atom,
            asynchronous: step.await_values,
            control_depth: self.controls.len(),
        });
        self.push_control(ControlKind::Loop, label);
        let disposal_error = self.open_for_of_disposal(left);
        let cloned = self.iteration_environment_clone(left, clone_environment);
        // The iterator cleanup record reads `iterator` and `done` until the body ends.
        self.with_registers_held(|compiler| {
            compiler.bind_iteration_left(left, step.value);
            compiler.iteration_body(body, cloned);
        });
        if let Some(error) = disposal_error {
            self.close_for_of_disposal(error, iteration_body_start);
        }
        let iteration_body_end = self.code.len() as u32;
        self.emit_iterator_close_on_abrupt(
            step.iterator_atom,
            iteration_body_start,
            iteration_body_end,
            step.await_values,
        );
        self.iterations.closures.pop();
        self.controls.pop().unwrap()
    }

    /// Opens the disposal scope and context of a `using` loop head, returning the hidden local
    /// its error is caught in; `None` for any other head.
    fn open_for_of_disposal(&mut self, left: &ForStatementLeft<'_>) -> Option<Atom> {
        let using = matches!(left, ForStatementLeft::VariableDeclaration(declaration)
            if super::disposal::disposes(declaration.kind));
        using.then(|| {
            self.push_disposal_scope();
            self.push_disposal_context();
            self.frame_temporary("for-of-using-error")
        })
    }

    /// Ends the disposal of a `using` loop body that began at `start`, whose error is in `error`.
    fn close_for_of_disposal(&mut self, error: Atom, start: u32) {
        let end = self.code.len() as u32;
        let context = self
            .pending
            .finally_contexts
            .pop()
            .expect("iteration disposal context");
        self.emit_disposal_scope_exit(start, end, error, Some(context));
        self.pop_disposal_scope();
    }

    /// The loop's exits: continues and the normal end run the iteration cleanup, breaks run the
    /// break cleanup and close the iterator, and the step jumps back to `head`.
    fn finish_for_of(&mut self, control: ControlTarget, step: &ForOfStep, head: u32) {
        let iteration_cleanup = self.code.len() as u32;
        self.patch_edges(&control.continues, iteration_cleanup);
        self.emit(
            Op::IteratorCleanupPop,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        let skip_break_cleanup = self.emit(
            Op::Jump,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        let break_cleanup = self.code.len() as u32;
        self.patch_edges(&control.breaks, break_cleanup);
        self.emit(
            Op::IteratorCleanupPop,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        let break_close = self.emit(
            Op::Jump,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        let update = self.code.len() as u32;
        self.resolve_control_destinations(&control, break_cleanup, Some(iteration_cleanup));
        self.patch_instruction(skip_break_cleanup, update);
        self.emit(
            Op::Jump,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            head,
        );
        let close = self.code.len() as u32;
        self.patch_instruction(break_close, close);
        let iterator = self.load_atom(step.iterator_atom);
        let close_fn = self.load_name(crate::bytecode::ITERATOR_CLOSE_BINDING);
        let ignored = self.reg();
        self.emit(Op::Call, ignored, close_fn, iterator, 0);
        if step.await_values {
            let awaited = self.reg();
            self.emit(Op::Await, awaited, ignored, Register::from_raw(0), 0);
        }
        let end = self.code.len() as u32;
        self.patch_to(step.end_edge, end);
    }
}

/// One step of a `for (... of ...)` loop: the iterator and its `done` and `value` registers, and
/// the edge that leaves the loop once the iterator is done.
struct ForOfStep {
    iterator_atom: Atom,
    iterator: Register,
    done: Register,
    value: Register,
    await_values: bool,
    end_edge: usize,
}
