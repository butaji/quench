use super::native_rows::Holder;
use super::*;

mod element_read_write;
mod installation;

const DATA_VIEW_ACCESSORS: &[(&str, Native)] = &[
    ("buffer", Native::DataViewBufferGetter),
    ("byteLength", Native::DataViewByteLengthGetter),
    ("byteOffset", Native::DataViewByteOffsetGetter),
];
const DATA_VIEW_BYTE_WIDTH: usize = 1;
/// A BigInt64 read's sign bit is the 63rd, and its modulus is 2^64.
const BIGINT64_SIGN_BIT: usize = 63;
const BIGINT64_WIDTH_BITS: usize = 64;
const DATA_VIEW_SHORT_WIDTH: usize = 2;
const DATA_VIEW_WORD_WIDTH: usize = 4;
const DATA_VIEW_DOUBLE_WIDTH: usize = 8;
const DATA_VIEW_VALUE_ARGUMENT: usize = 1;
const DATA_VIEW_GET_ENDIAN_ARGUMENT: usize = 1;
const DATA_VIEW_SET_ENDIAN_ARGUMENT: usize = 2;

impl Vm {
    /// A `TypeError` for a detached `buffer`.
    fn require_attached_buffer(
        &mut self,
        p: &ResidualProgram,
        buffer: Value,
    ) -> Result<(), JsError> {
        if self.array_buffer_detached(buffer) {
            return Err(self.type_error(p, "Cannot use a detached ArrayBuffer".into()));
        }
        Ok(())
    }

    fn data_view_index(
        &mut self,
        p: &ResidualProgram,
        value: Option<Value>,
    ) -> Result<usize, JsError> {
        let number = self.to_number(p, value.unwrap_or(Value::UNDEFINED))?;
        crate::units::to_index(number)
            .ok_or_else(|| self.range_error(p, "DataView index is out of range".into()))
    }

