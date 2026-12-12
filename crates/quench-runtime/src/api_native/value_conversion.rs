//! Native context API: value conversion.

use super::*;

impl<'a> NativeContext<'a> {
    /// Classify a rooted value without coercion or guest effects.
    pub fn value_type_rooted(&self, root: RootId) -> Option<ValueType> {
        self.vm
            .root_value(root)
            .map(|value| self.vm.value_type(value))
    }

    pub(super) fn error(&mut self, error: JsError) -> RootedError {
        let error = RootedError::retain(self.vm, error);
        self.roots.extend(error.exception);
        error
    }

    /// Read string contents without coercion; `None` denotes a non-string.
    /// UTF-16 lone surrogates become replacement characters at this host-text boundary.
    pub fn string_text(&mut self, root: RootId) -> Result<Option<String>, RootedError> {
        self.vm
            .embedding_string_text(root)
            .map_err(|error| self.error(error))
    }

    /// `read` of a string's code units in place, without coercion or copying; `None` denotes a
    /// non-string. The other string readers are its projections.
    pub fn string_units_with<R>(
        &mut self,
        root: RootId,
        read: impl FnOnce(crate::vm::wtf16::Units<'_>) -> R,
    ) -> Result<Option<R>, RootedError> {
        let result = self.vm.embedding_string_units_with(root, read);
        result.map_err(|error| self.error(error))
    }

    /// Copy string code units without coercion or lone-surrogate loss.
    pub fn string_code_units(&mut self, root: RootId) -> Result<Option<Vec<u16>>, RootedError> {
        self.string_units_with(root, |units| units.to_vec())
    }

    /// A string's UTF-8 encoding without coercion, a lone surrogate encoded as the
    /// replacement character; `None` denotes a non-string.
    pub fn string_utf8(&mut self, root: RootId) -> Result<Option<Vec<u8>>, RootedError> {
        self.string_units_with(root, |units| units.to_utf8())
    }

    /// The length of a string's UTF-8 encoding without coercion or copying, a lone surrogate
    /// counted as the replacement character; `None` denotes a non-string.
    pub fn string_utf8_length(&mut self, root: RootId) -> Result<Option<usize>, RootedError> {
        self.string_units_with(root, |units| units.utf8_len())
    }

    /// Whether `accept(index, unit, length)` holds for every code unit of a string, read in
    /// place; `None` denotes a non-string.
    pub fn string_units_all(
        &mut self,
        root: RootId,
        mut accept: impl FnMut(usize, u16, usize) -> bool,
    ) -> Result<Option<bool>, RootedError> {
        self.string_units_with(root, |units| {
            let length = units.len();
            units
                .iter()
                .enumerate()
                .all(|(index, unit)| accept(index, unit, length))
        })
    }

    /// The index of a string's first code unit above `limit`, or its length when none is,
    /// without coercion or copying; `None` denotes a non-string.
    pub fn string_units_within(
        &mut self,
        root: RootId,
        limit: u16,
    ) -> Result<Option<usize>, RootedError> {
        self.string_units_with(root, |units| {
            units
                .iter()
                .position(|unit| unit > limit)
                .unwrap_or(units.len())
        })
    }

    /// Check whether a live rooted value is a JavaScript Symbol primitive.
    pub fn is_symbol_rooted(&mut self, root: RootId) -> Result<bool, RootedError> {
        let result = self.vm.embedding_is_symbol(root);
        result.map_err(|error| self.error(error))
    }

    /// Snapshot original target and handler without traps, including revoked nulls.
    pub fn proxy_details_rooted(
        &mut self,
        root: RootId,
    ) -> Result<Option<(RootId, RootId)>, RootedError> {
        let result = self.vm.embedding_proxy_details(root);
        let details = result.map_err(|error| self.error(error))?;
        Ok(
            details
                .map(|(target, handler)| (self.scoped_value(target), self.scoped_value(handler))),
        )
    }

    pub fn strict_equal_rooted(
        &mut self,
        left: RootId,
        right: RootId,
    ) -> Result<bool, RootedError> {
        let result = self.vm.embedding_strict_equal(left, right);
        result.map_err(|error| self.error(error))
    }

    /// Read captured source without invoking properties, getters or proxy traps.
    /// With no unformatted capture, project the current genuine source activation.
    pub fn error_source_position_rooted(
        &mut self,
        error: RootId,
    ) -> Result<Option<ErrorSourcePosition>, RootedError> {
        let result = self.vm.embedding_error_source_position(error);
        result.map_err(|error| self.error(error))
    }

    /// Reads `(source_name, line, column)` for caller frame `level` (`1` = immediate caller).
    pub fn caller_source_location(&self, level: usize) -> Option<(String, u32, u32)> {
        self.vm.caller_source_position(level)
    }

    /// Apply IsArray, including proxy target and revocation semantics.
    pub fn is_array_rooted(&mut self, root: RootId) -> Result<bool, RootedError> {
        let result = self.vm.embedding_is_array(root);
        result.map_err(|error| self.error(error))
    }

    /// Apply the realm's ordinary ToString operation at a host boundary.
    pub fn to_string(&mut self, root: RootId) -> Result<String, RootedError> {
        let result = self.vm.embedding_to_string(root);
        result.map_err(|error| self.error(error))
    }

    /// Apply ordinary ToString while preserving every UTF-16 code unit.
    pub fn to_string_code_units(&mut self, root: RootId) -> Result<Vec<u16>, RootedError> {
        let result = self.vm.embedding_to_string_code_units(root);
        result.map_err(|error| self.error(error))
    }

    /// Apply shared ToNumber, including original number-hint conversion hooks
    /// and Symbol/BigInt rejection, without replacing it with host parsing.
    pub fn to_number(&mut self, root: RootId) -> Result<f64, RootedError> {
        let result = self.vm.embedding_to_number(root);
        result.map_err(|error| self.error(error))
    }

    pub fn arithmetic_rooted(
        &mut self,
        operation: NativeArithmetic,
        left: RootId,
        right: RootId,
    ) -> Result<RootId, RootedError> {
        let result = self.vm.embedding_arithmetic(operation, left, right);
        self.completion(result)
    }

    /// `method` over `this` with `args`, by the builtin's own steps (`ArrayPrimordial`).
    pub fn array_primordial_rooted(
        &mut self,
        method: crate::ArrayPrimordial,
        this: RootId,
        args: &[RootId],
    ) -> Result<RootId, RootedError> {
        let result = self.vm.embedding_array_primordial(method, this, args);
        self.completion(result)
    }

    /// Apply ToNumeric and the shared ++/-- numeric update, preserving BigInt.
    pub fn numeric_update_rooted(
        &mut self,
        value: RootId,
        decrement: bool,
    ) -> Result<RootId, RootedError> {
        let result = self.vm.embedding_numeric_update(value, decrement);
        self.completion(result)
    }

    /// Apply ordinary subtraction, including guest conversion hooks and BigInt checks.
    pub fn subtract_rooted(&mut self, left: RootId, right: RootId) -> Result<RootId, RootedError> {
        let result = self.vm.embedding_subtract(left, right);
        self.completion(result)
    }

    /// Apply the shared greater-than operation, including string/BigInt
    /// comparison and ordinary guest primitive-conversion hooks.
    pub fn greater_than_rooted(
        &mut self,
        left: RootId,
        right: RootId,
    ) -> Result<bool, RootedError> {
        let result = self.vm.embedding_greater_than(left, right);
        result.map_err(|error| self.error(error))
    }

    /// Apply shared >=, preserving conversion order, NaN and BigInt semantics.
    pub fn greater_equal_rooted(
        &mut self,
        left: RootId,
        right: RootId,
    ) -> Result<bool, RootedError> {
        let result = self.vm.embedding_greater_equal(left, right);
        result.map_err(|error| self.error(error))
    }

    /// Apply shared bitwise OR, preserving ToNumeric hooks and BigInt errors.
    pub fn bitwise_or_rooted(
        &mut self,
        left: RootId,
        right: RootId,
    ) -> Result<RootId, RootedError> {
        let result = self.vm.embedding_bitwise_or(left, right);
        self.completion(result)
    }

    /// Acquire the shared VM iterator protocol and cache its next method once.
    pub fn iterator_rooted(&mut self, source: RootId) -> Result<RootedIterator, RootedError> {
        let result = self.vm.embedding_iterator_record(source);
        let (iterator, next) = result.map_err(|error| self.error(error))?;
        self.roots.extend([iterator, next]);
        Ok(RootedIterator { iterator, next })
    }

    pub fn iterator_step_rooted(
        &mut self,
        iterator: &RootedIterator,
    ) -> Result<Option<RootId>, RootedError> {
        let result = self
            .vm
            .embedding_iterator_step(iterator.iterator, iterator.next);
        let value = result.map_err(|error| self.error(error))?;
        Ok(value.map(|value| self.scoped_value(value)))
    }

    pub fn iterator_close_rooted(&mut self, iterator: &RootedIterator) -> Result<(), RootedError> {
        let result = self.vm.embedding_iterator_close(iterator.iterator);
        let value = self.completion(result)?;
        self.release_root(value);
        Ok(())
    }

    /// Apply ToBoolean without invoking guest coercion hooks.
    /// Orders `items` so none is "less" than one before it: less is `comparator(a, b)`'s truth
    /// under `truth`, or the `<` operator without a comparator. Each comparison is one prepared
    /// call, holding no root.
    pub fn sort_by_less(
        &mut self,
        items: &mut [RootId],
        comparator: Option<RootId>,
        truth: crate::staged::TruthRule,
    ) -> Result<(), RootedError> {
        let result = self.vm.embedding_sort_by_less(items, comparator, truth);
        result.map_err(|error| self.error(error))
    }

    pub fn truthy_rooted(&mut self, root: RootId) -> Result<bool, RootedError> {
        self.vm
            .embedding_truthy(root)
            .map_err(|error| self.error(error))
    }

    /// Compare with SameValue: NaN equals itself and signed zeros differ.
    pub fn same_value_rooted(&mut self, left: RootId, right: RootId) -> Result<bool, RootedError> {
        self.vm
            .embedding_same_value(left, right)
            .map_err(|error| self.error(error))
    }

    /// Whether two values are provably the same plain data (`Vm::plain_data_equal`): the same
    /// value, or dense arrays and ordinary objects of the intrinsic prototypes, holding only
    /// string-keyed data properties, with the same enumerable keys and pairwise the same
    /// plain data. Observes nothing; `false` proves nothing.
    pub fn plain_data_equal_rooted(
        &mut self,
        left: RootId,
        right: RootId,
    ) -> Result<bool, RootedError> {
        self.vm
            .embedding_plain_data_equal(left, right)
            .map_err(|error| self.error(error))
    }

    /// Apply JavaScript abstract equality, preserving coercion effects and throws.
    pub fn equal_rooted(&mut self, left: RootId, right: RootId) -> Result<bool, RootedError> {
        self.vm
            .embedding_equal(left, right)
            .map_err(|error| self.error(error))
    }

    pub fn array_rooted(&mut self, values: &[RootId]) -> Result<RootId, RootedError> {
        let result = self.vm.create_embedding_array(values);
        self.completion(result)
    }

    pub fn boolean(&mut self, value: bool) -> RootId {
        self.scoped_value(if value { Value::TRUE } else { Value::FALSE })
    }

    pub fn symbol_rooted(&mut self, description: Option<&str>) -> RootId {
        let description = description.map(str::to_owned);
        let symbol = self.vm.embedding_symbol(description);
        self.scoped_value(symbol)
    }

    /// Create a native host-private symbol. Explicit key operations work, while
    /// ordinary reflection and property copying never expose the key.
    pub fn private_symbol_rooted(&mut self, description: Option<&str>) -> RootId {
        let symbol = self
            .vm
            .embedding_private_symbol(description.map(str::to_owned));
        self.scoped_value(symbol)
    }

    pub fn null(&mut self) -> RootId {
        self.scoped_value(Value::NULL)
    }

    pub fn error_rooted(&mut self, message: &str) -> Result<RootId, RootedError> {
        let result = self
            .vm
            .create_embedding_exception(crate::heap::Native::Error, message);
        self.completion(result)
    }

    pub fn type_error_rooted(&mut self, message: &str) -> Result<RootId, RootedError> {
        let result = self
            .vm
            .create_embedding_exception(crate::heap::Native::TypeError, message);
        self.completion(result)
    }

    pub fn syntax_error_rooted(&mut self, message: &str) -> Result<RootId, RootedError> {
        let result = self
            .vm
            .create_embedding_exception(crate::heap::Native::SyntaxError, message);
        self.completion(result)
    }

    pub fn range_error_rooted(&mut self, message: &str) -> Result<RootId, RootedError> {
        let result = self
            .vm
            .create_embedding_exception(crate::heap::Native::RangeError, message);
        self.completion(result)
    }

    /// Produce the same non-coercing diagnostic description as Runtime.
    pub fn detail_string_rooted(&mut self, value: RootId) -> Result<String, RootedError> {
        self.vm
            .embedding_detail_string(value)
            .map_err(|error| self.error(error))
    }

    /// The VM's unforgeable Error brand, without guest property access.
    pub fn is_error_rooted(&mut self, value: RootId) -> Result<bool, RootedError> {
        self.vm
            .embedding_is_error(value)
            .map_err(|error| self.error(error))
    }

    /// Check callability without coercion or invoking guest code.
    pub fn is_callable_rooted(&mut self, root: RootId) -> Result<bool, RootedError> {
        self.vm
            .embedding_is_callable(root)
            .map_err(|error| self.error(error))
    }

    /// Check whether a rooted value has JavaScript `typeof value === "object"`.
    pub fn is_object_rooted(&mut self, root: RootId) -> Result<bool, RootedError> {
        self.vm
            .embedding_is_object(root)
            .map_err(|error| self.error(error))
    }

    pub fn number(&mut self, value: f64) -> RootId {
        self.scoped_value(Value::number(value))
    }

    /// Create an exact integer primitive without consulting the guest BigInt binding.
    pub fn bigint_rooted(&mut self, value: i128) -> RootId {
        let root = self.vm.bigint_rooted(value);
        self.roots.push(root);
        root
    }

    pub fn string_rooted(&mut self, text: &str) -> RootId {
        let root = self.vm.string_rooted(text);
        self.roots.push(root);
        root
    }

    /// Create a JavaScript string from text decoded out of data (a file's or a buffer's
    /// bytes), which is not looked up among the atoms as `string_rooted`'s property keys are:
    /// hashing a long decoded text to find no atom cost as much as copying it.
    pub fn decoded_string_rooted(&mut self, text: &str) -> RootId {
        let root = self.vm.decoded_string_rooted(text);
        self.roots.push(root);
        root
    }

    /// Create a JavaScript string from UTF-16 code units without Unicode-scalar loss.
    pub fn string_units_rooted(&mut self, units: &[u16]) -> RootId {
        let root = self.vm.string_units_rooted(units);
        self.roots.push(root);
        root
    }

    /// Create an ordinary object with the active realm's intrinsic prototype.
    pub fn object_rooted(&mut self) -> Result<RootId, RootedError> {
        let result = self.vm.create_embedding_object();
        self.completion(result)
    }

    /// The ordinary object `{ [names[0]]: values[0], ... }`, made at its final shape
    /// (`Vm::create_embedding_record`), as an object literal makes it, or with a null prototype.
    pub fn record_rooted(
        &mut self,
        null_prototype: bool,
        names: &'static [&'static str],
        values: &[RootId],
    ) -> Result<RootId, RootedError> {
        let result = self
            .vm
            .create_embedding_record(null_prototype, names, values);
        self.completion(result)
    }

