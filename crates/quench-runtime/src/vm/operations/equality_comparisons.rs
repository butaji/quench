//! VM operations: equality comparisons.

use super::*;

#[inline]
pub(super) const fn canonical_relation_op(op: u32) -> u32 {
    match op {
        BINARY_OP_VALUE_EQUAL => binary_operator::StrictEquality,
        BINARY_OP_VALUE_NOT_EQUAL => binary_operator::StrictInequality,
        other => other,
    }
}

impl Vm {
    #[inline(always)]
    pub fn binary_truthy(
        &mut self,
        p: &ResidualProgram,
        op: u32,
        left: Value,
        right: Value,
    ) -> Result<bool, JsError> {
        if let Some(result) = self.number_comparison_truthy(op, left, right) {
            return Ok(result);
        }
        let value = self.binary(p, op, left, right)?;
        Ok(self.truthy(value))
    }

    /// `binary_truthy` for a comparison of two numbers, which runs no guest code; `None` for
    /// any other operator or operand. The result is `number_relation`'s, profiled.
    #[inline(always)]
    pub(in crate::vm) fn number_comparison_truthy(
        &mut self,
        op: u32,
        left: Value,
        right: Value,
    ) -> Option<bool> {
        let (holds, path) = number_relation(op, left, right)?;
        self.record_binary_value_path(op, left, right, path);
        Some(holds)
    }

    /// Shared numeric update after ToNumeric, used by bytecode and native hosts.
    pub(in crate::vm) fn numeric_update(
        &mut self,
        p: &ResidualProgram,
        input: Value,
        decrement: bool,
    ) -> Result<Value, JsError> {
        if let Some(next) = self.bigint_increment(input, decrement) {
            Ok(next)
        } else if let Some(next) = crate::staged::numeric::number_increment(input, decrement) {
            Ok(next)
        } else {
            let delta = if decrement { -1.0 } else { 1.0 };
            Ok(Value::number(self.to_number(p, input)? + delta))
        }
    }

    /// `identity_equality` decided from the operand words alone: identical non-Number
    /// words, or a record object against another record object or a nullish value. A record
    /// object is never `document.all` (`is_html_dda`), so loose and strict equality agree.
    /// `None` leaves the operands to `identity_equality`.
    #[inline(always)]
    pub fn word_identity_equality(op: u32, left: Value, right: Value) -> Option<bool> {
        let (_, negated) = equality_operator(op)?;
        let record = |value: Value| {
            value.direct_object_index().is_some() || value.direct_array_index().is_some()
        };
        let record_or_nullish =
            |value: Value| record(value) || value.is_null() || value.is_undefined();
        if left == right {
            return left.as_number().is_none().then_some(!negated);
        }
        ((record(left) && record_or_nullish(right)) || (record(right) && record_or_nullish(left)))
            .then_some(negated)
    }

    /// `==`, `!=`, `===` or `!==` when no conversion can decide it: a Number is strictly
    /// equal only to a Number; equal bits are the same value; distinct strict operands are
    /// equal only as strings or BigInts of equal contents, as are loose operands of one of
    /// those types; a loose null or undefined equals only null, undefined and [[IsHTMLDDA]]
    /// objects; two distinct objects are loosely unequal. `None` leaves two Numbers, which
    /// Number comparison decides, and every comparison that may coerce to the full algorithm.
    #[inline]
    fn is_exact_int_cell(&self, value: Value) -> bool {
        matches!(self.heap.get(value), Some(Cell::ExactInt64(_)))
    }

    #[inline(always)]
    pub fn identity_equality(&self, op: u32, left: Value, right: Value) -> Option<bool> {
        if op >= BINARY_OP_VALUE_EQUAL
            || self.is_exact_int_cell(left)
            || self.is_exact_int_cell(right)
        {
            return self.cold_identity_equality(op, left, right);
        }
        let (strict, negated) = equality_operator(op)?;
        match (left.as_number().is_some(), right.as_number().is_some()) {
            // Number comparison decides two Numbers (NaN, signed zeros).
            (true, true) => return None,
            // A Number is strictly equal only to a Number; loosely, see `number_loosely_unequal`.
            (true, false) | (false, true) => {
                return (strict || number_loosely_unequal(left, right)).then_some(negated);
            }
            (false, false) => {}
        }
        let equal = self.identity_equal_value(strict, left, right)?;
        Some(equal != negated)
    }

