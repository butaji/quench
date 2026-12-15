//! TypedArray element access: value conversion.

use super::*;
use crate::heap::BufferState;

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
        let Some(source) =
            self.copy_source_run(source_buffer, source_offset, length, source_kind.width())
        else {
            return false;
        };
        let Some(Cell::ArrayBuffer { bytes, state, .. }) = self.heap.get_mut(target_buffer)
        else {
            return false;
        };
        if state.detached() {
            return false;
        }
        let target_end = length
            .checked_mul(target_kind.width())
            .and_then(|bytes| bytes.checked_add(target_offset));
        let Some(target_end) = target_end.filter(|end| *end <= bytes.len()) else {
            return false;
        };
        let mut target = bytes.make_mut();
        let target = &mut target[target_offset..target_end];
        Self::typed_array_convert_elements(&source, source_kind, target, target_kind);
        true
    }

    /// The `length` elements of `width` bytes at `offset` in the attached buffer `buffer`, copied out;
    /// `None` when the buffer is detached or the range lies past its bytes.
    fn copy_source_run(
        &self,
        buffer: Value,
        offset: usize,
        length: usize,
        width: usize,
    ) -> Option<Vec<u8>> {
        let Some(Cell::ArrayBuffer { bytes, state, .. }) = self.heap.get(buffer)
        else {
            return None;
        };
        if state.detached() {
            return None;
        }
        let end = length.checked_mul(width)?.checked_add(offset)?;
        bytes.read().get(offset..end).map(<[u8]>::to_vec)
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
