//! VM operations: list creation.

use super::*;

impl Vm {
    pub(in crate::vm) fn call_argument_list(
        &mut self,
        p: &ResidualProgram,
        list: Value,
        allow_nullish: bool,
    ) -> Result<Vec<Value>, JsError> {
        if allow_nullish && (list.is_null() || list.is_undefined()) {
            return Ok(Vec::new());
        }
        self.create_list_from_array_like(p, list, ArrayLikeElementKind::Any)
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn create_list_from_array_like(
        &mut self,
        p: &ResidualProgram,
        list: Value,
        element_kind: ArrayLikeElementKind,
    ) -> Result<Vec<Value>, JsError> {
        if !self.is_object_like(list) {
            return Err(self.type_error(p, "array-like list must be an object".into()));
        }
        // A hole-free array or arguments object answers every read below from its own data,
        // which no guest code observes.
        if let Some(values) = self.dense_apply_arguments(list)
            && (matches!(element_kind, ArrayLikeElementKind::Any)
                || values.iter().all(|value| {
                    self.core.heap.is_string(*value) || self.core.heap.is_symbol(*value)
                }))
        {
            return Ok(values.into_vec());
        }
        let object = self.core.heap.root(list);
        let mut elements = Vec::new();
        let outcome = self
            .read_array_like_elements(p, object, element_kind, &mut elements)
            .map(|()| {
                elements
                    .iter()
                    .map(|root| self.core.heap.root_value(*root).unwrap())
                    .collect::<Vec<Value>>()
            });
        for root in elements {
            self.core.heap.release_root(root);
        }
        self.core.heap.release_root(object);
        outcome
    }

    /// Reads the `length` and then the elements of the array-like `object`, rooting each element into
    /// `elements` (the caller releases them); a property-key list rejects a non-key element.
    fn read_array_like_elements(
        &mut self,
        p: &ResidualProgram,
        object: RootId,
        element_kind: ArrayLikeElementKind,
        elements: &mut Vec<RootId>,
    ) -> Result<(), JsError> {
        let length_atom = self.atom_state.length_atom;
        let length_value =
            self.get_property(p, self.core.heap.root_value(object).unwrap(), length_atom)?;
        let length_value = self.core.heap.root(length_value);
        let length_number = self.to_number(p, self.core.heap.root_value(length_value).unwrap());
        self.core.heap.release_root(length_value);
        let length_number = length_number?;
        let length = crate::units::to_length(length_number);
        elements
            .try_reserve(length)
            .map_err(|_| self.type_error(p, "array-like list is too large".into()))?;
        for index in 0..length {
            let atom = self.index_key_atom(index);
            let element = self.get_property(p, self.core.heap.root_value(object).unwrap(), atom)?;
            if matches!(element_kind, ArrayLikeElementKind::PropertyKey)
                && !self.core.heap.is_string(element)
                && !self.core.heap.is_symbol(element)
            {
                return Err(
                    self.type_error(p, "array-like list contains an invalid property key".into())
                );
            }
            elements.push(self.core.heap.root(element));
        }
        Ok(())
    }
}