    pub(super) fn data_view_view(&self, object: Value) -> Option<(Value, usize, usize)> {
        match self.heap.get(object) {
            Some(Cell::DataView {
                buffer,
                object,
                length,
                ..
            }) => Some((
                *buffer,
                object.offset,
                length
                    .get()
                    .unwrap_or_else(|| match self.heap.get(*buffer) {
                        Some(Cell::ArrayBuffer { bytes, .. }) => {
                            bytes.len().saturating_sub(object.offset)
                        }
                        _ => 0,
                    }),
            )),
            _ => None,
        }
    }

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
        // One match, one arm per element type, so each inlined copy folds its width,
        // direction and conversion; no second call level or setter test per access.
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
        let Some(Cell::DataView {
            buffer,
            object,
            length,
        }) = self.heap.get(this)
        else {
            return None;
        };
        let (buffer, offset, length) = (*buffer, object.offset, length.get()?);
        let index = data_view_plain_index(args.first().copied().unwrap_or(Value::UNDEFINED))?;
        if index.checked_add(width)? > length {
            return None;
        }
        let kind = data_view_kind(native);
        let setter = data_view_setter(native);
        let endian = args.get(if setter {
            DATA_VIEW_SET_ENDIAN_ARGUMENT
        } else {
            DATA_VIEW_GET_ENDIAN_ARGUMENT
        });
        let little_endian = width > DATA_VIEW_BYTE_WIDTH
            && endian.is_some_and(|value| value.as_bool().unwrap_or_else(|| self.truthy(*value)));
        let view_end = offset.checked_add(length)?;
        if setter {
            let number = args.get(DATA_VIEW_VALUE_ARGUMENT)?.immediate_number()?;
            let Some(Cell::ArrayBuffer {
                bytes,
                detached: false,
                immutable: false,
                ..
            }) = self.heap.buffer_bytes_mut(buffer)
            else {
                return None;
            };
            let bytes = bytes
                .mut_in_lane()
                .filter(|bytes| view_end <= bytes.len())?;
            crate::staged::typed_view::data_view_set(
                &mut bytes[offset..view_end],
                index,
                kind,
                number,
                little_endian,
            )?;
            return Some(Value::UNDEFINED);
        }
        let Some(Cell::ArrayBuffer {
            bytes,
            detached: false,
            ..
        }) = self.heap.get(buffer)
        else {
            return None;
        };
        let bytes = bytes.owned().filter(|bytes| view_end <= bytes.len())?;
        Some(Value::number(crate::staged::typed_view::data_view_get(
            &bytes[offset..view_end],
            index,
            kind,
            little_endian,
        )?))
    }

    pub(super) fn data_view_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if native == Native::DataViewBufferGetter {
            return self
                .data_view_view(this)
                .map(|(buffer, _, _)| buffer)
                .ok_or_else(|| {
                    self.type_error(
                        p,
                        "DataView accessor called on incompatible receiver".into(),
                    )
                });
        }
        let (buffer, offset, length) = self.data_view_view(this).ok_or_else(|| {
            self.type_error(p, "DataView method called on incompatible receiver".into())
        })?;
        let is_setter = data_view_setter(native);
        if native == Native::DataViewByteLengthGetter || native == Native::DataViewByteOffsetGetter
        {
            if self.array_buffer_out_of_bounds(buffer, offset, length) {
                return Err(self.type_error(p, "Detached DataView".into()));
            }
            return Ok(Value::number(
                if native == Native::DataViewByteLengthGetter {
                    length as f64
                } else {
                    offset as f64
                },
            ));
        }
        if is_setter
            && matches!(
                self.heap.get(buffer),
                Some(Cell::ArrayBuffer {
                    immutable: true,
                    ..
                })
            )
        {
            return Err(self.type_error(p, "Cannot write to an immutable ArrayBuffer".into()));
        }
        let index = self.data_view_index(p, args.first().copied())?;
        if !is_setter && self.array_buffer_out_of_bounds(buffer, offset, length) {
            return Err(self.type_error(p, "Detached DataView".into()));
        }
        let width = data_view_width(native);
        let check_bounds = || index.saturating_add(width) > length;
        if !is_setter && check_bounds() {
            return Err(self.range_error(p, "Offset is outside the bounds of the DataView".into()));
        }
        let little_endian = width > 1
            && args
                .get(if is_setter {
                    DATA_VIEW_SET_ENDIAN_ARGUMENT
                } else {
                    DATA_VIEW_GET_ENDIAN_ARGUMENT
                })
                .is_some_and(|value| self.truthy(*value));
        match native {
            Native::DataViewBufferGetter => Ok(buffer),
            Native::DataViewByteLengthGetter | Native::DataViewByteOffsetGetter => unreachable!(),
            Native::DataViewGetBigInt64 | Native::DataViewGetBigUint64 => {
                let unsigned = num_bigint::BigInt::from(self.data_view_read(
                    buffer,
                    offset + index,
                    width,
                    little_endian,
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
            native if !data_view_setter(native) => {
                let number = self.data_view_read_number(
                    buffer,
                    offset + index,
                    data_view_kind(native),
                    little_endian,
                )?;
                Ok(Value::number(number))
            }
            Native::DataViewSetUint8
            | Native::DataViewSetInt8
            | Native::DataViewSetUint16
            | Native::DataViewSetInt16
            | Native::DataViewSetUint32
            | Native::DataViewSetInt32
            | Native::DataViewSetFloat16
            | Native::DataViewSetFloat32
            | Native::DataViewSetFloat64
            | Native::DataViewSetBigInt64
            | Native::DataViewSetBigUint64 => {
                if matches!(
                    native,
                    Native::DataViewSetBigInt64 | Native::DataViewSetBigUint64
                ) {
                    let value = self.to_bigint(
                        p,
                        args.get(DATA_VIEW_VALUE_ARGUMENT)
                            .copied()
                            .unwrap_or(Value::UNDEFINED),
                    )?;
                    let modulus = num_bigint::BigInt::from(1_u8)
                        << (DATA_VIEW_DOUBLE_WIDTH * u8::BITS as usize);
                    let bits = ((value % &modulus) + &modulus) % &modulus;
                    if check_bounds() || self.array_buffer_out_of_bounds(buffer, offset, length) {
                        return Err(self.data_view_write_error(p, buffer, offset, length));
                    }
                    self.data_view_write(
                        buffer,
                        offset + index,
                        width,
                        bits.try_into().unwrap_or(0),
                        little_endian,
                    )?;
                    return Ok(Value::UNDEFINED);
                }
                let value = self.to_number(
                    p,
                    args.get(DATA_VIEW_VALUE_ARGUMENT)
                        .copied()
                        .unwrap_or(Value::UNDEFINED),
                )?;
                if check_bounds() || self.array_buffer_out_of_bounds(buffer, offset, length) {
                    return Err(self.data_view_write_error(p, buffer, offset, length));
                }
                self.data_view_write_number(
                    buffer,
                    offset + index,
                    data_view_kind(native),
                    value,
                    little_endian,
                )?;
                Ok(Value::UNDEFINED)
            }
            _ => unreachable!(),
        }
    }
}

/// Whether `native` is a DataView element `get` or `set` method.
#[inline(always)]
pub const fn data_view_element(native: Native) -> bool {
    data_view_setter(native)
        || matches!(
            native,
            Native::DataViewGetUint8
                | Native::DataViewGetInt8
                | Native::DataViewGetUint16
                | Native::DataViewGetInt16
                | Native::DataViewGetUint32
                | Native::DataViewGetInt32
                | Native::DataViewGetFloat16
                | Native::DataViewGetFloat32
                | Native::DataViewGetFloat64
                | Native::DataViewGetBigInt64
                | Native::DataViewGetBigUint64
        )
}

/// Whether `native` is a DataView `set` method.
#[inline(always)]
const fn data_view_setter(native: Native) -> bool {
    matches!(
        native,
        Native::DataViewSetUint8
            | Native::DataViewSetInt8
            | Native::DataViewSetUint16
            | Native::DataViewSetInt16
            | Native::DataViewSetUint32
            | Native::DataViewSetInt32
            | Native::DataViewSetFloat16
            | Native::DataViewSetFloat32
            | Native::DataViewSetFloat64
            | Native::DataViewSetBigInt64
            | Native::DataViewSetBigUint64
    )
}

/// The bytes the DataView element `native` gets or sets.
#[inline(always)]
fn data_view_width(native: Native) -> usize {
    match native {
        Native::DataViewGetUint16
        | Native::DataViewSetUint16
        | Native::DataViewGetInt16
        | Native::DataViewSetInt16
        | Native::DataViewGetFloat16
        | Native::DataViewSetFloat16 => DATA_VIEW_SHORT_WIDTH,
        Native::DataViewGetUint32
        | Native::DataViewSetUint32
        | Native::DataViewGetInt32
        | Native::DataViewSetInt32
        | Native::DataViewGetFloat32
        | Native::DataViewSetFloat32 => DATA_VIEW_WORD_WIDTH,
        Native::DataViewGetFloat64
        | Native::DataViewSetFloat64
        | Native::DataViewGetBigInt64
        | Native::DataViewSetBigInt64
        | Native::DataViewGetBigUint64
        | Native::DataViewSetBigUint64 => DATA_VIEW_DOUBLE_WIDTH,
        _ => DATA_VIEW_BYTE_WIDTH,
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

/// The element type a DataView element `native` gets or sets, as the typed array kind whose
/// element the staged access reads and writes (`staged::typed_view`).
fn data_view_kind(native: Native) -> TypedArrayKind {
    match native {
        Native::DataViewGetUint8 | Native::DataViewSetUint8 => TypedArrayKind::Uint8,
        Native::DataViewGetInt8 | Native::DataViewSetInt8 => TypedArrayKind::Int8,
        Native::DataViewGetUint16 | Native::DataViewSetUint16 => TypedArrayKind::Uint16,
        Native::DataViewGetInt16 | Native::DataViewSetInt16 => TypedArrayKind::Int16,
        Native::DataViewGetUint32 | Native::DataViewSetUint32 => TypedArrayKind::Uint32,
        Native::DataViewGetInt32 | Native::DataViewSetInt32 => TypedArrayKind::Int32,
        Native::DataViewGetFloat16 | Native::DataViewSetFloat16 => TypedArrayKind::Float16,
        Native::DataViewGetFloat32 | Native::DataViewSetFloat32 => TypedArrayKind::Float32,
        Native::DataViewGetFloat64 | Native::DataViewSetFloat64 => TypedArrayKind::Float64,
        Native::DataViewGetBigInt64 | Native::DataViewSetBigInt64 => TypedArrayKind::BigInt64,
        Native::DataViewGetBigUint64 | Native::DataViewSetBigUint64 => TypedArrayKind::BigUint64,
        _ => unreachable!("a DataView element"),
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
