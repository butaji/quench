//! Looking up a set record and reading a set's snapshot: the record of a set-like argument, its has-membership, and the live entries of a set.

use super::*;

impl Vm {
    pub(super) fn get_set_record(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<SetRecord, JsError> {
        let receiver_root = self.core.heap.root(value);
        if self.core.heap.is_set(value) {
            return Ok(SetRecord::Native {
                set: value,
                root: receiver_root,
            });
        }
        let size = self.set_like_size(p, value, receiver_root)?;
        let has_root = self.set_like_has_root(p, value, receiver_root)?;
        let keys_root = self.set_like_keys_root(p, value, receiver_root, has_root)?;
        Ok(SetRecord::Like {
            size,
            receiver_root,
            has_root,
            keys_root,
        })
    }

    /// The `size` of a Set-like `value`, read as a non-negative number; the receiver's root is
    /// released on failure.
    fn set_like_size(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        receiver_root: RootId,
    ) -> Result<f64, JsError> {
        let size_atom = self.intern_atom("size");
        match self
            .get_property(p, value, size_atom)
            .and_then(|value| self.to_number(p, value))
        {
            Ok(size) if !size.is_nan() && size >= 0.0 => Ok(size),
            Ok(_) => {
                self.core.heap.release_root(receiver_root);
                Err(self.type_error(p, "Set-like size is invalid".into()))
            }
            Err(error) => {
                self.core.heap.release_root(receiver_root);
                Err(error)
            }
        }
    }

    /// A root of the `has` method of a Set-like `value`, which must be callable.
    fn set_like_has_root(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        receiver_root: RootId,
    ) -> Result<RootId, JsError> {
        let receiver = self.core.heap.root_value(receiver_root).unwrap_or(value);
        let has_atom = self.intern_atom("has");
        let has = match self.get_property(p, receiver, has_atom) {
            Ok(has) => has,
            Err(error) => {
                self.core.heap.release_root(receiver_root);
                return Err(error);
            }
        };
        if !self.is_function(has) {
            self.core.heap.release_root(receiver_root);
            return Err(self.type_error(p, "Set-like has is not callable".into()));
        }
        Ok(self.core.heap.root(has))
    }

    /// A root of the `keys` method of a Set-like `value`, which must be callable.
    fn set_like_keys_root(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        receiver_root: RootId,
        has_root: RootId,
    ) -> Result<RootId, JsError> {
        let receiver = self.core.heap.root_value(receiver_root).unwrap_or(value);
        let keys_atom = self.intern_atom("keys");
        let keys = match self.get_property(p, receiver, keys_atom) {
            Ok(keys) => keys,
            Err(error) => {
                self.core.heap.release_root(has_root);
                self.core.heap.release_root(receiver_root);
                return Err(error);
            }
        };
        let keys_root = self.core.heap.root(keys);
        if !self.is_function(keys) {
            self.core.heap.release_root(keys_root);
            self.core.heap.release_root(has_root);
            self.core.heap.release_root(receiver_root);
            return Err(self.type_error(p, "Set-like keys is not callable".into()));
        }
        Ok(keys_root)
    }

    pub(super) fn set_record_has(
        &mut self,
        p: &ResidualProgram,
        other: &SetRecord,
        value: Value,
    ) -> Result<bool, JsError> {
        match other {
            SetRecord::Native { set, .. } => Ok(self.set_entry_index(*set, value).is_some()),
            SetRecord::Like {
                receiver_root,
                has_root,
                ..
            } => {
                let receiver = self
                    .heap
                    .root_value(*receiver_root)
                    .unwrap_or(Value::UNDEFINED);
                let has = self
                    .core
                    .heap
                    .root_value(*has_root)
                    .unwrap_or(Value::UNDEFINED);
                let result = self.call_value(p, has, receiver, &[value])?;
                Ok(self.truthy(result))
            }
        }
    }

    pub(super) fn set_snapshot(&self, set: Value) -> Option<Vec<Value>> {
        self.core
            .heap
            .set_entries(set)
            .map(|entries| entries.to_vec())
    }
}
