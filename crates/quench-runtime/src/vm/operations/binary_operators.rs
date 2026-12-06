//! VM operations: binary operators.

use super::*;

impl Vm {
    /// An arithmetic, bitwise or shift operator applied to two numbers: the integer fast path
    /// when both are integers, otherwise the IEEE 754 result. Any other operand pair, and
    /// every other operator, is left to `binary`. The four arithmetic operators match the
    /// shared arithmetic stage; the rest go through the numeric operator table.
    /// The operands are classified only for an operator that takes Numbers; a caller that has
    /// classified its operands already calls `number_binary_classified` instead.
    #[inline(always)]
    pub fn number_binary(&mut self, op: u32, left: Value, right: Value) -> Option<Value> {
        if NumberArithmetic::from_operator(op).is_none() && !is_numeric_binary_operator(op) {
            return None;
        }
        self.number_binary_classified(op, left, right, Value::numeric_pair(left, right))
    }

    /// `number_binary` of operands whose classification `pair` is `Value::numeric_pair(left,
    /// right)`, which the caller made once and reuses here rather than classifying them again.
    /// Its result is `number_binary`'s for the same operands.
    #[inline(always)]
    pub fn number_binary_classified(
        &mut self,
        op: u32,
        left: Value,
        right: Value,
        pair: NumericPair,
    ) -> Option<Value> {
        let Some(operation) = NumberArithmetic::from_operator(op) else {
            return self.tabled_number_binary(op, left, right, pair);
        };
        let (value, path) = number_arithmetic_values(operation, pair)?;
        self.record_binary_value_path(op, left, right, path);
        Some(value)
    }

    /// `number_binary_classified` for the operators past the four arithmetic ones.
    #[inline(always)]
    pub(super) fn tabled_number_binary(
        &mut self,
        op: u32,
        left: Value,
        right: Value,
        pair: NumericPair,
    ) -> Option<Value> {
        if !is_numeric_binary_operator(op) {
            return None;
        }
        let operator = numeric_binary_operator(op)
            .expect("numeric operator range is represented in the operator table");
        if let NumericPair::Ints(a, b) = pair
            && let Some(value) = numeric_integer_result(operator, a, b)
        {
            self.record_binary_value_path(
                op,
                left,
                right,
                crate::profile::BinaryValuePath::IntegerFastPath,
            );
            return Some(value);
        }
        let (left_number, right_number) = pair.as_doubles()?;
        self.record_binary_value_path(
            op,
            left,
            right,
            crate::profile::BinaryValuePath::NumberFastPath,
        );
        Some(Value::number(numeric_number_result(
            operator,
            left_number,
            right_number,
        )))
    }

    #[inline]
    pub fn binary(
        &mut self,
        p: &ResidualProgram,
        op: u32,
        left: Value,
        right: Value,
    ) -> Result<Value, JsError> {
        if let Some(value) = self.number_binary(op, left, right) {
            return Ok(value);
        }
        if is_numeric_binary_operator(op) {
            return self.arithmetic_binary(p, op, left, right);
        }
        if let Some(operator) = RelationalOperator::from_immediate(op) {
            return self.relational_binary(p, operator, op, left, right);
        }
        if op <= BinaryOperator::StrictInequality as u32
            && let Some(value) = self.equality_fast_path(op, left, right)
        {
            return Ok(value);
        }
        self.record_binary_value_path(op, left, right, crate::profile::BinaryValuePath::Fallback);
        self.binary_slow(p, op, left, right)
    }

    /// The numeric operators (`+` and the arithmetic family): concatenation, BigInt or Number operands
    /// after coercion (`binary_slow`).
    fn arithmetic_binary(
        &mut self,
        p: &ResidualProgram,
        op: u32,
        left: Value,
        right: Value,
    ) -> Result<Value, JsError> {
        let operator = numeric_binary_operator(op)
            .expect("numeric operator range is represented in the operator table");
        if operator == BinaryOperator::Addition {
            return self.addition_binary(p, op, left, right);
        }
        self.record_binary_value_path(op, left, right, crate::profile::BinaryValuePath::Fallback);
        return self.with_coerced_operands(
            p,
            OperandCoercion::Numeric,
            left,
            right,
            |vm, left, right| {
                if matches!(vm.core.heap.get(left), Some(Cell::BigInt(_)))
                    || matches!(vm.core.heap.get(right), Some(Cell::BigInt(_)))
                {
                    vm.binary_bigint(p, op, left, right)
                } else {
                    vm.binary_slow(p, op, left, right)
                }
            },
        );
    }

    /// `+` of two values: string concatenation, or the coerced operands added as BigInts or Numbers.
    fn addition_binary(
        &mut self,
        p: &ResidualProgram,
        op: u32,
        left: Value,
        right: Value,
    ) -> Result<Value, JsError> {
        self.record_binary_value_path(op, left, right, crate::profile::BinaryValuePath::Fallback);
        // ToPrimitive of a string is the string itself and concatenation never
        // collects, so string + string needs neither coercion nor extra roots.
        if self.core.heap.is_string(left) && self.core.heap.is_string(right) {
            return self.concatenate(p, left, right);
        }
        return self.with_coerced_operands(
            p,
            OperandCoercion::PrimitiveDefault,
            left,
            right,
            |vm, left, right| {
                if !vm.is_string(left)
                    && !vm.is_string(right)
                    && (matches!(vm.core.heap.get(left), Some(Cell::BigInt(_)))
                        || matches!(vm.core.heap.get(right), Some(Cell::BigInt(_))))
                {
                    vm.binary_bigint(p, op, left, right)
                } else {
                    vm.binary_slow(p, op, left, right)
                }
            },
        );
    }

