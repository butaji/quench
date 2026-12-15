//! The shape memo's string values of enumerable keys, made once per shape.

use super::*;

impl Vm {
    /// The same keys as `own_enumerable_keys_cached`, as string values, memoized per shape in
    /// the same `enumerable_key_table` entry. The heap does not keep an atom's string, so
    /// `begin_collection` drops the values; a caller that holds one across a collection roots it
    /// as it would any other value. `None` wherever `own_enumerable_keys_cached` is `None`.
    pub(crate) fn own_enumerable_key_values_cached(
        &mut self,
        object: Value,
    ) -> Option<std::rc::Rc<[Value]>> {
        if !self.shape_lists_enumerable_keys(object) {
            return None;
        }
        let data = self.object_data(object)?;
        let shape = data.shape();
        if data.has_side_descriptors(self.heap.extras_arena()) || self.shape_is_dictionary(shape) {
            return None;
        }
        self.own_enumerable_key_values_of_shape(object, shape)
    }

    /// `own_enumerable_key_values_cached` for `object` whose `shape` the caller has tested (a
    /// non-dictionary shape with no side descriptors), so the record is not read again.
    pub(in crate::vm) fn own_enumerable_key_values_of_shape(
        &mut self,
        object: Value,
        shape: ShapeId,
    ) -> Option<std::rc::Rc<[Value]>> {
        if self.holds_index_keys(object) {
            return None;
        }
        if let Some(values) = self
            .shape
            .enumerable_key_table
            .get(shape)
            .and_then(|keys| keys.values.clone())
        {
            return Some(values);
        }
        let atoms = self.own_enumerable_keys_cached(object)?;
        let values: std::rc::Rc<[Value]> =
            atoms.iter().map(|&atom| self.atom_string(atom)).collect();
        self.shape.enumerable_key_table.set_values(shape, values.clone());
        Some(values)
    }

}
