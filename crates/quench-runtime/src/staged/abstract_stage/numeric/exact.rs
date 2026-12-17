//! Both integer row selection and elimination require the same proof.
//! An integral binary64 operand alone cannot establish integer semantics.
use crate::bytecode::Operand;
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
        decoded.integer_proof(|operand| self.operand_slot(operand)?.ty.int_range())
    }
}

impl NumberOperation {
    fn integer_proof(self, mut range: impl FnMut(Operand) -> Option<IntRange>) -> Option<ExactInteger> {
        let NumberOperation::Arithmetic(op) = self else { return None };
        if !op.operation.integral() { return None }
        let mut integer = |operand| range(operand).filter(IntRange::fits_int32);
        let (left, right) = (integer(op.left)?, integer(op.right)?);
        // An int32 product loses the sign of zero. The canonical row
        // can use it only if neither order admits zero times a negative.
        if op.mode == ArithmeticMode::Canonical && op.operation == NumberArithmetic::Multiply {
            let zero = IntRange::singleton(0);
            if (left.contains(zero) && right.min < 0) || (right.contains(zero) && left.min < 0) {
                return None;
            }
        }
        let result = op.operation.apply(&mut Intervals, left, right)?;
        Some(ExactInteger { op, left, right, result })
    }

    pub(in crate::staged) fn exact_from(self, range: impl FnMut(Operand) -> Option<IntRange>) -> Self {
        if self.integer_proof(range).is_some() {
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
