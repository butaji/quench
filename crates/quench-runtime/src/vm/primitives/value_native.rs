//! The `valueOf` and `toString` natives of the primitive wrappers: BigInt, Boolean, Number and String.
use super::*;

impl Vm {
    /// Runs the wrapper native `native` on the receiver `this`.
    pub(super) fn wrapper_value_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
    ) -> Result<Value, JsError> {
        match native {
            Native::BigIntValueOf => self.bigint_value_of(p, this),
            Native::StringToString | Native::StringValueOf => self.string_wrapper_value(p, this),
            Native::NumberValueOf => self.number_wrapper_value(p, this),
            Native::BooleanValueOf => self.boolean_value_of(p, this),
            Native::BooleanToString => self.boolean_to_string(p, this),
            _ => unreachable!("non-primitive native routed to primitive library"),
        }
    }

    fn string_wrapper_value(&mut self, p: &ResidualProgram, this: Value) -> Result<Value, JsError> {
        if self.core.heap.is_string(this) {
            Ok(this)
        } else {
            self.boxed_primitive_value(this)
                .filter(|value| self.core.heap.is_string(*value))
                .ok_or_else(|| {
                    self.type_error(p, "String method called on incompatible receiver".into())
                })
        }
    }

    fn number_wrapper_value(&mut self, p: &ResidualProgram, this: Value) -> Result<Value, JsError> {
        if this.as_number().is_some() {
            Ok(this)
        } else {
            self.boxed_primitive_value(this)
                .filter(|value| value.as_number().is_some())
                .ok_or_else(|| {
                    self.type_error(
                        p,
                        "Number.prototype.valueOf called on incompatible receiver".into(),
                    )
                })
        }
    }

    fn boolean_value_of(&mut self, p: &ResidualProgram, this: Value) -> Result<Value, JsError> {
        self.boolean_prototype_value(this).ok_or_else(|| {
            self.type_error(
                p,
                "Boolean.prototype.valueOf called on incompatible receiver".into(),
            )
        })
    }

    fn boolean_to_string(&mut self, p: &ResidualProgram, this: Value) -> Result<Value, JsError> {
        let value = self.boolean_prototype_value(this).ok_or_else(|| {
            self.type_error(
                p,
                "Boolean.prototype.toString called on incompatible receiver".into(),
            )
        })?;
        let text = if value == Value::TRUE {
            "true"
        } else {
            "false"
        };
        Ok(self.core.heap.alloc_string(text.into()))
    }
}
