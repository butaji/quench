//! Array builtins: type checks.

use super::*;

impl Vm {
    pub(in crate::vm) fn is_array(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<bool, JsError> {
        if let Some(answer) = self.steady_is_array(value) {
            return Ok(answer);
        }
        match self.heap.get(value) {
            Some(Cell::Proxy { handler, .. }) if handler.is_null() => {
                Err(self.expected_error(p, Expected::RevokedProxy))
            }
            Some(Cell::Proxy { target, .. }) => self.is_array(p, *target),
            _ => Ok(false),
        }
    }

    /// IsArray of any value but a Proxy, which reads no state beyond the value's kind; `None`
    /// for a Proxy, whose target (or revocation) `is_array` follows.
    pub fn steady_is_array(&self, value: Value) -> Option<bool> {
        if let Some(object) = self.heap.array(value) {
            return Some(!object.is_arguments_object(self.heap.extras_arena()));
        }
        (!matches!(self.heap.get(value), Some(Cell::Proxy { .. }))).then_some(false)
    }
}