    pub(super) fn value_equal_without_guest(
        &self,
        op: u32,
        left: Value,
        right: Value,
    ) -> Option<bool> {
        if self.atom.meta_hooks.atoms.is_some()
            && left != right
            && self.has_eq_meta_hook(left, right)
        {
            return None;
        }
        Some(self.value_equal(left, right) != (op == BINARY_OP_VALUE_NOT_EQUAL))
    }

    #[cold]
    #[inline(never)]
    fn cold_identity_equality(&self, op: u32, left: Value, right: Value) -> Option<bool> {
        if op == BINARY_OP_VALUE_EQUAL || op == BINARY_OP_VALUE_NOT_EQUAL {
            return self.value_equal_without_guest(op, left, right);
        }
        let (strict, negated) = equality_operator(op)?;
        if strict
            || (self.exact_number_as_f64(left).is_some()
                && self.exact_number_as_f64(right).is_some())
        {
            return Some(self.value_equal(left, right) != negated);
        }
        None
    }

    fn has_eq_meta_hook(&self, left: Value, right: Value) -> bool {
        self.object_data(left).is_some()
            && self.object_data(right).is_some()
            && (self.raw_meta_hook(left, crate::vm::MetaHook::Eq).is_some()
                || self.raw_meta_hook(right, crate::vm::MetaHook::Eq).is_some())
    }

    /// Whether two values are equal under `===` (`strict`) or `==`, where the answer needs no guest code;
    /// `None` otherwise.
    fn identity_equal_value(&self, strict: bool, left: Value, right: Value) -> Option<bool> {
        if left == right {
            return Some(true);
        }
        if strict {
            // Distinct words are equal only as strings or BigInts of equal contents.
            return Some(self.strict_equal(left, right));
        }
        match (nullish(left), nullish(right)) {
            (true, true) => Some(true),
            (true, false) => Some(self.is_html_dda(right)),
            (false, true) => Some(self.is_html_dda(left)),
            (false, false) => self.loose_equal_of_non_nullish(left, right),
        }
    }

    /// `==` of two values that are neither nullish: the answer of operands of one type, as `===` gives it,
    /// and `None` where it would need coercion.
    fn loose_equal_of_non_nullish(&self, left: Value, right: Value) -> Option<bool> {
        match (self.heap.get(left), self.heap.get(right)) {
            // Operands of one type compare as `===` does.
            _ if let (Some(l), Some(r)) = (self.heap.string(left), self.heap.string(right)) => {
                Some(l == r)
            }
            (Some(Cell::BigInt(left)), Some(Cell::BigInt(right))) => Some(left == right),
            (Some(Cell::ExactInt64(left)), Some(Cell::ExactInt64(right))) => Some(left == right),
            _ if self.heap.is_symbol(left) && self.heap.is_symbol(right) => Some(false),
            // Two distinct Symbols, as a kind tag (`x.kind == Kind.A`) compares.
            _ if self.is_object_like(left) && self.is_object_like(right) => Some(false),
            _ => None,
        }
    }

    pub(in crate::vm) fn numeric(
        &mut self,
        p: &ResidualProgram,
        op: u32,
        left: Value,
        right: Value,
    ) -> Result<f64, JsError> {
        let a = self.to_number(p, left)?;
        let b = self.to_number(p, right)?;
        let operator = numeric_binary_operator(op)
            .ok_or_else(|| JsError(format!("unsupported binary operator {op}").into()))?;
        Ok(numeric_number_result(operator, a, b))
    }
}

/// Whether a loose equality of a Number and another operand is decided unequal without coercion:
/// the other is `null` or `undefined`, which IsLooselyEqual converts to nothing. Any other operand
/// it converts, which can run guest code. Out of line, so the hot equalities that inline
/// `identity_equality` keep their registers.
#[inline(never)]
fn number_loosely_unequal(left: Value, right: Value) -> bool {
    nullish(left) || nullish(right)
}

/// Whether `value` is `undefined` or `null`, which loose equality equates only with each other
/// (and [[IsHTMLDDA]] objects).
fn nullish(value: Value) -> bool {
    value.is_null() || value.is_undefined()
}
