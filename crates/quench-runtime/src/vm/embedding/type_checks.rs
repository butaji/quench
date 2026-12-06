//! embedding API: type checks.

use super::*;

impl Vm {
    pub(crate) fn embedding_is_array(&mut self, root: RootId) -> Result<bool, JsError> {
        let value = self.embedding_value(root)?;
        let program = self.embedding_program()?;
        self.is_array(&program, value)
    }

    pub(crate) fn embedding_is_callable(&self, root: RootId) -> Result<bool, JsError> {
        Ok(self.is_function(self.embedding_value(root)?))
    }

    pub(crate) fn embedding_is_object(&self, root: RootId) -> Result<bool, JsError> {
        let value = self.embedding_value(root)?;
        Ok(self.is_object_like(value) && !self.is_function(value))
    }

    pub(crate) fn embedding_is_error(&self, root: RootId) -> Result<bool, JsError> {
        Ok(self.error_is_error(self.embedding_value(root)?))
    }

    pub(crate) fn embedding_is_symbol(&self, root: RootId) -> Result<bool, JsError> {
        let value = self.embedding_value(root)?;
        Ok(self.core.heap.is_symbol(value))
    }
}
