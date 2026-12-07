//! VM operations: string relations.

use super::*;

impl Vm {
    /// A relational operator (`<`, `<=`, `>`, `>=`) of two strings: IsLessThan orders them by
    /// code units, which runs no guest code. Identical Values name the same string, so they
    /// are equal without reading either; otherwise `order` compares them (in place when flat).
    pub fn string_relation(&self, op: u32, left: Value, right: Value) -> Option<bool> {
        let relation = NumberRelation::from_operator(op)?;
        let (left_string, right_string) = (self.heap.string(left)?, self.heap.string(right)?);
        if left == right {
            return relation.of_ordering(std::cmp::Ordering::Equal);
        }
        relation.of_ordering(left_string.order(right_string))
    }

    #[inline(never)]
    /// String concatenation for `+` once at least one operand is a string: the cached result
    /// when the dynamic-string cache knows the pair, otherwise both operands' string values
    /// joined.
    pub(super) fn concatenate(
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
            #[cfg(feature = "profile-aggregate")]
            self.profile.string_concat(true);
            return Ok(value);
        }
        #[cfg(feature = "profile-aggregate")]
        self.profile.string_concat(false);
        // Not interned: hashing the result would read every unit of a growing `out += n`.
        let joined = self
            .coerce_js_string(p, left)?
            .concat(&self.coerce_js_string(p, right)?);
        let text = self.string_build_result(p, joined)?;
        Ok(self.heap.alloc_string(text))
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
