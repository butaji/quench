use super::*;

impl FunctionCompiler<'_, '_> {
    /// Closes the loop's iterator, held in the local `iterator`, awaiting the close when the
    /// loop's values are awaited.
    pub(super) fn close_loop_iterator(&mut self, iterator: Atom, await_values: bool) {
        let close_iterator = self.load_atom(iterator);
        let close_result = self.close_iterator(close_iterator);
        if await_values {
            let awaited = self.reg();
            self.emit(Op::Await, awaited, close_result, 0, 0);
        }
    }

    pub(super) fn emit_iterator_close_on_abrupt(
        &mut self,
        iterator: Atom,
        start: u32,
        end: u32,
        await_values: bool,
    ) {
        let error = self.hidden_local("\0quench:for-of-body-error");
        let skip_cleanup = self.emit(Op::Jump, 0, 0, 0, 0);
        let cleanup = self.code.len() as u32;
        let exclusions = self
            .iterator_close_ranges
            .iter()
            .copied()
            .filter(|(excluded_start, excluded_end)| {
                start <= *excluded_start && *excluded_end <= end
            })
            .collect::<Vec<_>>();
        let slot = self.local_slot(error);
        let with_depth = self.with_depth;

        self.emit(Op::IteratorCleanupPop, 0, 0, 0, 0);
        self.close_loop_iterator(iterator, await_values);
        let close_end = self.code.len() as u32;
        let close_ok = self.emit(Op::Jump, 0, 0, 0, 0);
        let close_error = self.code.len() as u32;
        let ignored_error = self.hidden_local("\0quench:for-of-close-error");
        self.handlers.push(crate::bytecode::Handler {
            start: cleanup,
            end: close_end,
            target: close_error,
            slot: self
                .local_slot(ignored_error)
                .map(crate::bytecode::ThrownValueSlot::Local),
            return_target: None,
            return_slot: None,
            with_depth: self.with_depth,
        });

        let original_error = self.load_atom(error);
        self.emit(Op::Throw, original_error, 0, 0, 0);
        let (return_target, return_slot) = if self.generator {
            let return_atom = self.hidden_local("\0quench:for-of-body-return");
            let return_target = self.code.len() as u32;
            self.emit(Op::IteratorCleanupPop, 0, 0, 0, 0);
            self.close_loop_iterator(iterator, await_values);
            // This loop has closed. Compile the original return through the
            // remaining loop/finally owners, as for an explicit return statement.
            let closure = self.iterator_closures.pop().expect("loop cleanup owner");
            let value = self.load_atom(return_atom);
            self.emit_return(value);
            self.iterator_closures.push(closure);
            (Some(return_target), self.local_slot(return_atom))
        } else {
            (None, None)
        };
        self.push_handlers_excluding(start, end, &exclusions, |start, end| {
            crate::bytecode::Handler {
                start,
                end,
                target: cleanup,
                slot: slot.map(crate::bytecode::ThrownValueSlot::Local),
                return_target,
                return_slot,
                with_depth,
            }
        });
        let continuation = self.code.len() as u32;
        self.patch_to(skip_cleanup, continuation);
        self.patch_to(close_ok, close_error);
    }
}
