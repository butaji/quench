use super::*;

impl Vm {
    #[quench_macros::test_visible]
    pub(super) fn equal(
        &mut self,
        p: &ResidualProgram,
        a: Value,
        b: Value,
    ) -> Result<bool, JsError> {
        if let Some(equal) = self.equal_without_conversion(a, b) {
            return Ok(equal);
        }
        if let Some(boolean) = a.as_bool() {
            return self.equal(p, Value::number(f64::from(boolean)), b);
        }
        if let Some(boolean) = b.as_bool() {
            return self.equal(p, a, Value::number(f64::from(boolean)));
        }
        self.equal_by_object_conversion(p, a, b)
    }

    /// The loose equality decided before any boolean or object conversion: the primitive table, identity,
    /// `document.all`'s equality with nullish values, nullish values, and BigInt against a string or
    /// number. `None` when a conversion decides it.
    pub(in crate::vm) fn equal_without_conversion(&mut self, a: Value, b: Value) -> Option<bool> {
        // Two primitives that convert without guest code or a BigInt decide by the one primitive
        // table (`primitive_loose_equality`), which the fast path reads too.
        if !a.is_deleted()
            && !b.is_deleted()
            && let Some(equal) = self.primitive_loose_equality(a, b)
        {
            return Some(equal);
        }
        if a == b || self.html_dda_equal_nullish(a, b) {
            return Some(true);
        }
        if a.is_null() || a.is_undefined() || b.is_null() || b.is_undefined() {
            return Some(false);
        }
        self.exact_or_bigint_loose_equality(a, b)
    }

    fn exact_or_bigint_loose_equality(&self, a: Value, b: Value) -> Option<bool> {
        if (matches!(self.heap.get(a), Some(Cell::ExactInt64(_)))
            || matches!(self.heap.get(b), Some(Cell::ExactInt64(_))))
            && self.exact_number_as_f64(a).is_some()
            && self.exact_number_as_f64(b).is_some()
        {
            return Some(self.value_equal(a, b));
        }
        self.bigint_loose_equality(a, b)
    }

    /// Whether a `document.all`-like object (`is_html_dda`) meets a nullish value.
    fn html_dda_equal_nullish(&self, a: Value, b: Value) -> bool {
        self.is_html_dda(a) && (b.is_null() || b.is_undefined())
            || self.is_html_dda(b) && (a.is_null() || a.is_undefined())
    }

    /// Loose equality of a BigInt with a string or a number, comparing mathematical values; `None` for
    /// any other pair.
    fn bigint_loose_equality(&self, a: Value, b: Value) -> Option<bool> {
        let (a_string, b_string) = (self.heap.is_string(a), self.heap.is_string(b));
        if a_string != b_string {
            let (string, other) = if a_string { (a, b) } else { (b, a) };
            if let Some(Cell::BigInt(bigint)) = self.heap.get(other) {
                let text = self.heap.string(string).expect("a string operand");
                return Some(
                    crate::bigint::parse_string(text.host_string())
                        .is_some_and(|value| crate::bigint::JsBigInt::from(&value) == *bigint),
                );
            }
        }
        match (self.heap.get(a), self.heap.get(b)) {
            (Some(Cell::BigInt(a)), Some(Cell::BigInt(b))) => Some(a == b),
            (Some(Cell::BigInt(bigint)), _) if b.as_number().is_some() => Some(
                crate::bigint::number_as_bigint(b.as_number().unwrap())
                    .is_some_and(|number| crate::bigint::JsBigInt::from(&number) == *bigint),
            ),
            (_, Some(Cell::BigInt(bigint))) if a.as_number().is_some() => Some(
                crate::bigint::number_as_bigint(a.as_number().unwrap())
                    .is_some_and(|number| crate::bigint::JsBigInt::from(&number) == *bigint),
            ),
            _ => None,
        }
    }

    /// Loose equality of an object with a primitive: the object converts to its default primitive
    /// first, then the two compare. Two objects, or two primitives, are unequal here.
    fn equal_by_object_conversion(
        &mut self,
        p: &ResidualProgram,
        a: Value,
        b: Value,
    ) -> Result<bool, JsError> {
        match (self.is_object_like(a), self.is_object_like(b)) {
            (true, false) | (false, true) => self.with_call_roots([a, b], |vm| {
                let (a, b) = if vm.is_object_like(a) {
                    (vm.to_primitive(p, a, "default")?, b)
                } else {
                    (a, vm.to_primitive(p, b, "default")?)
                };
                vm.equal(p, a, b)
            }),
            _ => Ok(false),
        }
    }
}
