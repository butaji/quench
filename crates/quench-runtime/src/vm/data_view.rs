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
            return Err(self.expected_error(p, Expected::CannotUseADetachedArrayBuffer));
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
            self.expected_error(p, Expected::DataViewMethodCalledOnIncompatibleReceiver)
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
                self.expected_error(p, Expected::DataViewAccessorCalledOnIncompatibleReceiver)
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
            return Err(self.expected_error(p, Expected::DetachedDataView));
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

/// A DataView element `get` or `set`: whether it sets, the bytes it takes, and the typed array
/// kind whose element the staged access reads and writes (`staged::typed_view`).
#[derive(Clone, Copy)]
pub struct DataViewElement {
    setter: bool,
    width: usize,
    kind: TypedArrayKind,
}

/// The DataView element `native` gets or sets; `None` for any other native.
pub const fn data_view_element_of(native: Native) -> Option<DataViewElement> {
    let (setter, width, kind) = match native {
        Native::DataViewGetUint8 => (false, DATA_VIEW_BYTE_WIDTH, TypedArrayKind::Uint8),
        Native::DataViewSetUint8 => (true, DATA_VIEW_BYTE_WIDTH, TypedArrayKind::Uint8),
        Native::DataViewGetInt8 => (false, DATA_VIEW_BYTE_WIDTH, TypedArrayKind::Int8),
        Native::DataViewSetInt8 => (true, DATA_VIEW_BYTE_WIDTH, TypedArrayKind::Int8),
        Native::DataViewGetUint16 => (false, DATA_VIEW_SHORT_WIDTH, TypedArrayKind::Uint16),
        Native::DataViewSetUint16 => (true, DATA_VIEW_SHORT_WIDTH, TypedArrayKind::Uint16),
        Native::DataViewGetInt16 => (false, DATA_VIEW_SHORT_WIDTH, TypedArrayKind::Int16),
        Native::DataViewSetInt16 => (true, DATA_VIEW_SHORT_WIDTH, TypedArrayKind::Int16),
        Native::DataViewGetUint32 => (false, DATA_VIEW_WORD_WIDTH, TypedArrayKind::Uint32),
        Native::DataViewSetUint32 => (true, DATA_VIEW_WORD_WIDTH, TypedArrayKind::Uint32),
        Native::DataViewGetInt32 => (false, DATA_VIEW_WORD_WIDTH, TypedArrayKind::Int32),
        Native::DataViewSetInt32 => (true, DATA_VIEW_WORD_WIDTH, TypedArrayKind::Int32),
        Native::DataViewGetFloat16 => (false, DATA_VIEW_SHORT_WIDTH, TypedArrayKind::Float16),
        Native::DataViewSetFloat16 => (true, DATA_VIEW_SHORT_WIDTH, TypedArrayKind::Float16),
        Native::DataViewGetFloat32 => (false, DATA_VIEW_WORD_WIDTH, TypedArrayKind::Float32),
        Native::DataViewSetFloat32 => (true, DATA_VIEW_WORD_WIDTH, TypedArrayKind::Float32),
        Native::DataViewGetFloat64 => (false, DATA_VIEW_DOUBLE_WIDTH, TypedArrayKind::Float64),
        Native::DataViewSetFloat64 => (true, DATA_VIEW_DOUBLE_WIDTH, TypedArrayKind::Float64),
        Native::DataViewGetBigInt64 => (false, DATA_VIEW_DOUBLE_WIDTH, TypedArrayKind::BigInt64),
        Native::DataViewSetBigInt64 => (true, DATA_VIEW_DOUBLE_WIDTH, TypedArrayKind::BigInt64),
        Native::DataViewGetBigUint64 => (false, DATA_VIEW_DOUBLE_WIDTH, TypedArrayKind::BigUint64),
        Native::DataViewSetBigUint64 => (true, DATA_VIEW_DOUBLE_WIDTH, TypedArrayKind::BigUint64),
        _ => return None,
    };
    Some(DataViewElement {
        setter,
        width,
        kind,
    })
}

/// Whether `native` is a DataView element `set` method.
#[inline(always)]
fn data_view_setter(native: Native) -> bool {
    data_view_element_of(native).is_some_and(|element| element.setter)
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
    data_view_element_of(native).map_or(DATA_VIEW_BYTE_WIDTH, |element| element.width)
}

/// The element type a DataView element `native` gets or sets.
fn data_view_kind(native: Native) -> TypedArrayKind {
    data_view_element_of(native).map_or(TypedArrayKind::Uint8, |element| element.kind)
}
