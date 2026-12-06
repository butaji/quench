//! What a tier asks of a decoded row, answered by the row's own operation, so no tier matches
//! on an operation's variants to learn it.
use super::{Domain, NumberOperation, Operation};

impl<W, P> Operation<W, P> {
    /// Whether this comparison jump takes its edge where its comparison fails.
    pub fn jumps_when_false(&self) -> bool {
        matches!(self, Self::CompareJump { negate: true, .. })
    }

    /// Whether this row is Number arithmetic in binary64.
    pub fn is_float_arithmetic(&self) -> bool {
        matches!(
            self,
            Self::Number(NumberOperation::Arithmetic(
                crate::staged::numeric::ArithmeticOperation {
                    domain: Domain::Float64,
                    ..
                }
            ))
        )
    }
}

impl<W, P> From<NumberOperation> for Operation<W, P> {
    fn from(number: NumberOperation) -> Self {
        Self::Number(number)
    }
}