    /// Create a plain object whose `[[Prototype]]` is null.
    pub fn null_object_rooted(&mut self) -> Result<RootId, RootedError> {
        let result = self.vm.create_embedding_null_object();
        self.completion(result)
    }

    /// Look up an inline-fast `Math` native function (`sqrt`, `floor`, etc.) scoped to this context.
    pub fn math_native_rooted(&mut self, name: &str) -> Option<RootId> {
        const MATH_NATIVES: &[(&str, crate::heap::Native)] = &[
            ("abs", crate::heap::Native::MathAbs),
            ("acos", crate::heap::Native::MathAcos),
            ("asin", crate::heap::Native::MathAsin),
            ("atan", crate::heap::Native::MathAtan),
            ("atan2", crate::heap::Native::MathAtan2),
            ("ceil", crate::heap::Native::MathCeil),
            ("cos", crate::heap::Native::MathCos),
            ("exp", crate::heap::Native::MathExp),
            ("floor", crate::heap::Native::MathFloor),
            ("log", crate::heap::Native::MathLog),
            ("log10", crate::heap::Native::MathLog10),
            ("max", crate::heap::Native::MathMax),
            ("min", crate::heap::Native::MathMin),
            ("pow", crate::heap::Native::MathPow),
            ("random", crate::heap::Native::MathRandom),
            ("sin", crate::heap::Native::MathSin),
            ("sqrt", crate::heap::Native::MathSqrt),
            ("tan", crate::heap::Native::MathTan),
        ];
        let (_, kind) = MATH_NATIVES.iter().find(|(entry, _)| *entry == name)?;
        let value = self.vm.native_value(*kind);
        Some(self.scoped_value(value))
    }

    pub(crate) fn finish_error(&self, mut error: RootedError) -> JsError {
        match error.exception {
            Some(root) => match self.vm.embedding_value(root) {
                Ok(value) => {
                    error.error.replace_thrown_value(value);
                    error.error
                }
                Err(error) => error,
            },
            None if error.error.thrown_value().is_some() => JsError(error.error.to_string().into()),
            None => error.error,
        }
    }
}
