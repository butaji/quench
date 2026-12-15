//! DataView element access on the native path: the checks before an access and the read or
//! write of its element.

use super::*;
use crate::heap::BufferState;

impl Vm {
    /// The checks a DataView element access makes before it reads or writes, in their order: an
    /// immutable buffer refuses a set, the index is ToIndex'd, a get refuses a detached view, and
    /// a get whose element runs past the view's end is a range error.
    pub(super) fn data_view_element_access(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        (buffer, offset, length): (Value, usize, usize),
        args: &[Value],
    ) -> Result<ElementAccess, JsError> {
        let setter = data_view_setter(native);
        if setter && self.buffer_is_immutable(buffer) {
            return Err(self.expected_error(p, Expected::CannotWriteToAnImmutableArrayBuffer));
        }
        let index = self.data_view_index(p, args.first().copied())?;
        if !setter && self.array_buffer_out_of_bounds(buffer, offset, length) {
            return Err(self.expected_error(p, Expected::DetachedDataView));
        }
        let width = data_view_width(native);
        let endian = args.get(data_view_endian_argument(setter));
        let access = ElementAccess {
            buffer,
            offset,
            length,
            index,
            width,
            little_endian: width > DATA_VIEW_BYTE_WIDTH
                && endian.is_some_and(|value| self.truthy(*value)),
        };
        if !setter && access.past_view() {
            return Err(self.range_error(p, "Offset is outside the bounds of the DataView".into()));
        }
        Ok(access)
    }

    /// Whether `buffer` is an immutable ArrayBuffer, which no DataView may write.
    fn buffer_is_immutable(&self, buffer: Value) -> bool {
        matches!(
            self.heap.get(buffer),
            Some(Cell::ArrayBuffer {
                state: BufferState::Immutable,
                ..
            })
        )
    }

    /// A DataView get method's result: the element as a Number, or as a BigInt for the 64-bit
    /// types.
    pub(super) fn data_view_get_element(
        &mut self,
        native: Native,
        access: ElementAccess,
    ) -> Result<Value, JsError> {
        if matches!(
            native,
            Native::DataViewGetBigInt64 | Native::DataViewGetBigUint64
        ) {
            return self.data_view_get_bigint(native, access);
        }
        let number = self.data_view_read_number(
            access.buffer,
            access.position(),
            data_view_kind(native),
            access.little_endian,
        )?;
        Ok(Value::number(number))
    }

    /// A BigInt64 or BigUint64 get: the field read unsigned, then wrapped into the signed range
    /// for BigInt64.
    fn data_view_get_bigint(
        &mut self,
        native: Native,
        access: ElementAccess,
    ) -> Result<Value, JsError> {
        let unsigned = num_bigint::BigInt::from(self.data_view_read(
            access.buffer,
            access.position(),
            access.width,
            access.little_endian,
        )?);
        let value = if native == Native::DataViewGetBigInt64 {
            let sign = num_bigint::BigInt::from(1_u8) << BIGINT64_SIGN_BIT;
            if unsigned >= sign {
                unsigned - (num_bigint::BigInt::from(1_u8) << BIGINT64_WIDTH_BITS)
            } else {
                unsigned
            }
        } else {
            unsigned
        };
        Ok(self.heap.alloc(Cell::bigint(value)))
    }

    /// A DataView set method: converts its value argument, checks the element's view, then
    /// writes the element.
    pub(super) fn data_view_set_element(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        access: ElementAccess,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let argument = args
            .get(DATA_VIEW_VALUE_ARGUMENT)
            .copied()
            .unwrap_or(Value::UNDEFINED);
        if matches!(
            native,
            Native::DataViewSetBigInt64 | Native::DataViewSetBigUint64
        ) {
            return self.data_view_set_bigint(p, access, argument);
        }
        let number = self.to_number(p, argument)?;
        self.require_element_in_view(p, access)?;
        self.data_view_write_number(
            access.buffer,
            access.position(),
            data_view_kind(native),
            number,
            access.little_endian,
        )?;
        Ok(Value::UNDEFINED)
    }

    /// A BigInt64 or BigUint64 set: the value wrapped modulo 2^64, then written.
    fn data_view_set_bigint(
        &mut self,
        p: &ResidualProgram,
        access: ElementAccess,
        argument: Value,
    ) -> Result<Value, JsError> {
        let value = self.to_bigint(p, argument)?;
        let modulus =
            num_bigint::BigInt::from(1_u8) << (DATA_VIEW_DOUBLE_WIDTH * u8::BITS as usize);
        let bits = ((value % &modulus) + &modulus) % &modulus;
        self.require_element_in_view(p, access)?;
        self.data_view_write(
            access.buffer,
            access.position(),
            access.width,
            bits.try_into().unwrap_or(0),
            access.little_endian,
        )?;
        Ok(Value::UNDEFINED)
    }

    /// The check a write makes before it stores: the element lies within an attached view.
    fn require_element_in_view(
        &mut self,
        p: &ResidualProgram,
        access: ElementAccess,
    ) -> Result<(), JsError> {
        if access.past_view()
            || self.array_buffer_out_of_bounds(access.buffer, access.offset, access.length)
        {
            return Err(self.data_view_write_error(p, access.buffer, access.offset, access.length));
        }
        Ok(())
    }
}
