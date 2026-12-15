use super::*;
use std::ops::Range;

mod abrupt_paths;

/// A protected range of a `try` statement's code: its bounds, the edge that leaves it and the
/// iterator ranges it excludes from closing.
struct ProtectedBlock {
    start: u32,
    end: u32,
    exit: usize,
    close_exclusions: Vec<(u32, u32)>,
}

impl FunctionCompiler<'_, '_> {
    pub(super) fn push_finally_context(&mut self, return_atom: Atom) {
        self.pending.finally_contexts.push(FinallyContext {
            control_depth: self.controls.len(),
            iterator_depth: self.iterations.closures.len(),
            return_atom,
            return_edges: vec![],
            abrupt_edges: vec![],
        });
    }

    pub(super) fn try_statement(&mut self, item: &TryStatement<'_>) {
        if let Some(finalizer) = &item.finalizer {
            if let Some(handler) = &item.handler {
                self.try_catch_finally_statement(item, handler, finalizer);
            } else {
                self.try_finally_statement(item, finalizer);
            }
            return;
        }
        let Some(handler) = &item.handler else {
            self.owner
                .reject(item.span, "try without catch is unsupported");
            return;
        };
        self.clear_statement_completion();
        let (slot, binding) = self.catch_slot(handler);
        let start = self.code.len() as u32;
        let close_exclusions = self.exclusion_scope(
            |this| this.scoped_statements(&item.block.body),
            "try catch exclusion scope",
        );
        let end = self.code.len() as u32;
        let skip = self.emit(
            Op::Jump,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        let target = self.code.len() as u32;
        self.push_catch_handlers(start, end, &close_exclusions, target, slot);
        self.clear_statement_completion();
        self.initialize_inactive_catch_aliases(handler);
        self.push_catch_binding(handler, binding);
        self.bind_catch_parameter(handler, binding);
        self.scoped_statements(&handler.body.body);
        self.pop_lexical_scope();
        self.patch(skip);
    }

    fn try_finally_statement(&mut self, item: &TryStatement<'_>, finalizer: &BlockStatement<'_>) {
        self.clear_statement_completion();
        let error_atom = self.frame_temporary("finally-error");
        let return_atom = self.frame_temporary("finally-return");
        self.push_finally_context(return_atom);
        let start = self.code.len() as u32;
        let close_exclusions = self.exclusion_scope(
            |this| this.scoped_statements(&item.block.body),
            "try finally exclusion scope",
        );
        let context = self
            .pending
            .finally_contexts
            .pop()
            .expect("try body finally context");
        let end = self.code.len() as u32;
        let (normal_exit, exceptional_target) = self.emit_finally_copies(finalizer, error_atom);
        let (return_target, return_slot) = self.finally_exits(&context, finalizer, return_atom);
        let end_target = self.code.len() as u32;
        self.patch_to(normal_exit, end_target);
        let error_slot = self.local_slot(error_atom);
        let with_depth = self.with_depth;
        self.push_handlers_excluding(start, end, &close_exclusions, |start, end| {
            crate::bytecode::Handler {
                start,
                end,
                target: exceptional_target,
                slot: error_slot.map(crate::bytecode::ThrownValueSlot::Local),
                return_target,
                return_slot,
                with_depth,
            }
        });
        self.push_close_finalizer_handlers(finalizer, error_atom, &close_exclusions);
    }

    fn try_catch_finally_statement(
        &mut self,
        item: &TryStatement<'_>,
        handler: &CatchClause<'_>,
        finalizer: &BlockStatement<'_>,
    ) {
        self.clear_statement_completion();
        let (catch_slot, binding) = self.catch_slot(handler);
        let error_atom = self.frame_temporary("finally-error");
        let return_atom = self.frame_temporary("finally-return");
        self.push_finally_context(return_atom);
        let (body, body_handlers) = self.try_block_under_catch(item, catch_slot);
        let catch = self.catch_block(handler, binding);
        let context = self
            .pending
            .finally_contexts
            .pop()
            .expect("try body finally context");
        let finalizer_target = self.code.len() as u32;
        let (normal_exit, exceptional_target) = self.emit_finally_copies(finalizer, error_atom);
        let (return_target, return_slot) = self.finally_exits(&context, finalizer, return_atom);
        self.link_body_returns(body_handlers, (return_target, return_slot));
        self.patch_to(body.exit, finalizer_target);
        self.patch_to(catch.exit, finalizer_target);
        let end_target = self.code.len() as u32;
        self.patch_to(normal_exit, end_target);
        self.push_catch_finally_handlers(
            &catch,
            exceptional_target,
            error_atom,
            (return_target, return_slot),
        );
        let close_ranges = body
            .close_exclusions
            .iter()
            .chain(&catch.close_exclusions)
            .copied()
            .collect::<Vec<_>>();
        self.push_close_finalizer_handlers(finalizer, error_atom, &close_ranges);
    }

    /// The protected `try` block of a `try ... catch ... finally`, whose exceptions the catch clause
    /// handles, with the handlers it pushed.
    fn try_block_under_catch(
        &mut self,
        item: &TryStatement<'_>,
        catch_slot: Option<u16>,
    ) -> (ProtectedBlock, Range<usize>) {
        let start = self.code.len() as u32;
        let close_exclusions = self.exclusion_scope(
            |this| this.scoped_statements(&item.block.body),
            "try finally exclusion scope",
        );
        let end = self.code.len() as u32;
        let exit = self.emit(
            Op::Jump,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        let catch_target = self.code.len() as u32;
        let handlers_start = self.records.handlers.len();
        self.push_catch_handlers(start, end, &close_exclusions, catch_target, catch_slot);
        let block = ProtectedBlock {
            start,
            end,
            exit,
            close_exclusions,
        };
        (block, handlers_start..self.records.handlers.len())
    }

    /// The `catch` clause of a `try ... catch ... finally`: its body is protected by the finalizer
    /// alone, and it leaves through its exit edge to the finalizer.
    fn catch_block(&mut self, handler: &CatchClause<'_>, binding: Option<Atom>) -> ProtectedBlock {
        self.clear_statement_completion();
        self.initialize_inactive_catch_aliases(handler);
        self.push_catch_binding(handler, binding);
        self.bind_catch_parameter(handler, binding);
        let start = self.code.len() as u32;
        let close_exclusions = self.exclusion_scope(
            |this| this.scoped_statements(&handler.body.body),
            "catch finally exclusion scope",
        );
        self.pop_lexical_scope();
        let end = self.code.len() as u32;
        let exit = self.emit(
            Op::Jump,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        ProtectedBlock {
            start,
            end,
            exit,
            close_exclusions,
        }
    }

    /// Gives the handlers that `try` block pushed (`handlers`) the return path of the finally
    /// context, which a generator's `return()` resumed inside them takes.
    fn link_body_returns(
        &mut self,
        handlers: Range<usize>,
        (return_target, return_slot): (Option<u32>, Option<u16>),
    ) {
        for body_handler in &mut self.records.handlers[handlers] {
            body_handler.return_target = return_target;
            body_handler.return_slot = return_slot;
        }
    }

    /// Pushes the handlers of a `catch` clause's code: a throw enters the finalizer at
    /// `exceptional_target` with the error in `error_atom`, then takes the return path.
    fn push_catch_finally_handlers(
        &mut self,
        catch: &ProtectedBlock,
        exceptional_target: u32,
        error_atom: Atom,
        (return_target, return_slot): (Option<u32>, Option<u16>),
    ) {
        let error_slot = self.local_slot(error_atom);
        let with_depth = self.with_depth;
        self.push_handlers_excluding(
            catch.start,
            catch.end,
            &catch.close_exclusions,
            |start, end| crate::bytecode::Handler {
                start,
                end,
                target: exceptional_target,
                slot: error_slot.map(crate::bytecode::ThrownValueSlot::Local),
                return_target,
                return_slot,
                with_depth,
            },
        );
    }

    /// The copies of `finalizer` that run on normal completion and on a throw, which rethrows
    /// the error in `error_atom`. Returns the normal copy's exit edge and the throw's target.
    fn emit_finally_copies(
        &mut self,
        finalizer: &BlockStatement<'_>,
        error_atom: Atom,
    ) -> (usize, u32) {
        self.scoped_finalizer_statements(&finalizer.body);
        let normal_exit = self.emit(
            Op::Jump,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        let exceptional_target = self.code.len() as u32;
        self.scoped_finalizer_statements(&finalizer.body);
        let error = self.load_atom(error_atom);
        self.emit(
            Op::Throw,
            error,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        (normal_exit, exceptional_target)
    }

    /// The exits a `try` with `finalizer` takes around its finally context: a `return` through the
    /// finalizer, and the abrupt jumps out of the protected blocks. Returns the return path and its
    /// slot for the handlers (`resumed_return`).
    fn finally_exits(
        &mut self,
        context: &FinallyContext,
        finalizer: &BlockStatement<'_>,
        return_atom: Atom,
    ) -> (Option<u32>, Option<u16>) {
        let return_target = self.finally_return_path(context, finalizer, return_atom);
        self.emit_abrupt_paths(context, finalizer.span, |this| {
            this.scoped_finalizer_statements(&finalizer.body)
        });
        self.resumed_return(return_target, return_atom)
    }

    /// Pushes the handler of an abrupt completion's iterator-close finalizer over `exclusions`,
    /// when there are any: the finalizer closes the iterator and rethrows `error_atom`.
    fn push_close_finalizer_handlers(
        &mut self,
        finalizer: &BlockStatement<'_>,
        error_atom: Atom,
        exclusions: &[(u32, u32)],
    ) {
        if !exclusions.is_empty() {
            let (target, _) = self.append_iterator_close_finalizer(finalizer, error_atom);
            self.push_iterator_close_finally_handlers(exclusions, target, error_atom);
        }
    }

    /// Runs `body` in a new iterator-close exclusion scope, returning the ranges it excluded.
    fn exclusion_scope(&mut self, body: impl FnOnce(&mut Self), scope: &str) -> Vec<(u32, u32)> {
        self.iterations.close_exclusions.push(vec![]);
        body(self);
        self.iterations.close_exclusions.pop().expect(scope)
    }

    /// Pushes the handler of a `catch` over `start..end`, which enters `target` with the thrown
    /// value in `slot`, except inside `exclusions`.
    fn push_catch_handlers(
        &mut self,
        start: u32,
        end: u32,
        exclusions: &[(u32, u32)],
        target: u32,
        slot: Option<u16>,
    ) {
        let with_depth = self.with_depth;
        self.push_handlers_excluding(start, end, exclusions, |start, end| {
            crate::bytecode::Handler {
                start,
                end,
                target,
                slot: slot.map(crate::bytecode::ThrownValueSlot::Local),
                return_target: None,
                return_slot: None,
                with_depth,
            }
        });
    }

    /// The path a `return` takes out of a `try` (or its `catch`) through `finalizer`: the
    /// finalizer, then a return of the value the `return` left in `return_atom`'s local.
    /// The protected blocks' own returns (`FinallyContext::return_edges`) reach it, and so
    /// does a generator's `return()` resumed inside them (`Handler::return_target`); any
    /// other body never takes it, so it is not emitted, and its unreachable read of the
    /// hidden local does not keep the body's locals in a frame (`CallPlan::addresses_locals`).
    /// Only a generator's handlers name the path and its slot (`resumed_return`).
    fn finally_return_path(
        &mut self,
        context: &FinallyContext,
        finalizer: &BlockStatement<'_>,
        return_atom: Atom,
    ) -> Option<u32> {
        if context.return_edges.is_empty() && !self.kind.is_generator() {
            return None;
        }
        let return_target = self.code.len() as u32;
        self.scoped_finalizer_statements(&finalizer.body);
        let return_value = self.load_atom(return_atom);
        self.emit_return(return_value);
        self.iterations
            .close_ranges
            .push((return_target, self.code.len() as u32));
        self.patch_edges(&context.return_edges, return_target);
        Some(return_target)
    }

    /// The return path and completion slot a handler names: a generator resumed with
    /// `return()` inside the protected blocks enters the path with its value in the slot
    /// (`Handler::return_target`). Any other body reaches the path only through its own
    /// returns' jumps, so its handlers name neither, and the slot stays a plain local that
    /// may move into a register (`frame_registers::promote`, which keeps named slots).
    fn resumed_return(
        &self,
        return_target: Option<u32>,
        return_atom: Atom,
    ) -> (Option<u32>, Option<u16>) {
        let return_target = return_target.filter(|_| self.kind.is_generator());
        (
            return_target,
            return_target.and_then(|_| self.local_slot(return_atom)),
        )
    }

    fn append_iterator_close_finalizer(
        &mut self,
        finalizer: &BlockStatement<'_>,
        error_atom: Atom,
    ) -> (u32, u32) {
        let skip = self.emit(
            Op::Jump,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        let start = self.code.len() as u32;
        self.scoped_finalizer_statements(&finalizer.body);
        let error = self.load_atom(error_atom);
        self.emit(
            Op::Throw,
            error,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        let end = self.code.len() as u32;
        self.patch_to(skip, end);
        self.iterations.close_ranges.push((start, end));
        (start, end)
    }

    pub(super) fn push_handlers_excluding(
        &mut self,
        start: u32,
        end: u32,
        exclusions: &[(u32, u32)],
        mut handler: impl FnMut(u32, u32) -> crate::bytecode::Handler,
    ) {
        let mut range_start = start;
        for (excluded_start, excluded_end) in exclusions {
            if range_start < *excluded_start {
                self.records
                    .handlers
                    .push(handler(range_start, *excluded_start));
            }
            range_start = *excluded_end;
        }
        if range_start < end {
            self.records.handlers.push(handler(range_start, end));
        }
    }

    fn push_iterator_close_finally_handlers(
        &mut self,
        exclusions: &[(u32, u32)],
        target: u32,
        error_atom: Atom,
    ) {
        for (start, end) in exclusions {
            self.records.handlers.push(crate::bytecode::Handler {
                start: *start,
                end: *end,
                target,
                slot: self
                    .local_slot(error_atom)
                    .map(crate::bytecode::ThrownValueSlot::Local),
                return_target: None,
                return_slot: None,
                with_depth: self.with_depth,
            });
        }
    }

    fn bind_catch_parameter(&mut self, handler: &CatchClause<'_>, binding: Option<Atom>) {
        if let Some(atom) = binding {
            let value = self.load_atom(atom);
            let parameter = handler.param.as_ref().unwrap();
            self.bind_pattern(&parameter.pattern, value);
        }
    }

    fn initialize_inactive_catch_aliases(&mut self, handler: &CatchClause<'_>) {
        let Some(parameter) = &handler.param else {
            return;
        };
        let mut names = Vec::new();
        super::super::early::collect_pattern_names(&parameter.pattern, &mut names);
        for name in names {
            let atom = self.owner.atom(&name);
            if self.function_scope.contains(atom.index()) {
                continue;
            }
            if let Some(slot) = self.local_slot(atom) {
                self.emit(
                    Op::InitializeTdz,
                    Register::from_raw(0),
                    Register::from_raw(0),
                    Register::from_raw(0),
                    u32::from(slot),
                );
            }
        }
    }

    fn scoped_finalizer_statements(&mut self, body: &[Statement<'_>]) {
        let previous = self.statement_completion;
        let target = match previous {
            StatementCompletion::Track(target) | StatementCompletion::Suppress(target) => target,
            StatementCompletion::Finally { current, .. } => current,
            StatementCompletion::Ignored => {
                self.scoped_statements_without_completion(body);
                return;
            }
        };
        let completion = self.reg();
        let undefined = self.literal(Constant::Undefined);
        self.emit(Op::Move, completion, undefined, Register::from_raw(0), 0);
        self.statement_completion = StatementCompletion::Finally {
            current: completion,
            target,
        };
        self.scoped_statements(body);
        self.statement_completion = previous;
    }

    pub(super) fn record_finalizer_abrupt_completion(&mut self) {
        if let StatementCompletion::Finally { current, target } = self.statement_completion {
            self.emit(Op::Move, target, current, Register::from_raw(0), 0);
        }
    }

    fn catch_slot(&mut self, handler: &CatchClause<'_>) -> (Option<u16>, Option<Atom>) {
        match &handler.param {
            Some(parameter)
                if matches!(&parameter.pattern, BindingPattern::BindingIdentifier(_)) =>
            {
                let BindingPattern::BindingIdentifier(_) = &parameter.pattern else {
                    unreachable!()
                };
                let binding = self.frame_temporary("catch-binding");
                (self.local_slot(binding), Some(binding))
            }
            None => (None, None),
            Some(_) => {
                let atom = self.frame_temporary("catch");
                (self.local_slot(atom), Some(atom))
            }
        }
    }

    pub(super) fn local_slot(&self, atom: Atom) -> Option<u16> {
        self.regs.local_slots.get(&atom).copied()
    }
}
