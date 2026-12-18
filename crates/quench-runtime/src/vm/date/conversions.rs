//! Date builtins: conversions.

use super::*;

impl Vm {
    pub(super) fn date_to_json(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
    ) -> Result<Value, JsError> {
        if receiver.is_null() || receiver.is_undefined() {
            return Err(self.expected_error(p, Expected::CannotConvertUndefinedOrNullToObject));
        }
        let primitive = self.to_primitive(p, receiver, "number")?;
        if matches!(primitive.as_number(), Some(number) if !number.is_finite()) {
            return Ok(Value::NULL);
        }
        let key = crate::vm::static_atoms::static_atom!("toISOString");
        let method = self.get_property(p, receiver, key)?;
        self.call_value(p, method, receiver, &[])
    }

    pub(super) fn date_to_primitive(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.require_object(p, receiver, Expected::DatePrototypeSymbolToPrimitiveRequiresAnObject)?;
        let hint = match args.first().and_then(|value| self.heap.string(*value)) {
            Some(hint) if hint.host_string() == "string" || hint.host_string() == "default" => {
                "string"
            }
            Some(hint) if hint.host_string() == "number" => "number",
            _ => return Err(self.expected_error(p, Expected::InvalidHint)),
        };
        self.ordinary_to_primitive(p, receiver, hint)
    }

    pub(super) fn store_date_time(&mut self, receiver: Value, milliseconds: f64) {
        if let Some(Cell::Date {
            milliseconds: stored,
            ..
        }) = self.heap.get_mut(receiver)
        {
            *stored = milliseconds;
        }
    }
}
