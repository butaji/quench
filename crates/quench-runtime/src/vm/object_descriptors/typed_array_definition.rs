//! object descriptor builtins: typed array definition.

use super::*;
use crate::api::DescriptorFields;

impl Vm {
    pub(in crate::vm) fn typed_array_index_key(key: &str) -> TypedArrayIndexKey {
        if key == "-0" {
            return TypedArrayIndexKey::Invalid;
        }
        let Some(number) = Self::numeric_key_value(key) else {
            return TypedArrayIndexKey::NotCanonical;
        };
        if super::super::number::number_to_decimal(number) != key {
            return TypedArrayIndexKey::NotCanonical;
        }
        if Self::index_out_of_range(number) {
            return TypedArrayIndexKey::Invalid;
        }
        TypedArrayIndexKey::Index(number as usize)
    }

    /// The number a string key spells, `None` where it is no number at all.
    fn numeric_key_value(key: &str) -> Option<f64> {
        match key {
            "NaN" => Some(f64::NAN),
            "Infinity" => Some(f64::INFINITY),
            "-Infinity" => Some(f64::NEG_INFINITY),
            _ => key.parse::<f64>().ok(),
        }
    }

    /// Whether a canonical numeric `number` is no valid integer index of a typed array: not finite,
    /// negative, fractional, or beyond the safe integers.
    fn index_out_of_range(number: f64) -> bool {
        !number.is_finite() || number < 0.0 || number.fract() != 0.0 || number > MAX_SAFE_INTEGER
    }

    pub(in crate::vm) fn define_typed_array_property(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        index: usize,
        descriptor: DescriptorFields<Value>,
    ) -> Result<bool, JsError> {
        let invalid_kind = descriptor.has_accessor_fields();
        let invalid_attributes = descriptor.writable == Some(false)
            || descriptor.enumerable == Some(false)
            || descriptor.configurable == Some(false);
        if invalid_kind || invalid_attributes {
            return Ok(false);
        }
        if self
            .typed_array_length(target)
            .is_none_or(|length| index >= length)
        {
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
