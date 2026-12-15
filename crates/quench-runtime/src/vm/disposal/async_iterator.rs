//! AsyncIterator.prototype[Symbol.asyncDispose]: calls the iterator's `return` and settles the
//! promise of the call.

use super::*;
use crate::vm::promise::PromiseState;

impl Vm {
    pub(super) fn async_iterator_dispose(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
    ) -> Result<Value, JsError> {
        let return_atom = self.atom.runtime.iterator_return;
        let method = match self.get_property(p, receiver, return_atom) {
            Ok(method) => method,
            Err(error) => return self.rejected_disposal_promise(p, error),
        };
        if method.is_undefined() || method.is_null() {
            let promise = self.promise_object()?;
            self.promise_settle(p, promise, PromiseState::Fulfilled, Value::UNDEFINED)?;
            return Ok(promise);
        }
        if !self.is_function(method) {
            let error = self.expected_error(p, Expected::AsyncIteratorReturnIsNotCallable);
            return self.rejected_disposal_promise(p, error);
        }
        let result = match self.call_value(p, method, receiver, &[]) {
            Ok(result) => result,
            Err(error) => return self.rejected_disposal_promise(p, error),
        };
        let awaited = match self.promise_for_value(p, result) {
            Ok(promise) => promise,
            Err(error) => return self.rejected_disposal_promise(p, error),
        };
        let fulfilled = self.native_value(Native::AsyncIteratorDisposeFulfilled);
        self.promise_then(p, awaited, fulfilled, Value::UNDEFINED)
    }
}
