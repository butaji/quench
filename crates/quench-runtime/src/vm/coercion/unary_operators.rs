//! Unary operator evaluation: the numeric operators on BigInt operands, and the operator
//! dispatch that routes each remaining operator to its Number, `typeof`, pattern or string form.

use super::*;
use crate::vm::exact_int::UnaryAction;

impl Vm {
    pub fn unary(&mut self, p: &ResidualProgram, op: u32, value: Value) -> Result<Value, JsError> {
        match self.extended_unary(op, value) {
            Some(UnaryAction::Ready(result)) => Ok(result),
            Some(UnaryAction::Call(method)) => {
                self.call_value(p, method, Value::UNDEFINED, &[value, value])
            }
            Some(UnaryAction::Raise(error)) => Err(self.expected_error(p, error)),
            None => self.ordinary_unary(p, op, value),
        }
    }

    fn ordinary_unary(&mut self, p: &ResidualProgram, op: u32, value: Value) -> Result<Value, JsError> {
        let numeric = numeric_unary(op);
        let value = if numeric && self.is_object_like(value) {
            self.to_primitive(p, value, "number")?
        } else {
            value
        };
        if numeric && let Some(Cell::BigInt(operand)) = self.heap.get(value) {
            return match bigint_numeric_unary(op, operand) {
                Some(result) => Ok(self.heap.alloc_bigint(result)),
                None => Err(self.type_error(p, BIGINT_TO_NUMBER.into())),
            };
        }
        self.unary_operator(p, op, value)
    }

    /// Execute only operations that can finish in the current lane. Guest calls
    /// and raises are left to the general frame before either effect takes place.
    pub fn unary_no_guest(&mut self, p: &ResidualProgram, op: u32, operand: Value) -> Option<Value> {
        if let Some(action) = self.extended_unary(op, operand) {
            return match action {
                UnaryAction::Ready(value) => Some(value),
                UnaryAction::Call(_) | UnaryAction::Raise(_) => None,
            };
        }
        let converts = numeric_unary(op)
            || matches!(
                op,
                crate::bytecode::UNARY_TO_STRING_PRIMITIVE
                    | crate::bytecode::UNARY_ADD_OPERAND_STRING
            );
        if converts && !self.converts_to_string_purely(operand) {
            return None;
        }
        self.ordinary_unary(p, op, operand).ok()
    }

    /// The result of operator `op` on an operand `unary` has already coerced to a primitive.
    fn unary_operator(
        &mut self,
        p: &ResidualProgram,
        op: u32,
        value: Value,
    ) -> Result<Value, JsError> {
        Ok(match op {
            op if crate::vm::operations::NumberUnary::from_operator(op).is_some() => {
                let number = self.to_number(p, value)?;
                Value::number(
                    crate::vm::operations::number_unary_result(op, number)
                        .expect("selected Number unary operation"),
                )
            }
            LOGICAL_NOT => self.logical_not(value),
            BITWISE_NOT => {
                Value::number((!(number_to_u32(self.to_number(p, value)?) as i32)) as f64)
            }
            TYPEOF => return Ok(self.typeof_value(value)),
            VOID => Value::UNDEFINED,
            _ => return self.unary_test_or_string(p, op, value),
        })
    }

    /// The operators that test the shape of their operand (`typeof` tests and indices, array
    /// pattern fits) and the string primitive conversions.
    fn unary_test_or_string(
        &mut self,
        p: &ResidualProgram,
        op: u32,
        value: Value,
    ) -> Result<Value, JsError> {
        match op {
            op if let Some((index, negated)) = crate::bytecode::typeof_test(op) => {
                Ok(self.typeof_test_value(value, index, negated))
            }
            crate::bytecode::UNARY_TYPEOF_INDEX => Ok(self.typeof_index_value(value)),
            op if let Some(elements) = crate::bytecode::array_pattern_test(op) => {
                Ok(Value::boolean(self.array_pattern_fits(value, elements)))
            }
            crate::bytecode::UNARY_FRESH_ARRAY_PATTERN => {
                Ok(Value::boolean(self.fresh_array_pattern_fits()))
            }
            op @ (crate::bytecode::UNARY_TO_STRING_PRIMITIVE
            | crate::bytecode::UNARY_ADD_OPERAND_STRING) => self.string_primitive(p, op, value),
            _ => Err(JsError("unsupported unary operator".into())),
        }
    }
}

/// The BigInt that numeric unary operator `op` yields for `operand`; `None` for unary plus,
/// which raises instead (ToNumber of a BigInt).
fn bigint_numeric_unary(
    op: u32,
    operand: &crate::bigint::JsBigInt,
) -> Option<crate::bigint::JsBigInt> {
    match op {
        UNARY_NEGATION => Some(operand.negate()),
        BITWISE_NOT => Some(operand.not()),
        _ => None,
    }
}
