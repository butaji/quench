//! object descriptor builtins: typed array definition.

use super::*;

impl Vm {
    pub(in crate::vm) fn typed_array_index_key(key: &str) -> TypedArrayIndexKey {
        if key == "-0" {
            return TypedArrayIndexKey::Invalid;
        }
        let number = match key {
            "NaN" => f64::NAN,
            "Infinity" => f64::INFINITY,
            "-Infinity" => f64::NEG_INFINITY,
            _ => match key.parse::<f64>() {
                Ok(number) => number,
                Err(_) => return TypedArrayIndexKey::NotCanonical,
            },
        };
        if super::super::number::number_to_decimal(number) != key {
            return TypedArrayIndexKey::NotCanonical;
        }
        if !number.is_finite() || number < 0.0 || number.fract() != 0.0 || number > MAX_SAFE_INTEGER
        {
            return TypedArrayIndexKey::Invalid;
        }
        TypedArrayIndexKey::Index(number as usize)
    }

    pub(in crate::vm) fn define_typed_array_property(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        index: usize,
        descriptor: PropertyDescriptorRecord,
    ) -> Result<bool, JsError> {
        let invalid_kind = descriptor.has_accessor_fields();
        let invalid_attributes = descriptor.writable == Some(false)
            || descriptor.enumerable == Some(false)
            || descriptor.configurable == Some(false);
        if invalid_kind || invalid_attributes {
            return Ok(false);
        }
        if self.typed_array_length(target).is_none_or(|length| index >= length) {
            return Ok(false);
        }
        if let Some(value) = descriptor.value
            && !self.typed_array_set(p, target, index, value)?
        {
            return Ok(false);
        }
        Ok(true)
    }
}
