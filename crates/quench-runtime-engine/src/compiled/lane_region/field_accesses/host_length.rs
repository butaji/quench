//! The length of an object that is no array or string, read by its host (`Lowering::array_length`).

use super::*;

impl Lowering<'_, '_> {
    /// The length of an object that is no array or string: the host's own read of its `length`, which is
    /// a guarded Number that joins at `join`.
    // HAND-WRITTEN [Operation FieldGetHost]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(super) fn host_length(
        &mut self,
        state: &mut State,
        base: ir::Value,
        read: (Atom, u16),
        exit: ir::Block,
        join: ir::Block,
    ) {
        let (atom, site) = read;
        let probe = quench_runtime::staged::Operation::FieldGetHost {
            object: base,
            atom,
            site,
        };
        let quench_runtime::staged::Step::Value(value) = self.field_step(
            state,
            frame::Edges::ValueGuarded { miss: exit },
            probe,
            (&LanePlans::NONE, HeldRead::default()),
        ) else {
            unreachable!("the lane's field read is a host call")
        };
        let integer = is_int_tagged(&mut self.builder, value);
        emit_js_guard(&mut self.builder, integer, exit);
        let int = self.raw_unary(Unary::Narrow(Lane::I32), value);
        self.goto(join, &[int]);
    }
}
