use super::*;

impl Lowering<'_, '_> {
    /// The paths of a dense element write past the in-place store: the append of a store at the end, and the VM's store
    /// that follows it, which an int32 loop leaves instead (`int32_loop`). Both continue at `done`.
    // HAND-WRITTEN [Operation IndexSetHelper]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(in super::super) fn dense_write_slow_paths(
        &mut self,
        state: &mut State,
        array: LoopArray,
        pc: u32,
        (index, value, base, key): (ir::Value, ir::Value, ir::Value, ir::Value),
        (slow, helper, done): (ir::Block, ir::Block, ir::Block),
        exit: ir::Block,
    ) {
        self.builder.switch_to_block(slow);
        self.builder.seal_block(slow);
        self.dense_append(array, pc, index, value, base, done);
        self.goto(helper, &[]);
        self.builder.switch_to_block(helper);
        self.builder.seal_block(helper);
        if self.int32_loop(array) {
            // An int32 loop's store past the end would make a hole, which its reads do not test for
            // (`int32_loop`): it leaves before any write, and the VM makes the store.
            self.goto(exit, &[]);
        } else {
            let proof = super::super::EmitProof::IndexSetHelper { miss: exit };
            self.step(
                state,
                frame::Edges::ValueGuarded { miss: exit },
                quench_runtime::staged::Operation::IndexSetHelper {
                    base,
                    key,
                    value,
                    proof,
                },
            );
            self.reload_dense_arrays(pc as usize);
            self.goto(done, &[]);
        }
        self.builder.switch_to_block(done);
        self.builder.seal_block(done);
    }
}
