//! The collection builtins: an array's stack operations and its element searches and reads.

use super::*;

impl Lowering<'_, '_> {
    /// The `Array.prototype.push` and `pop` calls of the receiver in `(receiver, argument, result)`.
    pub(super) fn stack_builtin(
        &mut self,
        state: &mut State,
        pc: usize,
        builtin: Builtin,
        (receiver, argument, result): (Register, Register, Register),
        exit: ir::Block,
    ) {
        match builtin {
            Builtin::Push => {
                let length = self.push(state, pc, receiver, argument, exit);
                self.set_int(state, result, length);
            }
            _ => {
                let popped = self.pop(state, pc, receiver, exit);
                self.set_tagged(state, result, popped);
            }
        }
    }

    /// The `includes`, `indexOf` and `at` calls of the receiver in `(receiver, argument, result)`.
    pub(super) fn element_builtin(
        &mut self,
        state: &mut State,
        pc: usize,
        builtin: Builtin,
        (receiver, argument, result): (Register, Register, Register),
        exit: ir::Block,
    ) {
        match builtin {
            Builtin::Includes => {
                let position = self.element_search(state, pc, receiver, argument, exit);
                let found = self.raw_compare_imm(Relation::NotEqual, position, -1);
                let boolean = self.boolean(found);
                self.set_boolean(state, result, boolean);
            }
            Builtin::IndexOf => {
                let position = self.element_search(state, pc, receiver, argument, exit);
                self.set_int(state, result, position);
            }
            _ => {
                let element = self.element_at(state, pc, receiver, argument, exit);
                self.set_tagged(state, result, element);
            }
        }
    }
}
