//! TypedArray element access: value conversion.

use super::*;

impl Vm {
    /// `typed_array_copy_elements` of `length` Number elements of another kind, made on the
    /// bytes: each source element (`staged::typed_elements::element_number`) converted as its
    /// write converts a Number (`staged::typed_elements::element_word`), a run reading the source's bytes before writing
    /// any, as the spec's clone of a shared source does. `false`, writing nothing, where either
    /// range lies past its buffer, which the element copy then decides.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn typed_array_convert_numbers(
        &mut self,
        source_buffer: Value,
        source_offset: usize,
        source_kind: TypedArrayKind,
        target_buffer: Value,
        target_offset: usize,
        target_kind: TypedArrayKind,
        length: usize,
    ) -> bool {
        let (source_width, target_width) = (source_kind.width(), target_kind.width());
        let Some(Cell::ArrayBuffer {
            bytes,
            detached: false,
            ..
        }) = self.heap.get(source_buffer)
        else {
            return false;
        };
        let source_end = length
            .checked_mul(source_width)
            .and_then(|bytes| bytes.checked_add(source_offset));
        let Some(source) =
            source_end.and_then(|end| bytes.read().get(source_offset..end).map(<[u8]>::to_vec))
        else {
            return false;
        };
        let Some(Cell::ArrayBuffer {
            bytes,
            detached: false,
            ..
        }) = self.heap.get_mut(target_buffer)
        else {
            return false;
        };
        let target_end = length
            .checked_mul(target_width)
            .and_then(|bytes| bytes.checked_add(target_offset));
        let Some(target_end) = target_end.filter(|end| *end <= bytes.len()) else {
            return false;
        };
        let mut target = bytes.make_mut();
        let target = &mut target[target_offset..target_end];
        Self::typed_array_convert_elements(&source, source_kind, target, target_kind);
        true
    }

    pub(in crate::vm) fn typed_array_convert_value(
        &mut self,
        p: &ResidualProgram,
        kind: TypedArrayKind,
        value: Value,
    ) -> Result<TypedArrayElement, JsError> {
        match kind {
            TypedArrayKind::BigInt64 | TypedArrayKind::BigUint64 => {
                // A BigInt primitive needs no ToPrimitive and no num_bigint copy.
                if let Some(Cell::BigInt(value)) = self.heap.get(value) {
                    return Ok(TypedArrayElement::BigInt(value.wrapping_u64()));
                }
                let value = self.to_bigint(p, value)?;
                let low = value.iter_u64_digits().next().unwrap_or(0);
                let bits = if value.sign() == num_bigint::Sign::Minus {
                    low.wrapping_neg()
                } else {
                    low
                };
                Ok(TypedArrayElement::BigInt(bits))
            }
            _ => self.to_number(p, value).map(TypedArrayElement::Number),
        }
    }
}
