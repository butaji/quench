//! TypedArray builtins: receiver validation.

use super::*;

impl Vm {
    pub(in crate::vm) fn validate_typed_array_method(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
    ) -> Result<Value, JsError> {
        let Some(Cell::TypedArray { buffer, .. }) = self.core.heap.get(this) else {
            let message = self.non_typed_array_receiver_message(p, native, this)?;
            return Err(self.type_error(p, message));
        };
        let buffer = *buffer;
        if self.typed_array_out_of_bounds(this) || self.array_buffer_detached(buffer) {
            return Err(self.type_error(p, detached_method_message(native)));
        }
        Ok(buffer)
    }

    /// The TypeError text of method `native` called on `this`, which is not a typed array.
    fn non_typed_array_receiver_message(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
    ) -> Result<String, JsError> {
        let method = super::super::native_rows::method_name(
            super::super::native_rows::Holder::TypedArrayPrototype,
            native,
        );
        Ok(
            if matches!(native, Native::Uint8ArrayJoin | Native::Uint8ArraySlice) {
                let receiver = self.typed_array_receiver_diagnostic(p, this)?;
                format!(
                    "Method %TypedArray%.prototype.{} called on incompatible receiver {receiver}",
                    method.expect("installed typed method")
                )
            } else if method.is_some() {
                "this is not a typed array.".to_owned()
            } else {
                "typed array receiver is invalid".to_owned()
            },
        )
    }

    pub(super) fn typed_array_receiver_diagnostic(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<String, JsError> {
        let receiver = if this.is_null() {
            "null".to_owned()
        } else if this.is_undefined() {
            "undefined".to_owned()
        } else if self.is_function(this) {
            self.function_source_value(this)
                .and_then(|source| {
                    self.core
                        .heap
                        .string(source)
                        .map(|s| s.host_string().to_owned())
                })
                .unwrap_or_else(|| "function () { [native code] }".to_owned())
        } else if this.direct_array_index().is_some() {
            "[object Array]".to_owned()
        } else {
            self.heap_receiver_diagnostic(p, this)?
        };
        Ok(receiver)
    }

    /// The diagnostic text of a receiver that is a heap cell, a symbol, or a primitive.
    fn heap_receiver_diagnostic(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<String, JsError> {
        Ok(match self.core.heap.get(this) {
            Some(Cell::DataView { .. }) => "#<DataView>".to_owned(),
            Some(Cell::Date { .. }) => "[object Date]".to_owned(),
            _ if let Some(description) = self.core.heap.symbol_data(this) => {
                format!("Symbol({})", description.as_deref().unwrap_or(""))
            }
            Some(Cell::BigInt(_)) => self.to_string(p, this)?,
            _ if self.core.heap.is_string(this) => self.to_string(p, this)?,
            _ if this.as_number().is_some() || this.as_bool().is_some() => {
                self.to_string(p, this)?
            }
            _ => self.diagnostic_object_receiver(this),
        })
    }
}

/// The TypeError text of method `native` on a typed array whose buffer is detached or out of bounds.
fn detached_method_message(native: Native) -> String {
    let method = super::super::native_rows::method_name(
        super::super::native_rows::Holder::TypedArrayPrototype,
        native,
    );
    if let Some(method) = method {
        let state = if native == Native::Uint8ArrayKeys {
            "detached"
        } else {
            "detached or out-of-bounds"
        };
        format!("Cannot perform %TypedArray%.prototype.{method} on a {state} ArrayBuffer")
    } else {
        "typed array receiver is invalid".to_owned()
    }
}
