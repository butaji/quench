//! Unary operator evaluation: the numeric operators on BigInt operands, and the operator
//! dispatch that routes each remaining operator to its Number, `typeof`, pattern or string form.

use super::*;

impl Vm {
    pub fn unary(&mut self, p: &ResidualProgram, op: u32, value: Value) -> Result<Value, JsError> {
        if let Some(result) = self.extended_unary(p, op, value) {
            return result;
        }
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

    /// Whether `unary` of `op` over `operand` runs no guest code: a query of any value (logical not,
    /// `typeof` and its tests, an array pattern's fit, `void`), or any operator of an operand whose
    /// conversions are pure.
    pub fn unary_runs_no_guest(&self, op: u32, operand: Value) -> bool {
        if let Some(pure) = self.extended_unary_runs_no_guest(op, operand) {
            return pure;
        }
        let converts = numeric_unary(op)
            || matches!(
                op,
                crate::bytecode::UNARY_TO_STRING_PRIMITIVE
                    | crate::bytecode::UNARY_ADD_OPERAND_STRING
            );
        !converts || self.converts_to_string_purely(operand)
    }

    fn extended_unary_runs_no_guest(&self, op: u32, operand: Value) -> Option<bool> {
        Some(match op {
            crate::bytecode::UNARY_OP_EXACT_NEG | crate::bytecode::UNARY_OP_INT64_NOT => {
                let hook = if op == crate::bytecode::UNARY_OP_EXACT_NEG {
                    super::MetaHook::Neg
                } else {
                    super::MetaHook::BitNot
                };
                self.as_exact_int64(operand).is_some()
                    || operand.as_number().is_some()
                    || !self.meta_hook_reachable(hook, operand)
                    || self.raw_meta_hook(operand, hook).is_none()
            }
            crate::bytecode::UNARY_OP_SEQUENCE_LENGTH => {
                self.heap.is_string(operand)
                    || !self.meta_hook_reachable(super::MetaHook::Len, operand)
                    || self.raw_meta_hook(operand, super::MetaHook::Len).is_none()
            }
            _ => return None,
        })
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
