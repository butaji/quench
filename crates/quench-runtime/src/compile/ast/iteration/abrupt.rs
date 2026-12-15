use super::*;

impl FunctionCompiler<'_, '_> {
    /// Closes the loop's iterator, held in the local `iterator`, awaiting the close when the
    /// loop's values are awaited.
    pub(super) fn close_loop_iterator(&mut self, iterator: Atom, await_values: bool) {
        let close_iterator = self.load_atom(iterator);
        let close_result = self.close_iterator(close_iterator);
        if await_values {
            let awaited = self.reg();
            self.emit(Op::Await, awaited, close_result, Register::from_raw(0), 0);
        }
    }

    pub(super) fn emit_iterator_close_on_abrupt(
        &mut self,
        iterator: Atom,
        start: u32,
        end: u32,
        await_values: bool,
    ) {
        let error = self.frame_temporary("for-of-body-error");
        let skip_cleanup = self.emit(
            Op::Jump,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        let cleanup = self.code.len() as u32;
        let exclusions = self.iterator_close_exclusions(start, end);
        let slot = self.local_slot(error);
        let with_depth = self.with_depth;

        self.emit(
            Op::IteratorCleanupPop,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        self.close_loop_iterator(iterator, await_values);
        let close_end = self.code.len() as u32;
        let close_ok = self.emit(
            Op::Jump,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        let close_error = self.code.len() as u32;
        self.push_close_error_handler(cleanup, close_end, close_error);

        let original_error = self.load_atom(error);
        self.emit(
            Op::Throw,
            original_error,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        let (return_target, return_slot) = self.generator_return_target(iterator, await_values);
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

    /// The close ranges that lie inside the loop body `start..end`, which its handlers skip.
    fn iterator_close_exclusions(&self, start: u32, end: u32) -> Vec<(u32, u32)> {
        self.iterations
            .close_ranges
            .iter()
            .copied()
            .filter(|(excluded_start, excluded_end)| {
                start <= *excluded_start && *excluded_end <= end
            })
            .collect()
    }

    /// The handler that ignores an error thrown while closing the iterator at `cleanup`, so the
    /// original error is the one rethrown.
    fn push_close_error_handler(&mut self, cleanup: u32, close_end: u32, close_error: u32) {
        let ignored_error = self.frame_temporary("for-of-close-error");
        self.records.handlers.push(crate::bytecode::Handler {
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
    }

    /// The return path of a generator's loop: the code that closes the iterator and returns the
    /// original return value, with its target and slot, or `(None, None)` outside a generator.
    fn generator_return_target(
        &mut self,
        iterator: Atom,
        await_values: bool,
    ) -> (Option<u32>, Option<u16>) {
        if !self.kind.is_generator() {
            return (None, None);
        }
        let return_atom = self.frame_temporary("for-of-body-return");
        let return_target = self.code.len() as u32;
        self.emit(
            Op::IteratorCleanupPop,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        self.close_loop_iterator(iterator, await_values);
        // This loop has closed. Compile the original return through the
        // remaining loop/finally owners, as for an explicit return statement.
        let closure = self.iterations.closures.pop().expect("loop cleanup owner");
        let value = self.load_atom(return_atom);
        self.emit_return(value);
        self.iterations.closures.push(closure);
        (Some(return_target), self.local_slot(return_atom))
    }
}
