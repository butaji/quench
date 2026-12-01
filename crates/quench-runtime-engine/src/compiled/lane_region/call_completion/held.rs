//! The callee a loop's entry holds in a register, admitted on the entry edge.

use super::*;

impl Lowering<'_, '_> {
    /// The closure the entry holds in `register`, admitted by its function on this edge: the capture view
    /// every iteration reads through is the one it resolves here.
    pub(super) fn held_callee(
        &mut self,
        state: &mut State,
        register: Register,
        frame: usize,
        exit: ir::Block,
    ) -> ir::Value {
        let callee = self.tagged(state, register);
        let function = self.inputs.unit.frames[frame].target.function;
        let matched = self.function_binding(callee, function);
        emit_js_guard(&mut self.builder, matched, exit);
        callee
    }
}
