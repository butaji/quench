//! Both integer row selection and elimination require the same proof.
//! An integral binary64 operand alone cannot establish integer semantics.
use crate::bytecode::Operand;
use crate::staged::abstract_frame::Slot;
use super::{IntRange, Intervals, NumberArithmetic};
use crate::staged::abstract_frame::{AbstractFrame, Effect};
use crate::staged::numeric::{ArithmeticMode, ArithmeticOperation, NumberOperation};

pub(in crate::staged) struct ExactInteger {
    op: ArithmeticOperation,
    left: IntRange,
    right: IntRange,
    result: IntRange,
}

impl AbstractFrame {
    pub(in crate::staged) fn exact_integer(&self, decoded: NumberOperation) -> Option<ExactInteger> {
        decoded.integer_proof(|operand| self.operand_slot(operand))
    }

    pub(in crate::staged) fn exact_arithmetic(&self, decoded: NumberOperation) -> NumberOperation {
        decoded.exact_from(|operand| self.operand_slot(operand))
    }
}

impl NumberOperation {
    fn integer_proof(self, slot: impl Fn(Operand) -> Option<Slot>) -> Option<ExactInteger> {
        let NumberOperation::Arithmetic(op) = self else { return None };
        if op.mode != ArithmeticMode::Exact || !op.operation.integral() {
            return None;
        }
        let integer = |operand| slot(operand)?.ty.int_range().filter(IntRange::fits_int32);
        let (left, right) = (integer(op.left)?, integer(op.right)?);
        let result = op.operation.apply(&mut Intervals, left, right)?;
        Some(ExactInteger { op, left, right, result })
    }

    pub(in crate::staged) fn exact_from(self, slot: impl Fn(Operand) -> Option<Slot>) -> Self {
        if self.integer_proof(slot).is_some() {
            return self.by_facts(|_| true, None);
        }
        self
    }
}

impl ExactInteger {
    pub(in crate::staged) fn reduction(self) -> Option<Effect> {
        use NumberArithmetic::{Add, Multiply, Subtract};
        let Self { op, left, right, result } = self;
        if result.min == result.max {
            return Some(Effect::Constant(crate::Value::integer(result.min as i32)));
        }
        let source = match op.operation {
            Add | Subtract if right == IntRange::singleton(0) => op.left,
            Add if left == IntRange::singleton(0) => op.right,
            Multiply if right == IntRange::singleton(1) => op.left,
            Multiply if left == IntRange::singleton(1) => op.right,
            _ => return None,
        };
        Some(Effect::Alias(source.register_index()?))
    }
}
