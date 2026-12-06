//! TypedArray search and join: `includes`, `indexOf`, `join`, and `toString`.

use super::*;

impl Vm {
    pub(super) fn typed_array_search(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
        length: usize,
        buffer: Value,
    ) -> Result<Value, JsError> {
        if length == 0 {
            return Ok(if native == Native::Uint8ArrayIncludes {
                Value::FALSE
            } else {
                Value::number(-1.0)
            });
        }
        let search = args.first().copied().unwrap_or(Value::UNDEFINED);
        let from = self.typed_array_relative_index(p, args.get(1), length)?;
        let invalid_view =
            self.typed_array_out_of_bounds(this) || self.array_buffer_detached(buffer);
        if native == Native::Uint8ArrayIndexOf && invalid_view {
            return Ok(Value::number(-1.0));
        }
        let current_length = if native == Native::Uint8ArrayIncludes {
            length
        } else {
            self.typed_array_length(this)
                .unwrap_or_default()
                .min(length)
        };
        // A Number search over a Number kind is the staged search over the elements
        // (`typed_array_find_number`); any other search takes the general comparison.
        let found = self.typed_array_find_index(this, native, search, from, current_length);
        Ok(search_result(native, found))
    }

    pub(super) fn typed_array_find_index(
        &mut self,
        this: Value,
        native: Native,
        search: Value,
        from: usize,
        current_length: usize,
    ) -> Option<usize> {
        match search.as_number() {
            Some(number)
                if self
                    .typed_array_kind(this)
                    .is_some_and(|kind| !kind.is_bigint()) =>
            {
                self.typed_array_find_number(
                    this,
                    from,
                    current_length,
                    number,
                    native == Native::Uint8ArrayIncludes,
                )
            }
            _ => (from..current_length).find(|index| {
                let Some(value) = self.typed_array_get(this, *index) else {
                    return false;
                };
                if native == Native::Uint8ArrayIncludes {
                    self.same_value_zero(value, search)
                } else {
                    self.strict_equal(value, search)
                }
            }),
        }
    }

    pub(super) fn typed_array_join(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
        length: usize,
    ) -> Result<Value, JsError> {
        let separator = if native == Native::Uint8ArrayToString {
            ",".to_owned()
        } else {
            match args.first().copied() {
                Some(value) if !value.is_undefined() => self.to_string(p, value)?,
                None => ",".to_owned(),
                Some(_) => ",".to_owned(),
            }
        };
        let mut result = String::new();
        for index in 0..length {
            if index > 0 {
                result.push_str(&separator);
            }
            let value = self
                .typed_array_get(this, index)
                .unwrap_or(Value::UNDEFINED);
            if value.is_null() || value.is_undefined() {
                continue;
            }
            result.push_str(&self.to_string(p, value)?);
        }
        Ok(self.core.heap.alloc_string(result.into()))
    }
}

/// The result of `includes` (a Boolean) or `indexOf` (the index, or -1) for the `found` index.
fn search_result(native: Native, found: Option<usize>) -> Value {
    if native == Native::Uint8ArrayIncludes {
        if found.is_some() {
            Value::TRUE
        } else {
            Value::FALSE
        }
    } else {
        Value::number(found.map_or(-1.0, |index| index as f64))
    }
}
