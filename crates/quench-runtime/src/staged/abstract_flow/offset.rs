//! Preserve the common input of an arithmetic row and a comparison.
//! Overlapping intervals alone cannot distinguish x + k from y + k.
use super::{AbstractCond, AbstractFrame, DecodeContext, Flow, Operation, Snapshot, WideInstruction};
use crate::bytecode::Op;
use crate::staged::{Comparison, NumberOperation, abstract_stage::Intervals, numeric::ArithmeticOperation};
use crate::typed_ir::IntRange;

pub(in crate::staged) struct IntegerArithmetic {
    op: ArithmeticOperation,
    left: IntRange,
    right: IntRange,
}

impl IntegerArithmetic {
    pub(in crate::staged) fn read(ins: WideInstruction, row: &Snapshot, context: DecodeContext<'_>) -> Option<Self> {
        if ins.op() != Op::Binary || ins.returns_from_frame() || row.effect.is_some() { return None }
        let Operation::Number(NumberOperation::Arithmetic(op)) = Operation::<(), ()>::decode(ins, context)?
            else { return None };
        let range = |operand: crate::bytecode::Operand| {
            if let Some(reg) = operand.register_index() {
                row.slots[reg.index()].ty.int_range().filter(IntRange::fits_int32)
            } else {
                let value = context.constant(usize::from(operand.constant_index()?))?.immediate()?.as_int()?;
                Some(IntRange::singleton(value))
            }
        };
        Some(Self { op, left: range(op.left)?, right: range(op.right)? })
    }

    /// Translate both operands by -x only after excluding overflow in
    /// the original operation. The translated offset must fit too.
    fn offset(self, base: crate::bytecode::Register) -> Option<IntRange> {
        let op = self.op;
        if !op.operation.is_additive() || op.destination == base { return None }
        op.operation.apply(&mut Intervals, self.left, self.right)?;
        if op.left.register_index() == Some(base) {
            op.operation.apply(&mut Intervals, IntRange::singleton(0), self.right)
        } else if op.operation == crate::vm::operations::NumberArithmetic::Add && op.right.register_index() == Some(base) {
            Some(self.left)
        } else {
            None
        }
    }
}

impl Flow<'_> {
    pub(super) fn offset_branch(&self, pc: usize, frame: &AbstractFrame) -> Option<bool> {
        let test = self.code[pc];
        if test.op() != Op::JumpBinaryFalse || frame.effect.is_some() || self.blocks.leaders.contains(pc)
            || pc <= self.entry.at.1 as usize { return None }
        let Operation::CompareJump { comparison: Comparison::Relation { relation, .. }, left, right, negate } =
            Operation::<(), ()>::decode(test, self.context)? else { return None };
        let (left, right) = (left.register_index()?, right.register_index()?);
        let ins = self.code[pc - 1];
        let dst = ins.defined_register()?;
        if !frame.slot(dst).ty.is_int32() { return None }
        let add = IntegerArithmetic::read(ins, self.before.get(pc - 1)?.as_ref()?, self.context)?;
        let zero = IntRange::singleton(0);
        let (a, b) = if left == dst { (add.offset(right)?, zero) }
            else if right == dst { (zero, add.offset(left)?) }
            else { return None };
        let answer: AbstractCond = relation.apply(&mut Intervals, a, b);
        Some(answer.known()? ^ negate)
    }
}
