//! embedding API: iterators.

use super::*;

impl Vm {
    /// The realm's `%AsyncIteratorPrototype%`.
    pub(crate) fn embedding_async_iterator_prototype(&self) -> Value {
        self.iteration_prototypes.async_iterator_proto
    }

    pub(crate) fn embedding_iterator_record(
        &mut self,
        source: RootId,
    ) -> Result<(RootId, RootId), JsError> {
        let source = self.embedding_value(source)?;
        let program = self.embedding_program()?;
        let iterator = self.get_iterator(&program, source)?;
        let iterator = self.root(iterator);
        let value = self.embedding_value(iterator)?;
        let next = self.atom_state.runtime_atoms.next;
        match self.get_property(&program, value, next) {
            Ok(next) => Ok((iterator, self.root(next))),
            Err(error) => {
                self.release_root(iterator);
                Err(error)
            }
        }
    }

    pub(crate) fn embedding_iterator_step(
        &mut self,
        iterator: RootId,
        next: RootId,
    ) -> Result<Option<Value>, JsError> {
        self.embedding_value(iterator)?;
        self.embedding_value(next)?;
        let program = self.embedding_program()?;
        self.rooted_iterator_step_value(&program, iterator, next)
    }

    pub(crate) fn embedding_iterator_close(&mut self, iterator: RootId) -> Result<Value, JsError> {
        let value = self.embedding_value(iterator)?;
        let program = self.embedding_program()?;
        self.iterator_close(&program, value)
    }
}
