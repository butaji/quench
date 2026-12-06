//! Walking a Set-like argument's `keys()` iterator for a set relation: its iterator and `next` method, rooted for the walk, and the fold over the values it yields.

use super::*;

/// The iterator and `next` method of a Set-like `keys()` walk, each rooted for the walk.
#[derive(Clone, Copy)]
struct SetLikeCursor {
    iterator: Value,
    iterator_root: RootId,
    next_method: Value,
    next_root: RootId,
}

impl SetLikeCursor {
    /// The iterator and `next` method as the heap holds them now.
    fn live(self, vm: &Vm) -> (Value, Value) {
        (
            vm.core
                .heap
                .root_value(self.iterator_root)
                .unwrap_or(self.iterator),
            vm.core
                .heap
                .root_value(self.next_root)
                .unwrap_or(self.next_method),
        )
    }

    /// Releases the walk's roots, then yields `result`.
    fn release_then<T>(self, vm: &mut Vm, result: Result<T, JsError>) -> Result<T, JsError> {
        vm.core.heap.release_root(self.iterator_root);
        vm.core.heap.release_root(self.next_root);
        result
    }
}

impl Vm {
    /// Calls the Set-like's `keys()` and roots the iterator and its `next` method.
    fn open_set_like_cursor(
        &mut self,
        p: &ResidualProgram,
        receiver_root: RootId,
        keys_root: RootId,
    ) -> Result<SetLikeCursor, JsError> {
        let receiver = self
            .heap
            .root_value(receiver_root)
            .unwrap_or(Value::UNDEFINED);
        let keys = self
            .core
            .heap
            .root_value(keys_root)
            .unwrap_or(Value::UNDEFINED);
        let iterator = match self.call_value(p, keys, receiver, &[]) {
            Ok(iterator) if self.is_object_like(iterator) => iterator,
            Ok(_) => {
                return Err(self.type_error(p, "Set-like keys did not return an object".into()));
            }
            Err(error) => return Err(error),
        };
        let iterator_root = self.core.heap.root(iterator);
        let next_atom = self.atom_state.runtime_atoms.next;
        let next_method = match self.get_property(p, iterator, next_atom) {
            Ok(method) if self.is_function(method) => method,
            Ok(_) => {
                self.core.heap.release_root(iterator_root);
                return Err(self.type_error(p, "iterator next method is not callable".into()));
            }
            Err(error) => {
                self.core.heap.release_root(iterator_root);
                return Err(error);
            }
        };
        let next_root = self.core.heap.root(next_method);
        Ok(SetLikeCursor {
            iterator,
            iterator_root,
            next_method,
            next_root,
        })
    }

    /// The `done` and `value` of an iterator result: `None` once it is done.
    fn read_set_like_result(
        &mut self,
        p: &ResidualProgram,
        result: Value,
    ) -> Result<Option<Value>, JsError> {
        let done_atom = self.atom_state.runtime_atoms.done;
        let value_atom = self.atom_state.runtime_atoms.value;
        let done = self.get_property(p, result, done_atom)?;
        if self.truthy(done) {
            return Ok(None);
        }
        self.get_property(p, result, value_atom).map(Some)
    }

    /// The next value of a Set-like walk, or `None` once its iterator is done. An abrupt
    /// completion is reported through `iterator_abrupt`, the walk's roots still held.
    fn set_like_next_value(
        &mut self,
        p: &ResidualProgram,
        cursor: SetLikeCursor,
    ) -> Result<Option<Value>, JsError> {
        let (iterator, next_method) = cursor.live(self);
        let result = match self.iterator_next_with_cached_method(p, iterator, next_method, &[]) {
            Ok(result) => result,
            Err(error) => return Err(self.iterator_abrupt(p, iterator, error)),
        };
        let result_root = self.core.heap.root(result);
        let read = self.read_set_like_result(p, result);
        self.core.heap.release_root(result_root);
        match read {
            Ok(value) => Ok(value),
            Err(error) => {
                let (iterator, _) = cursor.live(self);
                Err(self.iterator_abrupt(p, iterator, error))
            }
        }
    }

    /// Folds the values a Set-like's `keys()` iterator yields, closing the iterator when `step` stops early.
    pub(super) fn fold_set_like<T, I, F>(
        &mut self,
        p: &ResidualProgram,
        receiver_root: RootId,
        keys_root: RootId,
        initialize: I,
        mut step: F,
    ) -> Result<T, JsError>
    where
        I: FnOnce(&mut Self) -> Result<T, JsError>,
        F: FnMut(&mut Self, T, Value) -> Result<SetRecordStep<T>, JsError>,
    {
        let cursor = self.open_set_like_cursor(p, receiver_root, keys_root)?;
        let mut acc = initialize(self)?;
        loop {
            let value = match self.set_like_next_value(p, cursor) {
                Ok(Some(value)) => value,
                Ok(None) => return cursor.release_then(self, Ok(acc)),
                Err(error) => return cursor.release_then(self, Err(error)),
            };
            acc = match step(self, acc, value) {
                Ok(SetRecordStep::Continue(next)) => next,
                Ok(SetRecordStep::Stop(done)) => {
                    let (iterator, _) = cursor.live(self);
                    let close = self.iterator_close(p, iterator);
                    return cursor.release_then(self, close.map(|_| done));
                }
                Err(error) => {
                    let (iterator, _) = cursor.live(self);
                    let error = self.iterator_abrupt(p, iterator, error);
                    return cursor.release_then(self, Err(error));
                }
            };
        }
    }
}
