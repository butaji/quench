//! Straight-line leader regions and the value/branch instructions that build them. Consecutive
//! instructions in one leader region share one Cranelift block, so a loop body is straight-line
//! code with one branch in and one out.

use cranelift_codegen::ir::{self, InstBuilder, Value, condcodes::IntCC, types};
use cranelift_frontend::{FunctionBuilder, Variable};
use cranelift_module::Module;
use quench_runtime::bytecode::{Function, Op, WideInstruction};

use super::super::numeric;
use super::super::plan::constant;
use super::Body;

/// The pcs a control-flow edge enters: the entry, every jump target, and every conditional
/// jump's fallthrough, sorted for a flat indexed block table.
pub(super) fn leaders(function: &Function) -> Vec<u32> {
    let mut leaders = vec![0u32];
    for (pc, instruction) in function.instructions().enumerate() {
        let pc = pc as u32;
        match instruction.op() {
            Op::Jump => leaders.push(instruction.jump_target()),
            Op::JumpFalse | Op::JumpTrue | Op::JumpBinaryFalse => {
                leaders.push(instruction.jump_target());
                leaders.push(pc + 1);
            }
            _ => {}
        }
    }
    leaders.sort_unstable();
    leaders.dedup();
    leaders
}

impl Body<'_> {
    /// A value move or load: a constant, a global, a local, a capture or `this`.
    pub(super) fn simple<M: Module>(
        &self,
        module: &mut M,
        builder: &mut FunctionBuilder,
        ins: WideInstruction,
        registers: &[Variable],
        this: Value,
    ) -> Result<(), String> {
        match ins.op() {
            Op::LoadConst => {
                self.load_const(builder, ins, registers)?;
            }
            Op::LoadName => {
                let value = self.load_global(module, builder, ins.atom_index());
                self.define(builder, registers, ins.a(), value);
            }
            Op::StoreName => {
                if self.plan.is_global(ins.atom_index()) {
                    let value = builder.use_var(registers[usize::from(ins.a())]);
                    self.store_global(module, builder, ins.atom_index(), value);
                }
            }
            Op::LoadNameCall | Op::MakeClosure | Op::LoadCapture => {
                let zero = builder.ins().iconst(types::I32, 0);
                self.define(builder, registers, ins.a(), zero);
            }
            Op::Move => {
                let value = builder.use_var(registers[usize::from(ins.b())]);
                let constant = self.const_of(ins.b());
                self.define(builder, registers, ins.a(), value);
                self.set_const(ins.a(), constant);
            }
            Op::LoadThis => self.define(builder, registers, ins.a(), this),
            _ => {}
        }
        Ok(())
    }

    /// Defines a register from a folded int32 constant and remembers it for identity folds.
    fn load_const(
        &self,
        builder: &mut FunctionBuilder,
        ins: WideInstruction,
        registers: &[Variable],
    ) -> Result<(), String> {
        let value = self.constant(ins.constant_index() as u32)?;
        let value_ir = self.constant_value(builder, value);
        self.define(builder, registers, ins.a(), value_ir);
        self.set_const(ins.a(), Some(value));
        Ok(())
    }

    /// A branch or return, which terminates the block.
    pub(super) fn flow<M: Module>(
        &self,
        module: &mut M,
        builder: &mut FunctionBuilder,
        pc: u32,
        ins: WideInstruction,
        registers: &[Variable],
        saved: Option<Value>,
        blocks: &[Option<ir::Block>],
        exit: ir::Block,
    ) -> Result<bool, String> {
        let next = blocks
            .get(pc as usize + 1)
            .copied()
            .flatten()
            .unwrap_or(exit);
        match ins.op() {
            Op::JumpBinaryFalse => self.jump_binary(builder, ins, registers, blocks, next, exit),
            Op::Jump => {
                builder
                    .ins()
                    .jump(self.block(ins.jump_target(), blocks, exit), &[]);
            }
            Op::JumpFalse | Op::JumpTrue => {
                self.jump_boolean(builder, pc, ins, registers, blocks, exit)
            }
            Op::Return => {
                let value = builder.use_var(registers[usize::from(ins.a())]);
                self.return_value(module, builder, value, saved);
            }
            _ => {}
        }
        Ok(true)
    }

    pub(super) fn binary(
        &self,
        builder: &mut FunctionBuilder,
        ins: WideInstruction,
        registers: &[Variable],
    ) {
        let (left, left_constant) = self.operand(builder, registers, ins.operand_b());
        let (right, right_constant) = self.operand(builder, registers, ins.operand_c());
        let value = match numeric::simplify(ins.imm(), left, left_constant, right, right_constant) {
            Some(value) => value,
            None => numeric::binary_value(builder, ins.imm(), left, right),
        };
        self.define(builder, registers, ins.a(), value);
    }

    fn operand(
        &self,
        builder: &mut FunctionBuilder,
        registers: &[Variable],
        operand: quench_runtime::bytecode::Operand,
    ) -> (Value, Option<i32>) {
        if let Some(register) = operand.register_index() {
            return (builder.use_var(registers[usize::from(register)]), None);
        }
        let value = operand
            .kind()
            .and_then(|_| constant(self.program, u32::from(operand.payload())))
            .unwrap_or(0);
        (self.constant_value(builder, value), Some(value))
    }

    fn jump_binary(
        &self,
        builder: &mut FunctionBuilder,
        ins: WideInstruction,
        registers: &[Variable],
        blocks: &[Option<ir::Block>],
        next: ir::Block,
        exit: ir::Block,
    ) {
        let (left, _) = self.operand(builder, registers, ins.operand_b());
        let (right, _) = self.operand(builder, registers, ins.operand_c());
        let condition = builder.ins().icmp(
            numeric::inverse(numeric::intcc(ins.binary_operator_field())),
            left,
            right,
        );
        let target = self.block(ins.jump_target(), blocks, exit);
        builder.ins().brif(condition, target, &[], next, &[]);
    }

    fn jump_boolean(
        &self,
        builder: &mut FunctionBuilder,
        pc: u32,
        ins: WideInstruction,
        registers: &[Variable],
        blocks: &[Option<ir::Block>],
        exit: ir::Block,
    ) {
        let value = builder.use_var(registers[usize::from(ins.a())]);
        let zero = builder.ins().iconst(types::I32, 0);
        let condition = builder.ins().icmp(
            if ins.op() == Op::JumpFalse {
                IntCC::Equal
            } else {
                IntCC::NotEqual
            },
            value,
            zero,
        );
        let next = blocks
            .get(pc as usize + 1)
            .copied()
            .flatten()
            .unwrap_or(exit);
        let target = self.block(ins.jump_target(), blocks, exit);
        builder.ins().brif(condition, target, &[], next, &[]);
    }

    fn block(&self, target: u32, blocks: &[Option<ir::Block>], exit: ir::Block) -> ir::Block {
        blocks
            .get(target as usize)
            .copied()
            .flatten()
            .unwrap_or(exit)
    }
}