    /// A relational operator (`<`, `<=`, `>`, `>=`) of two values: the Number comparison when both are
    /// numbers, else the relational comparison of their coerced operands.
    fn relational_binary(
        &mut self,
        p: &ResidualProgram,
        operator: RelationalOperator,
        op: u32,
        left: Value,
        right: Value,
    ) -> Result<Value, JsError> {
        if let Some((left_number, right_number)) = Value::numeric_pair(left, right).as_doubles() {
            self.record_binary_value_path(
                op,
                left,
                right,
                crate::profile::BinaryValuePath::NumberFastPath,
            );
            return Ok(Self::integrity_bool(
                operator.compare_numbers(left_number, right_number),
            ));
        }
        self.record_binary_value_path(op, left, right, crate::profile::BinaryValuePath::Fallback);
        let result = self.compare_relational(p, operator, left, right)?;
        return Ok(Self::integrity_bool(result));
    }

    /// The strict and loose equality of two integer or Number operands (the fast path of `binary`), or
    /// `None` for any other operands.
    fn equality_fast_path(&mut self, op: u32, left: Value, right: Value) -> Option<Value> {
        let equality =
            op == BinaryOperator::Equality as u32 || op == BinaryOperator::StrictEquality as u32;
        let pair = Value::numeric_pair(left, right);
        if let NumericPair::Ints(a, b) = pair {
            self.record_binary_value_path(
                op,
                left,
                right,
                crate::profile::BinaryValuePath::IntegerFastPath,
            );
            return Some(Self::integrity_bool(if equality { a == b } else { a != b }));
        }
        if let Some((a, b)) = pair.as_doubles() {
            self.record_binary_value_path(
                op,
                left,
                right,
                crate::profile::BinaryValuePath::NumberFastPath,
            );
            let equal = a == b;
            return Some(Self::integrity_bool(if equality { equal } else { !equal }));
        }
        None
    }

    pub(in crate::vm) fn with_coerced_operands<R>(
        &mut self,
        p: &ResidualProgram,
        coercion: OperandCoercion,
        left: Value,
        right: Value,
        operation: impl FnOnce(&mut Self, Value, Value) -> Result<R, JsError>,
    ) -> Result<R, JsError> {
        self.with_call_roots(
            [left, right].into_iter().filter(|value| value.is_heap()),
            |vm| {
                let convert = |vm: &mut Self, value| match coercion {
                    OperandCoercion::PrimitiveDefault => vm.to_primitive(p, value, "default"),
                    OperandCoercion::PrimitiveNumber => vm.to_primitive(p, value, "number"),
                    OperandCoercion::Numeric => vm.to_numeric(p, value),
                };
                let left = convert(vm, left)?;
                vm.with_call_roots(
                    std::iter::once(left).filter(|value| value.is_heap()),
                    |vm| {
                        let right = convert(vm, right)?;
                        vm.with_call_roots(
                            std::iter::once(right).filter(|value| value.is_heap()),
                            |vm| operation(vm, left, right),
                        )
                    },
                )
            },
        )
    }

    pub(in crate::vm) fn binary_slow(
        &mut self,
        p: &ResidualProgram,
        op: u32,
        left: Value,
        right: Value,
    ) -> Result<Value, JsError> {
        if let Some(operator) = numeric_binary_operator(op)
            && let (Some(a), Some(b)) = (left.as_number(), right.as_number())
        {
            return Ok(Value::number(numeric_number_result(operator, a, b)));
        }
        if op == BinaryOperator::Addition as u32 && (self.is_string(left) || self.is_string(right))
        {
            return self.concatenate(p, left, right);
        }
        if let Some(operator) = RelationalOperator::from_immediate(op) {
            let result = self.compare_relational(p, operator, left, right)?;
            return Ok(Self::integrity_bool(result));
        }
        self.equality_membership_answer(p, op, left, right)
    }

    /// The boolean answer of the equality and membership operators (`==`, `!=`, `===`, `!==`, `in`,
    /// `instanceof`), or the Number result of any other operator.
    fn equality_membership_answer(
        &mut self,
        p: &ResidualProgram,
        op: u32,
        left: Value,
        right: Value,
    ) -> Result<Value, JsError> {
        let answer = match op {
            op if op == BinaryOperator::Equality as u32 => self.equal(p, left, right)?,
            op if op == BinaryOperator::Inequality as u32 => !self.equal(p, left, right)?,
            op if op == BinaryOperator::StrictEquality as u32 => self.strict_equal(left, right),
            op if op == BinaryOperator::StrictInequality as u32 => !self.strict_equal(left, right),
            op if op == BinaryOperator::In as u32 => self.has_property(p, right, left)?,
            op if op == BinaryOperator::Instanceof as u32 => self.instanceof(p, left, right)?,
            _ => return Ok(Value::number(self.numeric(p, op, left, right)?)),
        };
        Ok(if answer { Value::TRUE } else { Value::FALSE })
    }
}
