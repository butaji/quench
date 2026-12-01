//! TypedArray builtins: accessors.

use super::*;

impl Vm {
    pub(in crate::vm) fn typed_array_to_string_tag_native(&mut self, this: Value) -> Value {
        let Some(kind) = self.typed_array_kind(this) else {
            return Value::UNDEFINED;
        };
        let name = kind.name();
        self.heap.alloc_string(name.into())
    }

    pub(in crate::vm) fn typed_array_getter_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
    ) -> Result<Value, JsError> {
        if let Some(value) = self.typed_array_getter_value(native, this) {
            return Ok(value);
        }
        {
            let property = match native {
                Native::TypedArrayBufferGetter => "buffer",
                Native::TypedArrayByteLengthGetter => "byteLength",
                Native::TypedArrayByteOffsetGetter => "byteOffset",
                Native::TypedArrayLengthGetter => "length",
                _ => unreachable!(),
            };
            let receiver = self.typed_array_receiver_diagnostic(p, this)?;
            Err(self.type_error(p, format!("Method get TypedArray.prototype.{property} called on incompatible receiver {receiver}")))
        }
    }

    /// A `%TypedArray%.prototype` accessor's value for a typed array `this`; `None` for any
    /// other receiver, which the getter rejects.
    pub(in crate::vm) fn typed_array_getter_value(
        &self,
        native: Native,
        this: Value,
    ) -> Option<Value> {
        let Some(Cell::TypedArray {
            buffer,
            object,
            length,
            ..
        }) = self.heap.get(this)
        else {
            return None;
        };
        let (buffer, offset, length, kind) =
            (*buffer, object.offset, *length, object.native.kind());
        let view_length = match self.heap.get(buffer) {
            Some(Cell::ArrayBuffer {
                bytes,
                detached: false,
                ..
            }) => length.within(offset, kind.width(), bytes.len()),
            _ => None,
        };
        let out_of_bounds = view_length.is_none();
        let view_length = view_length.unwrap_or(0);
        Some(match native {
            Native::TypedArrayBufferGetter => buffer,
            Native::TypedArrayByteOffsetGetter if !out_of_bounds => {
                Value::number(self.typed_array_byte_offset(this).unwrap_or_default() as f64)
            }
            Native::TypedArrayLengthGetter if !out_of_bounds => Value::length(view_length),
            Native::TypedArrayByteLengthGetter if !out_of_bounds => {
                Value::number((view_length * kind.width()) as f64)
            }
            Native::TypedArrayByteOffsetGetter
            | Native::TypedArrayLengthGetter
            | Native::TypedArrayByteLengthGetter => Value::number(0.0),
            _ => unreachable!(),
        })
    }
}
