//! The handlers a `try` statement's protected ranges push: its catch and finally handlers, and
//! the handlers that exclude the iterator ranges a loop body must not close.

use super::*;

impl FunctionCompiler<'_, '_> {
    pub(super) fn push_catch_handlers(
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
    pub(in crate::compile::ast) fn push_handlers_excluding(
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

    pub(super) fn push_iterator_close_finally_handlers(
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
}
