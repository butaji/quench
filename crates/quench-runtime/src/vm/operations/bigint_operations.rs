//! VM operations: bigint operations.

use super::*;

/// The shift and bitwise BigInt operations of `bigint_operation`; `None` for any other operator.
fn bigint_shift_or_bitwise(
    left: &crate::bigint::JsBigInt,
    right: &crate::bigint::JsBigInt,
    op: u32,
) -> Option<Result<crate::bigint::JsBigInt, crate::bigint::Error>> {
    use crate::bigint::Bitwise;
    Some(match op {
        SHIFT_LEFT => left.shift(right, true),
        SHIFT_RIGHT => left.shift(right, false),
        BITWISE_OR => Ok(left.bitwise(right, Bitwise::Or)),
        BITWISE_XOR => Ok(left.bitwise(right, Bitwise::Xor)),
        BITWISE_AND => Ok(left.bitwise(right, Bitwise::And)),
        _ => return None,
    })
}

impl Vm {
    pub(super) fn binary_bigint(
        &mut self,
        p: &ResidualProgram,
        op: u32,
        left: Value,
        right: Value,
    ) -> Result<Value, JsError> {
        let Some(result) = self.bigint_operation(op, left, right) else {
            return Err(self.type_error(
                p,
                if self.is_bigint(left) && self.is_bigint(right) {
                    // `>>>` is the one numeric operator BigInt lacks.
                    "BigInts have no unsigned right shift, use >> instead"
                } else {
                    MIXED_BIGINT_TYPES
                }
                .into(),
            ));
        };
        match result {
            Ok(value) => Ok(self.core.heap.alloc_bigint(value)),
            Err(crate::bigint::Error::DivisionByZero) => {
                Err(self.range_error(p, "Division by zero".into()))
            }
            Err(crate::bigint::Error::NegativeExponent) => {
                Err(self.range_error(p, "Exponent must be positive".into()))
            }
            Err(crate::bigint::Error::TooLarge) => {
                Err(self.range_error(p, "Maximum BigInt size exceeded".into()))
            }
        }
    }

    pub(super) fn is_bigint(&self, value: Value) -> bool {
        matches!(self.core.heap.get(value), Some(Cell::BigInt(_)))
    }

    /// BigInt operator `op` of two BigInt values: the result, or the error it raises. `None`
    /// when an operand is not a BigInt or the operator has no BigInt meaning. Inline, so the
    /// result is written where its caller allocates it.
    #[inline(always)]
    pub(super) fn bigint_operation(
        &self,
        op: u32,
        left: Value,
        right: Value,
    ) -> Option<Result<crate::bigint::JsBigInt, crate::bigint::Error>> {
        const EXPONENTIAL: u32 = BinaryOperator::Exponential as u32;
        let (Some(Cell::BigInt(left)), Some(Cell::BigInt(right))) =
            (self.core.heap.get(left), self.core.heap.get(right))
        else {
            return None;
        };
        if let Some(operator) = numeric_binary_operator(op)
            && let Some(value) = crate::staged::bigint_small::small_operation(operator, left, right)
        {
            return Some(Ok(value));
        }
        Some(match op {
            ADDITION => Ok(left.add(right)),
            SUBTRACTION => Ok(left.sub(right)),
            MULTIPLICATION => left.mul(right),
            DIVISION => left.div_rem(right, true),
            REMAINDER => left.div_rem(right, false),
            EXPONENTIAL => left.pow(right),
            _ => return bigint_shift_or_bitwise(left, right, op),
        })
    }

    /// `binary_bigint` where it succeeds, for callers that leave failures to it: the result
    /// allocated, or `None`.
    pub fn bigint_binary_value(&mut self, op: u32, left: Value, right: Value) -> Option<Value> {
        let value = self.bigint_operation(op, left, right)?.ok()?;
        Some(self.core.heap.alloc_bigint(value))
    }

    /// `Date.now()`: the host clock's milliseconds, truncated. It runs no guest code, so the
    /// lane answers it in place (`steady_native_value`) as the native call does.
    pub fn date_now(&mut self) -> Value {
        Value::number(
            HostContext::new(&mut *self.core.host)
                .invoke(CapabilityId::ClockMillis, None)
                .trunc(),
        )
    }

    /// A relational operator (`<`, `<=`, `>`, `>=`) of two BigInt values.
    #[inline]
    pub fn bigint_relation(&self, op: u32, left: Value, right: Value) -> Option<bool> {
        // One cell read per operand: the pair's own digits order it (`JsBigInt::cmp`).
        let (Some(Cell::BigInt(left)), Some(Cell::BigInt(right))) =
            (self.core.heap.get(left), self.core.heap.get(right))
        else {
            return None;
        };
        NumberRelation::from_operator(op)?.of_ordering(left.cmp(right))
    }

    /// BigInt::add or BigInt::subtract of one to a BigInt `input`, which runs no guest code
    /// and allocates the result; `None` for any other value.
    pub(in crate::vm) fn bigint_increment(
        &mut self,
        input: Value,
        decrement: bool,
    ) -> Option<Value> {
        let Some(Cell::BigInt(integer)) = self.core.heap.get(input) else {
            return None;
        };
        let one = crate::bigint::JsBigInt::from(1_u8);
        let next = if decrement {
            integer.sub(&one)
        } else {
            integer.add(&one)
        };
        Some(self.core.heap.alloc_bigint(next))
    }
}
