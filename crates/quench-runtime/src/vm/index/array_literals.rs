//! array index access: array literals.

use super::*;

impl Vm {
    /// A literal's element definition: into its dense storage (`define_literal_element`),
    /// else as an array element set.
    pub(in crate::vm) fn define_array_literal_element(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        index: usize,
        value: Value,
    ) -> Result<(), JsError> {
        if self.define_literal_element(object, index, value)
            || self.set_array_element(object, index, value)
        {
            Ok(())
        } else {
            Err(self.type_error(p, "cannot define array literal element".into()))
        }
    }

    /// ArrayAccumulation's CreateDataPropertyOrThrow at the literal's next index, which is its
    /// length: the literal is still unreachable from user code, so no hook observes it.
    pub(in crate::vm) fn append_array_literal_elements(
        &mut self,
        p: &ResidualProgram,
        array: Value,
        values: impl IntoIterator<Item = Value>,
    ) -> Result<(), JsError> {
        let start = self
            .own_array_length(array)
            .ok_or_else(|| JsError("array literal is not an array".into()))?;
        for (index, value) in (start..).zip(values) {
            self.define_array_literal_element(p, array, index, value)?;
        }
        Ok(())
    }

    /// ArrayAccumulation of elisions: each advances the literal's next index without an element.
    pub(in crate::vm) fn append_array_literal_holes(
        &mut self,
        array: Value,
        count: usize,
    ) -> Result<(), JsError> {
        let length = self
            .own_array_length(array)
            .ok_or_else(|| JsError("array literal is not an array".into()))?;
        if count > 0 {
            self.core.heap.sparse_set_length(array, length + count);
        }
        Ok(())
    }
}
