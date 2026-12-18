use super::{ImmediateRole, Op};
use crate::vm::operations::{LAST_BINARY_OPERATOR, binary_operator};

impl ImmediateRole {
    /// The catalog fixes the operator on specialized rows. Plain Binary reads its immediate.
    // Staged handlers pass a constant role across crates. Expose it before arithmetic lowering.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub const fn fixed_binary_operator(self) -> Option<u32> {
        match self {
            Self::AdditionOperator => Some(binary_operator::Addition),
            Self::MultiplicationOperator => Some(binary_operator::Multiplication),
            _ => None,
        }
    }

    pub(crate) const fn is_binary_operator(self) -> bool {
        matches!(self, Self::BinaryOperator) || self.fixed_binary_operator().is_some()
    }
}

/// Invert the decoder at build time. Two rows cannot claim the same operator.
pub(crate) const fn specialized_numeric_op(operator: u32) -> Option<Op> {
    const COUNT: usize = LAST_BINARY_OPERATOR as usize + 1;
    const ROWS: [Option<Op>; COUNT] = {
        let mut rows = [None; COUNT];
        let mut index = 0;
        while index < Op::COUNT {
            if let Some(op) = Op::from_index(index)
                && let Some(code) = op.immediate_role().fixed_binary_operator()
            {
                assert!(
                    rows[code as usize].is_none(),
                    "duplicate numeric specialization"
                );
                rows[code as usize] = Some(op);
            }
            index += 1;
        }
        rows
    };
    if operator <= LAST_BINARY_OPERATOR {
        ROWS[operator as usize]
    } else {
        None
    }
}

#[cfg(test)]
#[path = "numeric_ops/tests.rs"]
mod tests;
