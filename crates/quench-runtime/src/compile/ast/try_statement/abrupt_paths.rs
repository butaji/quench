//! The abrupt exits of a `try` with a finalizer: the jumps that leave its protected blocks.

use super::*;

impl FunctionCompiler<'_, '_> {
    pub(in crate::compile::ast) fn abrupt_context_index(&self, control: usize) -> Option<usize> {
        self.pending
            .finally_contexts
            .iter()
            .rposition(|context| control < context.control_depth)
    }

    pub(in crate::compile::ast) fn emit_abrupt_paths(
        &mut self,
        context: &FinallyContext,
        span: Span,
        mut cleanup: impl FnMut(&mut Self),
    ) {
        let mut paths = Vec::new();
        for abrupt in &context.abrupt_edges {
            if let Some((_, _, _, path, _)) =
                paths.iter().find(|(control, continue_edge, _, _, _)| {
                    *control == abrupt.control && *continue_edge == abrupt.continue_edge
                })
            {
                self.patch_instruction(abrupt.edge, *path);
                continue;
            }
            let path = self.code.len() as u32;
            cleanup(self);
            let tail = self.leave_abrupt_path(abrupt.control);
            paths.push((
                abrupt.control,
                abrupt.continue_edge,
                abrupt.destination.clone(),
                path,
                tail,
            ));
            self.patch_instruction(abrupt.edge, path);
        }
        for (control, continue_edge, destination, _, tail) in paths {
            self.route_abrupt_tail(control, continue_edge, destination, tail, span);
        }
    }

    /// Closes the iterators that an abrupt exit to `control` leaves, then jumps out: the jump's edge.
    fn leave_abrupt_path(&mut self, control: usize) -> usize {
        let iterator_depth = self
            .abrupt_context_index(control)
            .map_or(0, |index| self.pending.finally_contexts[index].iterator_depth);
        self.close_iterators_leaving(control, iterator_depth);
        self.forward_jump()
    }

    /// Sends the exit `tail` of an abrupt completion to its control target: through the finally
    /// context that encloses the target, to the destination the target already resolved, or to
    /// the control's own break or continue edges.
    fn route_abrupt_tail(
        &mut self,
        control: usize,
        continue_edge: bool,
        destination: Rc<std::cell::Cell<Option<u32>>>,
        tail: usize,
        span: Span,
    ) {
        if let Some(context_index) = self.abrupt_context_index(control) {
            self.pending.finally_contexts[context_index]
                .abrupt_edges
                .push(FinallyAbrupt {
                    edge: tail,
                    control,
                    destination,
                    continue_edge,
                });
        } else if let Some(target) = destination.get() {
            self.patch_instruction(tail, target);
        } else if let Some(control) = self.controls.get_mut(control) {
            if continue_edge {
                control.continues.push(tail);
            } else {
                control.breaks.push(tail);
            }
        } else {
            self.owner
                .reject(span, "finally completion outlived its control target");
        }
    }
}
