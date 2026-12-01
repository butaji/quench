//! Looking up a set record and reading a set's snapshot: the record of a set-like argument, its has-membership, and the live entries of a set.

use super::*;

impl Vm {
    pub(super) fn get_set_record(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<SetRecord, JsError> {
        let receiver_root = self.heap.root(value);
        if self.heap.is_set(value) {
            return Ok(SetRecord::Native {
                set: value,
                root: receiver_root,
            });
        }
        let size_atom = self.intern_atom("size");
        let size = match self
            .get_property(p, value, size_atom)
            .and_then(|value| self.to_number(p, value))
        {
            Ok(size) if !size.is_nan() && size >= 0.0 => size,
            Ok(_) => {
                self.heap.release_root(receiver_root);
                return Err(self.type_error(p, "Set-like size is invalid".into()));
            }
            Err(error) => {
                self.heap.release_root(receiver_root);
                return Err(error);
            }
        };
        let receiver = self.heap.root_value(receiver_root).unwrap_or(value);
        let has_atom = self.intern_atom("has");
        let has = match self.get_property(p, receiver, has_atom) {
            Ok(has) => has,
            Err(error) => {
                self.heap.release_root(receiver_root);
                return Err(error);
            }
        };
        if !self.is_function(has) {
            self.heap.release_root(receiver_root);
            return Err(self.type_error(p, "Set-like has is not callable".into()));
        }
        let has_root = self.heap.root(has);
        let receiver = self.heap.root_value(receiver_root).unwrap_or(value);
        let keys_atom = self.intern_atom("keys");
        let keys = match self.get_property(p, receiver, keys_atom) {
            Ok(keys) => keys,
            Err(error) => {
                self.heap.release_root(has_root);
                self.heap.release_root(receiver_root);
                return Err(error);
            }
        };
        let keys_root = self.heap.root(keys);
        if !self.is_function(keys) {
            self.heap.release_root(keys_root);
            self.heap.release_root(has_root);
            self.heap.release_root(receiver_root);
            return Err(self.type_error(p, "Set-like keys is not callable".into()));
        }
        Ok(SetRecord::Like {
            size,
            receiver_root,
            has_root,
            keys_root,
        })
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
                let has = self.heap.root_value(*has_root).unwrap_or(Value::UNDEFINED);
                let result = self.call_value(p, has, receiver, &[value])?;
                Ok(self.truthy(result))
            }
        }
    }

    pub(super) fn set_snapshot(&self, set: Value) -> Option<Vec<Value>> {
        self.heap.set_entries(set).map(|entries| entries.to_vec())
    }
}
