use super::native_rows::Holder;
use super::*;

mod element_access;
mod element_read_write;
mod installation;
mod plain_access;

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

/// One DataView element access past its view checks: the view's buffer, byte offset and
/// length, and the element's index, byte width and byte order.
#[derive(Clone, Copy)]
struct ElementAccess {
    buffer: Value,
    offset: usize,
    length: usize,
    index: usize,
    width: usize,
    little_endian: bool,
}

impl ElementAccess {
    /// The element's byte offset in its buffer.
    fn position(self) -> usize {
        self.offset + self.index
    }

    /// The end of the view in its buffer, or `None` when it overflows.
    fn view_end(self) -> Option<usize> {
        self.offset.checked_add(self.length)
    }

    /// Whether the element runs past the end of the view.
    fn past_view(self) -> bool {
        self.index.saturating_add(self.width) > self.length
    }
}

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
        match self.core.heap.get(object) {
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
                    .unwrap_or_else(|| match self.core.heap.get(*buffer) {
                        Some(Cell::ArrayBuffer { bytes, .. }) => {
                            bytes.len().saturating_sub(object.offset)
                        }
                        _ => 0,
                    }),
            )),
            _ => None,
        }
    }

    pub(super) fn data_view_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if native == Native::DataViewBufferGetter {
            return self.data_view_buffer_getter(p, this);
        }
        let view = self.data_view_view(this).ok_or_else(|| {
            self.type_error(p, "DataView method called on incompatible receiver".into())
        })?;
        if native == Native::DataViewByteLengthGetter || native == Native::DataViewByteOffsetGetter
        {
            return self.data_view_extent_getter(p, native, view);
        }
        let access = self.data_view_element_access(p, native, view, args)?;
        if data_view_setter(native) {
            self.data_view_set_element(p, native, access, args)
        } else {
            self.data_view_get_element(native, access)
        }
    }

    /// `DataView.prototype.buffer`'s getter: the receiver's buffer.
    fn data_view_buffer_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.data_view_view(this)
            .map(|(buffer, _, _)| buffer)
            .ok_or_else(|| {
                self.type_error(
                    p,
                    "DataView accessor called on incompatible receiver".into(),
                )
            })
    }

    /// `byteLength` and `byteOffset`: the view's extent, or a `TypeError` once its buffer is out
    /// of bounds.
    fn data_view_extent_getter(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        (buffer, offset, length): (Value, usize, usize),
    ) -> Result<Value, JsError> {
        if self.array_buffer_out_of_bounds(buffer, offset, length) {
            return Err(self.type_error(p, "Detached DataView".into()));
        }
        Ok(Value::number(
            if native == Native::DataViewByteLengthGetter {
                length as f64
            } else {
                offset as f64
            },
        ))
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

/// The argument that carries a DataView element's byte order: a set's follows its value.
#[inline]
const fn data_view_endian_argument(setter: bool) -> usize {
    if setter {
        DATA_VIEW_SET_ENDIAN_ARGUMENT
    } else {
        DATA_VIEW_GET_ENDIAN_ARGUMENT
    }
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
        _ => data_view_float_kind(native),
    }
}

/// `data_view_kind` for the float and BigInt element types.
fn data_view_float_kind(native: Native) -> TypedArrayKind {
    match native {
        Native::DataViewGetFloat16 | Native::DataViewSetFloat16 => TypedArrayKind::Float16,
        Native::DataViewGetFloat32 | Native::DataViewSetFloat32 => TypedArrayKind::Float32,
        Native::DataViewGetFloat64 | Native::DataViewSetFloat64 => TypedArrayKind::Float64,
        Native::DataViewGetBigInt64 | Native::DataViewSetBigInt64 => TypedArrayKind::BigInt64,
        Native::DataViewGetBigUint64 | Native::DataViewSetBigUint64 => TypedArrayKind::BigUint64,
        _ => unreachable!("a DataView element"),
    }
}
