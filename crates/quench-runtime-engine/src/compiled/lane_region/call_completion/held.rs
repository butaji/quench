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

    /// Whether a read of type `ty` is the callee of the inlined `frame`: its identity where the callee is
    /// bound by identity, its body where it is bound as a function.
    pub(super) fn callee_admits(&self, ty: Type, frame: usize) -> bool {
        let target = self.inputs.unit.frames[frame].target;
        match target.callee {
            CalleeBinding::Identity(identity)
            | CalleeBinding::Forwarded {
                callee: identity, ..
            } => ty.function_identity() == Some(identity),
            CalleeBinding::Function => ty.body_index() == Some(target.function),
        }
    }
}
