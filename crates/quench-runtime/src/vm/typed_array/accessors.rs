//! TypedArray builtins: accessors.

use super::*;

/// The accessor identities installed on %TypedArray%.prototype.
pub(crate) const GEOMETRY_GETTERS: [(Atom, Native); 4] = [
    (crate::vm::static_atoms::static_atom!("buffer"), Native::TypedArrayBufferGetter),
    (crate::vm::static_atoms::static_atom!("byteLength"), Native::TypedArrayByteLengthGetter),
    (crate::vm::static_atoms::static_atom!("byteOffset"), Native::TypedArrayByteOffsetGetter),
    (crate::vm::static_atoms::static_atom!("length"), Native::TypedArrayLengthGetter),
];

#[cold]
pub(crate) fn geometry_getter(name: &str) -> Option<Native> {
    GEOMETRY_GETTERS
        .iter()
        .find(|(key, _)| crate::vm::static_atoms::name_text(*key) == name)
        .map(|&(_, native)| native)
}

impl Vm {
    pub(in crate::vm) fn typed_array_to_string_tag_native(&mut self, this: Value) -> Value {
        let Some(kind) = self.typed_array_kind(this) else {
            return Value::UNDEFINED;
        };
        let name = crate::vm::static_atoms::name_text(kind.name());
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
            let (property, _) = GEOMETRY_GETTERS
                .iter()
                .find(|(_, getter)| *getter == native)
                .expect("typed array getter");
            let receiver = self.typed_array_receiver_diagnostic(p, this)?;
            let property = crate::vm::static_atoms::name_text(*property);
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
            Some(Cell::ArrayBuffer { bytes, state, .. }) if !state.detached() => length.within(offset, kind.width(), bytes.len()),
            _ => None,
        };
        geometry_value(
            native,
            kind,
            offset,
            view_length,
            || buffer,
            std::convert::identity,
        )
    }
}

/// Detached and out-of-bounds views retain buffer identity and report zero dimensions.
pub(crate) fn geometry_value<T>(
    native: Native,
    kind: TypedArrayKind,
    offset: usize,
    length: Option<usize>,
    buffer: impl FnOnce() -> T,
    number: impl FnOnce(Value) -> T,
) -> Option<T> {
    Some(number(match (native, length) {
        (Native::TypedArrayBufferGetter, _) => return Some(buffer()),
        (Native::TypedArrayByteOffsetGetter, Some(_)) => Value::number(offset as f64),
        (Native::TypedArrayLengthGetter, Some(n)) => Value::length(n),
        (Native::TypedArrayByteLengthGetter, Some(n)) => Value::number((n * kind.width()) as f64),
        (
            Native::TypedArrayByteOffsetGetter
            | Native::TypedArrayLengthGetter
            | Native::TypedArrayByteLengthGetter,
            None,
        ) => Value::number(0.0),
        _ => return None,
    }))
}
