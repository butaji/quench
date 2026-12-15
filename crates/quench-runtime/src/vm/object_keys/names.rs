//! The index names an object owns as strings, and Object.getOwnPropertyNames' names.

use super::*;

impl Vm {
    /// The index names `object` owns as strings, ascending: a typed array's or String wrapper's
    /// indices, else the indices its indexed store holds (`array_present_indices`). A real array
    /// adds its `length` after them.
    pub(in crate::vm) fn indexed_name_keys(&mut self, object: Value) -> Option<Vec<Value>> {
        let (indices, array_length) = if matches!(
            self.heap.get(object),
            Some(Cell::TypedArray { .. })
        ) {
            ((0..self.typed_array_length(object)?).collect(), false)
        } else if let Some(length) = self.string_wrapper_length(object) {
            ((0..length).collect(), false)
        } else {
            (
                self.array_present_indices(object),
                self.own_array_length(object).is_some(),
            )
        };
        let mut keys = indices
            .into_iter()
            .map(|index| self.heap.alloc_string(index.to_string().into()))
            .collect::<Vec<_>>();
        if array_length {
            keys.push(self.heap.alloc_string("length".into()));
        }
        Some(keys)
    }

    pub(in crate::vm) fn object_names(
        &mut self,
        p: &ResidualProgram,
        object: Value,
    ) -> Result<Value, JsError> {
        let values = self
            .object_own_key_values(p, object)?
            .into_iter()
            .filter(|key| self.heap.is_string(*key))
            .collect::<Vec<_>>();
        Ok(self.heap.alloc_new_array(
            Self::empty_object(self.proto.array),
            values,
        ))
    }

}
