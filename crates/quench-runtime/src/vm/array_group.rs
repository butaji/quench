use super::*;

impl Vm {
    pub(super) fn array_group_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let Some(elements) = self.core.heap.array_elements(this) else {
            return Err(JsError("array group receiver is not array".into()));
        };
        let length = self.core.heap.sparse_length(this).unwrap_or(elements.len());
        let callback = args.first().copied().unwrap_or(Value::UNDEFINED);
        if !self.is_function(callback) {
            return Err(JsError("array group callback is not callable".into()));
        }
        let this_arg = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        let to_map = native == Native::ArrayGroupToMap;
        let grouped = self.new_group_collection(to_map);
        for index in 0..length {
            let value = self.array_value_at(this, index);
            let key = self.call_value(
                p,
                callback,
                this_arg,
                &[value, Value::number(index as f64), this],
            )?;
            self.add_array_group_element(p, grouped, to_map, key, value)?;
        }
        Ok(grouped)
    }

    /// The collection `groupBy` fills: a Map for `groupToMap`, else a plain object.
    fn new_group_collection(&mut self, to_map: bool) -> Value {
        if to_map {
            self.core.heap.alloc_map(
                Self::empty_object(self.prototypes.map_proto),
                Default::default(),
            )
        } else {
            self.core
                .heap
                .alloc_object(Self::empty_object(self.prototypes.object_proto))
        }
    }

    /// Adds `value` to the bucket of `key` in `grouped`: appended to the bucket the key already
    /// has, else a new bucket of its own.
    fn add_array_group_element(
        &mut self,
        p: &ResidualProgram,
        grouped: Value,
        to_map: bool,
        key: Value,
        value: Value,
    ) -> Result<(), JsError> {
        let key_atom = if to_map {
            None
        } else {
            let text = self.coerce_js_string(p, key)?;
            Some(self.intern_js_atom(&text))
        };
        if let Some(existing) = self.group_bucket_of(grouped, key_atom, key) {
            if self
                .heap
                .grow_array_elements(existing, |elements| elements.push(value))
                .is_none()
            {
                return Err(JsError("array group bucket is not an array".into()));
            }
            return Ok(());
        }
        self.insert_group_bucket(grouped, key_atom, key, value)
    }

    /// The bucket `key` already has in `grouped`: the property of `key_atom` when the key is a
    /// property name, else the map entry of `key`.
    fn group_bucket_of(&self, grouped: Value, key_atom: Option<Atom>, key: Value) -> Option<Value> {
        key_atom
            .and_then(|atom| self.own_property(grouped, atom))
            .or_else(|| {
                self.map_entry_index(grouped, key).and_then(|index| {
                    self.core
                        .heap
                        .map_entries(grouped)
                        .map(|entries| entries.value_at(index))
                })
            })
    }

    /// Starts the bucket of `key` in `grouped` with `value`, stored under `key_atom` or as a map
    /// entry of `key`.
    fn insert_group_bucket(
        &mut self,
        grouped: Value,
        key_atom: Option<Atom>,
        key: Value,
        value: Value,
    ) -> Result<(), JsError> {
        let bucket = self.core.heap.alloc_array(crate::heap::ArrayObject::new(
            Self::empty_object(self.prototypes.array_proto),
            vec![value],
        ));
        if let Some(atom) = key_atom {
            self.set_property(grouped, atom, bucket)?;
        } else {
            let key_hash = self.same_value_zero_hash(key);
            if let Some(entries) = self.core.heap.map_entries_mut(grouped) {
                entries.push((key, bucket), key_hash);
            }
        }
        Ok(())
    }
}
