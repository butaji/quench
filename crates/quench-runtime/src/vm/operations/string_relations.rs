//! VM operations: string relations.

use super::*;

impl Vm {
    /// IsLessThan orders string operands by their UTF-16 code units.
    pub fn string_relation(&self, op: u32, left: Value, right: Value) -> Option<bool> {
        let relation = NumberRelation::from_operator(op)?;
        relation.of_ordering(self.heap.string_order(left, right)?)
    }

    /// Any language's equality `op` of two strings, by their texts (`string_equality_negation`); `None`
    /// for another operator or a pair that is not two strings.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn string_equality(&self, op: u32, left: Value, right: Value) -> Option<bool> {
        let negated = string_equality_negation(op)?;
        Some(self.heap.strings_equal(left, right)? != negated)
    }

    /// `string_equality` where the two string records' heads decide it (`Heap::string_heads_equal`): the
    /// row's own decision, which reads no text it would have to write out. `None` leaves the pair to the
    /// relation's probes.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn string_equality_by_heads(&self, op: u32, left: Value, right: Value) -> Option<bool> {
        let negated = string_equality_negation(op)?;
        Some(self.heap.string_heads_equal(left, right)? != negated)
    }

    #[inline(never)]
    /// String concatenation for `+` once at least one operand is a string: the cached result
    /// when the dynamic-string cache knows the pair, otherwise both operands' string values
    /// joined.
    pub(in crate::vm) fn concatenate(
        &mut self,
        p: &ResidualProgram,
        left: Value,
        right: Value,
    ) -> Result<Value, JsError> {
        if let Some(value) = self
            .memoized_concat(left, right)
            .or_else(|| self.intern_dynamic_concat(left, right))
            .or_else(|| self.short_ascii_concat(left, right))
        {
            return Ok(value);
        }
        // Not interned: hashing the result would read every unit of a growing `out += n`.
        let operands = [left, right];
        self.converted_string_concat(p, operands.len(), |_, index| operands[index])
    }

    /// `+` of two operands that become strings without guest code, Numbers and strings,
    /// at least one a string: `concatenate`'s result. `None` for any other pair, or a result
    /// `concatenate` refuses, which leaves the operation to `binary_slow`.
    pub fn primitive_concatenation(
        &mut self,
        p: &ResidualProgram,
        left: Value,
        right: Value,
    ) -> Option<Value> {
        let (left_string, right_string) = (self.is_string(left), self.is_string(right));
        let converts = |string: bool, value: Value| string || value.as_number().is_some();
        if !(left_string || right_string)
            || !converts(left_string, left)
            || !converts(right_string, right)
        {
            return None;
        }
        self.concatenate(p, left, right).ok()
    }
}
