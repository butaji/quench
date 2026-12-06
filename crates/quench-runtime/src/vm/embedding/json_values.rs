//! embedding API: json values.

use super::*;

impl Vm {
    pub(crate) fn parse_embedding_json(&mut self, source: &str) -> Result<Value, JsError> {
        let program = self.embedding_program()?;
        let source = self.core.heap.alloc_string(source.into());
        self.json_parse(&program, &[source])
    }

    pub(crate) fn stringify_embedding_json(&mut self, root: RootId) -> Result<Value, JsError> {
        let program = self.embedding_program()?;
        let value = self.embedding_value(root)?;
        self.json_stringify(&program, &[value])
    }
}
