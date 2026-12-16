//! Control flow of the Cranelift instance: labels, jumps, branches, switches and returns.
//!
//! Contract for the whole module: a block ends with exactly one terminator (`emit_jump`,
//! `emit_branch`, `emit_switch`, `emit_return`), which clears `current`. The next block is always
//! entered explicitly with `emit_enter`, which is only called at function start or right after a
//! terminator. Nothing is emitted implicitly between blocks.

use cranelift_codegen::ir::{Block, BlockArg, Value};
use cranelift_frontend::Switch;
use quench_machine::Slot;

use crate::{Clif, Sink};

/// Block-call arguments for `values`, in the form the branch instructions take.
fn block_args(values: &[Value]) -> Vec<BlockArg> {
    values.iter().copied().map(BlockArg::from).collect()
}

impl<S: Sink> Clif<'_, S> {
    /// A new block with one parameter per slot in `params`, each of the slot's machine type.
    pub(crate) fn emit_label(&mut self, params: &[Slot]) -> Block {
        let block = self.builder.create_block();
        for &slot in params {
            let ty = self.ty(slot);
            self.builder.append_block_param(block, ty);
        }
        block
    }

    /// Continue emitting at `label` and return its parameter values.
    ///
    /// Must be called at function start or right after a terminator; the previous block is then
    /// already filled, so nothing is emitted for it. `FunctionBuilder` asserts the filled state.
    pub(crate) fn emit_enter(&mut self, label: Block) -> Vec<Value> {
        self.builder.switch_to_block(label);
        self.current = Some(label);
        self.builder.block_params(label).to_vec()
    }

    /// Unconditional transfer to `label`, passing `args` to its parameters.
    pub(crate) fn emit_jump(&mut self, label: Block, args: &[Value]) {
        let args = block_args(args);
        self.builder.ins().jump(label, &args);
        self.current = None;
    }

    /// Transfer to `then` if `cond` is non-zero, otherwise to `otherwise`, each with its arguments.
    pub(crate) fn emit_branch(
        &mut self,
        cond: Value,
        then: (Block, &[Value]),
        otherwise: (Block, &[Value]),
    ) {
        let (then_label, then_args) = then;
        let (else_label, else_args) = otherwise;
        let then_args = block_args(then_args);
        let else_args = block_args(else_args);
        self.builder
            .ins()
            .brif(cond, then_label, &then_args, else_label, &else_args);
        self.current = None;
    }

    /// Dense multiway branch: case `i` is taken when `index` equals `i`, anything else goes to
    /// `otherwise`. A case label has no parameters, so cases carry no arguments.
    pub(crate) fn emit_switch(&mut self, index: Value, cases: &[Block], otherwise: Block) {
        let mut switch = Switch::new();
        for (entry, &case) in cases.iter().enumerate() {
            switch.set_entry(entry as u128, case);
        }
        switch.emit(&mut self.builder, index, otherwise);
        self.current = None;
    }

    /// Return `values` from the function.
    pub(crate) fn emit_return(&mut self, values: &[Value]) {
        self.builder.ins().return_(values);
        self.current = None;
    }
}
