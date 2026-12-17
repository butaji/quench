//! Preserve the common input of an arithmetic row and a comparison.
//! Overlapping intervals alone cannot distinguish x + k from y + k.
use super::{AbstractCond, AbstractFrame, DecodeContext, Flow, Operation, Snapshot, WideInstruction};
use crate::bytecode::{Op, Register};
use crate::staged::abstract_program::Store;
use crate::staged::{Comparison, NumberOperation, abstract_stage::Intervals, numeric::ArithmeticOperation};
use crate::typed_ir::IntRange;

impl Snapshot {
    /// Read both operands from the same entry snapshot. Constant operands
    /// must already be immediate integers, just like register operands.
    pub(in crate::staged) fn integer_inputs(&self, operands: [crate::bytecode::Operand; 2],
        context: DecodeContext<'_>) -> Option<[IntRange; 2]> {
        let [left, right] = operands.map(|operand| {
            if let Some(reg) = operand.register_index() {
                self.slots[reg.index()].ty.int_range().filter(IntRange::fits_int32)
            } else {
                let value = context.constant(usize::from(operand.constant_index()?))?.immediate()?.as_int()?;
                Some(IntRange::singleton(value))
            }
        });
        Some([left?, right?])
    }
}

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
        let [left, right] = row.integer_inputs([op.left, op.right], context)?;
        Some(Self { op, left, right })
    }

    /// A discarded computation must have no coercion, overflow or trap.
    pub(in crate::staged) fn checked_inputs(self) -> Option<[Option<Register>; 2]> {
        let op = self.op;
        if !op.operation.is_additive() { return None }
        op.operation.apply(&mut Intervals, self.left, self.right)?;
        Some([op.left.register_index(), op.right.register_index()])
    }

    /// Retain the original operands, including their constant-pool indices.
    pub(in crate::staged) fn checked_sum(self) -> Option<[crate::bytecode::Operand; 2]> {
        let op = self.op;
        if op.operation != crate::vm::operations::NumberArithmetic::Add { return None }
        self.checked_inputs()?;
        Some([op.left, op.right])
    }

    /// Minimum signed change relative to one input. Check the original
    /// arithmetic before using x*k - x = x*(k-1) to retain correlation.
    pub(in crate::staged) fn minimum_change(self, base: Register, dst: Register) -> Option<i64> {
        let op = self.op;
        if op.destination != dst { return None }
        if op.operation != crate::vm::operations::NumberArithmetic::Multiply {
            return self.offset(base).map(|delta| delta.min)
        }
        op.operation.apply(&mut Intervals, self.left, self.right)?;
        let (x, k) = if op.left.register_index() == Some(base) {
            (self.left, self.right)
        } else if op.right.register_index() == Some(base) {
            (self.right, self.left)
        } else { return None };
        Some(x.multiply(k.subtract(IntRange::singleton(1))?)?.min)
    }

    /// Translate both operands by -x only after excluding overflow in
    /// the original operation. The translated offset must fit too.
    fn offset(self, base: Register) -> Option<IntRange> {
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
    /// Walk the selected path back to the arithmetic definition. A move
    /// and a private literal projection both preserve the input identity.
    fn offset_input(&self, pc: usize, mut value: Register, base: Register, bypass: Option<super::Bypass>) -> Option<IntRange> {
        let origin = bypass.map_or(pc, |edge| edge.guard);
        let start = self.blocks.ranges[self.blocks.block_of[origin]].start.max(self.entry.at.1 as usize);
        let mut at = pc;
        while at > start {
            if let Some(edge) = bypass.filter(|edge| edge.resume == at) {
                at = edge.guard;
                continue
            }
            at -= 1;
            let ins = self.code[at];
            let row = self.before.get(at)?.as_ref()?;
            let dst = ins.defined_register()?;
            if dst == base { return None }
            if ins.op() == Op::Move && row.effect.is_none() {
                if dst == value { value = ins.register_b(); }
            } else if dst == value && ins.op() == Op::GetField && at > start {
                let make = match bypass.filter(|edge| edge.resume == at) {
                    Some(edge) => edge.literal(self.code, &self.before, &self.stage.borrow())?,
                    None => at - 1,
                };
                if make < start { return None }
                let (_, input) = Store::scalar_from(&self.stage.borrow(), make, at, self.code, &self.before)?;
                at = make;
                if self.code[at].defined_register()? == base { return None }
                value = input;
            } else if dst == value {
                return IntegerArithmetic::read(ins, row, self.context)?.offset(base)
            } else {
                return None
            }
        }
        None
    }

    pub(super) fn offset_branch(&self, pc: usize, frame: &AbstractFrame) -> Option<bool> {
        let test = self.code[pc];
        // Open solves keep operand facts only. Both origin walks need full snapshots.
        self.before.get(pc)?.as_ref()?;
        if test.op() != Op::JumpBinaryFalse || frame.effect.is_some() || self.blocks.leaders.contains(pc)
            || pc <= self.entry.at.1 as usize { return None }
        let Operation::CompareJump { comparison: Comparison::Relation { relation, .. }, left, right, negate } =
            Operation::<(), ()>::decode(test, self.context)? else { return None };
        let (left, right) = (left.register_index()?, right.register_index()?);
        let last = self.code[pc - 1];
        let dst = last.defined_register()?;
        let other = if left == dst { right } else if right == dst { left } else { return None };
        let zero = IntRange::singleton(0);
        let (value, offset) = if last.op() == Op::GetField
            && let Some((start, base, bypass)) = self.projected_limit(pc - 1, other) {
            (other, self.offset_input(start, other, base, bypass)?)
        } else {
            (dst, self.offset_input(pc, dst, other, None)?)
        };
        if !frame.slot(value).ty.is_int32() { return None }
        let (a, b) = if left == value { (offset, zero) } else { (zero, offset) };
        let answer: AbstractCond = relation.apply(&mut Intervals, a, b);
        Some(answer.known()? ^ negate)
    }
}
