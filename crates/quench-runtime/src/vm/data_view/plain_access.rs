//! DataView element access on the plain path: the element accesses whose ToNumber, ToIndex and
//! bounds checks read nothing and raise nothing. Every other call is left to `data_view_native`.

use super::*;
use crate::heap::BufferState;

impl Vm {
    /// A DataView element get or set other than the BigInt ones, when it runs no guest code
    /// and raises nothing: a DataView receiver of fixed length, an index (and a set's value)
    /// whose ToNumber reads nothing (`Value::immediate_number`) and whose ToIndex is in range,
    /// an element inside the view, and a buffer this heap owns that holds the view (writable
    /// for a set). The endianness argument's ToBoolean reads nothing either. Then it is what C
    /// does: one read of the view, one of its buffer, a bounds check, and the load or store
    /// with its byte swap. `None` leaves the call to `data_view_native`, which raises what this
    /// declines.
    pub fn plain_data_view_access(
        &mut self,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Option<Value> {
        if data_view_setter(native) {
            self.plain_data_view_set(native, this, args)
        } else {
            self.plain_data_view_get(native, this, args)
        }
    }

    // One match per direction, one arm per element type, so each inlined copy folds its width,
    // direction and conversion; no second call level per access.
    #[inline]
    fn plain_data_view_get(
        &mut self,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Option<Value> {
        match native {
            Native::DataViewGetUint8 => {
                self.data_view_access_of(Native::DataViewGetUint8, this, args)
            }
            Native::DataViewGetInt8 => {
                self.data_view_access_of(Native::DataViewGetInt8, this, args)
            }
            Native::DataViewGetUint16 => {
                self.data_view_access_of(Native::DataViewGetUint16, this, args)
            }
            Native::DataViewGetInt16 => {
                self.data_view_access_of(Native::DataViewGetInt16, this, args)
            }
            Native::DataViewGetUint32 => {
                self.data_view_access_of(Native::DataViewGetUint32, this, args)
            }
            Native::DataViewGetInt32 => {
                self.data_view_access_of(Native::DataViewGetInt32, this, args)
            }
            Native::DataViewGetFloat16 => {
                self.data_view_access_of(Native::DataViewGetFloat16, this, args)
            }
            Native::DataViewGetFloat32 => {
                self.data_view_access_of(Native::DataViewGetFloat32, this, args)
            }
            Native::DataViewGetFloat64 => {
                self.data_view_access_of(Native::DataViewGetFloat64, this, args)
            }
            _ => None,
        }
    }

    #[inline]
    fn plain_data_view_set(
        &mut self,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Option<Value> {
        match native {
            Native::DataViewSetUint8 => {
                self.data_view_access_of(Native::DataViewSetUint8, this, args)
            }
            Native::DataViewSetInt8 => {
                self.data_view_access_of(Native::DataViewSetInt8, this, args)
            }
            Native::DataViewSetUint16 => {
                self.data_view_access_of(Native::DataViewSetUint16, this, args)
            }
            Native::DataViewSetInt16 => {
                self.data_view_access_of(Native::DataViewSetInt16, this, args)
            }
            Native::DataViewSetUint32 => {
                self.data_view_access_of(Native::DataViewSetUint32, this, args)
            }
            Native::DataViewSetInt32 => {
                self.data_view_access_of(Native::DataViewSetInt32, this, args)
            }
            Native::DataViewSetFloat16 => {
                self.data_view_access_of(Native::DataViewSetFloat16, this, args)
            }
            Native::DataViewSetFloat32 => {
                self.data_view_access_of(Native::DataViewSetFloat32, this, args)
            }
            Native::DataViewSetFloat64 => {
                self.data_view_access_of(Native::DataViewSetFloat64, this, args)
            }
            _ => None,
        }
    }

    /// `plain_data_view_access` inlined into a caller that knows `native`: the width, the
    /// direction and the element conversion fold to constants, leaving the view read, the
    /// bounds check and the load or store.
    #[inline(always)]
    pub fn data_view_access_of(
        &mut self,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Option<Value> {
        let width = data_view_plain_width(native)?;
        let (buffer, offset, length) = self.plain_view(this)?;
        let index = data_view_plain_index(args.first().copied().unwrap_or(Value::UNDEFINED))?;
        if index.checked_add(width)? > length {
            return None;
        }
        let setter = data_view_setter(native);
        let endian = args.get(data_view_endian_argument(setter));
        let access = ElementAccess {
            buffer,
            offset,
            length,
            index,
            width,
            little_endian: width > DATA_VIEW_BYTE_WIDTH
                && endian
                    .is_some_and(|value| value.as_bool().unwrap_or_else(|| self.truthy(*value))),
        };
        if setter {
            self.plain_element_set(native, access, args)
        } else {
            self.plain_element_get(native, access)
        }
    }

    /// The receiver's view as a plain access reads it: its buffer, byte offset and fixed length.
    #[inline]
    fn plain_view(&self, this: Value) -> Option<(Value, usize, usize)> {
        let Some(Cell::DataView {
            buffer,
            object,
            length,
        }) = self.heap.get(this)
        else {
            return None;
        };
        Some((*buffer, object.offset, length.get()?))
    }

    /// The plain get: the element read from an owned buffer that holds the view.
    #[inline]
    fn plain_element_get(&self, native: Native, access: ElementAccess) -> Option<Value> {
        let view_end = access.view_end()?;
        let Some(Cell::ArrayBuffer { bytes, state, .. }) = self.heap.get(access.buffer)
        else {
            return None;
        };
        if state.detached() {
            return None;
        }
        let bytes = bytes.owned().filter(|bytes| view_end <= bytes.len())?;
        Some(Value::number(crate::staged::typed_view::data_view_get(
            &bytes[access.offset..view_end],
            access.index,
            data_view_kind(native),
            access.little_endian,
        )?))
    }

    /// The plain set: the Number value written into a mutable buffer that holds the view.
    #[inline]
    fn plain_element_set(
        &mut self,
        native: Native,
        access: ElementAccess,
        args: &[Value],
    ) -> Option<Value> {
        let view_end = access.view_end()?;
        let number = args.get(DATA_VIEW_VALUE_ARGUMENT)?.immediate_number()?;
        let Some(Cell::ArrayBuffer { bytes, state, .. }) = self.heap.buffer_bytes_mut(access.buffer)
        else {
            return None;
        };
        if state.detached() || state.immutable() {
            return None;
        }
        let bytes = bytes
            .mut_in_lane()
            .filter(|bytes| view_end <= bytes.len())?;
        crate::staged::typed_view::data_view_set(
            &mut bytes[access.offset..view_end],
            access.index,
            data_view_kind(native),
            number,
            access.little_endian,
        )?;
        Some(Value::UNDEFINED)
    }
}

/// ToIndex of `index` when it reads nothing: an int32 as itself, any other immediate number
/// through `to_index`.
#[inline(always)]
fn data_view_plain_index(index: Value) -> Option<usize> {
    match index.as_int() {
        Some(int) => usize::try_from(int).ok(),
        None => crate::units::to_index(index.immediate_number()?),
    }
}

/// The bytes a DataView element `native` other than the BigInt ones gets or sets; `None` for
/// any other native.
#[inline(always)]
fn data_view_plain_width(native: Native) -> Option<usize> {
    let bigint = matches!(
        native,
        Native::DataViewGetBigInt64
            | Native::DataViewGetBigUint64
            | Native::DataViewSetBigInt64
            | Native::DataViewSetBigUint64
    );
    (data_view_element(native) && !bigint).then(|| data_view_width(native))
}
