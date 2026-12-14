//! Array builtins: fill copy and delete.

use super::*;

impl Vm {
    pub(in crate::vm) fn delete_array_like_property(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        key: Value,
    ) -> Result<(), JsError> {
        let deleted = self.object_delete_property(p, &[object, key])?;
        if self.truthy(deleted) {
            Ok(())
        } else {
            Err(self.type_error(p, "cannot delete array-like property".into()))
        }
    }

    pub(super) fn move_array_like_property(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        destination: usize,
        source: usize,
    ) -> Result<(), JsError> {
        let source_key = Value::number(source as f64);
        let destination_key = Value::number(destination as f64);
        if self.has_property(p, object, source_key)? {
            let value = self.get_index(p, object, source_key)?;
            self.set_index_mode(p, object, destination_key, value, true)
        } else {
            self.delete_array_like_property(p, object, destination_key)
        }
    }

    pub(in crate::vm) fn array_fill_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        // The plain body (`plain_array_fill`) first: int32 or absent bounds need no guest code.
        if let Some(filled) = self.plain_array_fill(this, args) {
            return Ok(filled);
        }
        let object = self.box_object_or_type_error(p, this)?;
        let length = self.array_like_length(p, object)?;
        let value = args.first().copied().unwrap_or(Value::UNDEFINED);
        let start = args
            .get(1)
            .copied()
            .filter(|value| !value.is_undefined())
            .map(|value| self.coerce_relative_index(p, value, length))
            .transpose()?
            .unwrap_or(0);
        let end = args
            .get(END_ARGUMENT)
            .copied()
            .filter(|value| !value.is_undefined())
            .map(|value| self.coerce_relative_index(p, value, length))
            .transpose()?
            .unwrap_or(length);
        if self.fill_plain_array_elements(object, start..end, value) {
            return Ok(object);
        }
        for index in start..end {
            self.set_index_mode(p, object, Value::number(index as f64), value, true)?;
        }
        Ok(object)
    }

    /// Stores `value` at every index of `indices`, all below the array's length, where each
    /// Set is the plain element store: an extensible, unfrozen array whose elements carry
    /// default attributes and whose prototypes hold no index (`prototypes_hold_no_index`), so
    /// a present element is replaced and a hole defined in place. `false` leaves every index
    /// to the generic Set, having stored none.
    /// Stores `value` at each of the dense `indices` of `array`, which hold elements already.
    fn fill_dense_elements(&mut self, array: Value, indices: std::ops::Range<usize>, value: Value) {
        let Some(array_object) = self.heap.array_store_mut(array, value) else {
            unreachable!("matched an array above");
        };
        super::super::index::mutable_array_elements(array_object.elements_mut(self.heap.extras_arena(), self.heap.element_arena(), self.heap.extras_arena(), self.heap.element_arena()))
            .fill(self.heap.element_arena(), indices, value);
    }

    pub(in crate::vm) fn fill_plain_array_elements(
        &mut self,
        array: Value,
        indices: std::ops::Range<usize>,
        value: Value,
    ) -> bool {
        // One record serves the length, the flags that make every Set plain, and the prototype
        // whose chain is then checked.
        let Some(object) = self.heap.array(array) else {
            return false;
        };
        let dense = object.element_len(self.heap.extras_arena(), self.heap.element_arena());
        let plain = object.is_extensible(self.heap.extras_arena())
            && !object.is_frozen(self.heap.extras_arena())
            && !object.has_indexed_descriptors(self.heap.extras_arena())
            && !object.is_arguments_object(self.heap.extras_arena());
        if !plain || !self.chain_from_holds_no_index(Some(object.proto())) {
            return false;
        }
        let in_dense = indices.start..indices.end.min(dense);
        if !in_dense.is_empty() {
            self.fill_dense_elements(array, in_dense, value);
        }
        if indices.end > dense && self.heap.fills_sparse_tail(array, &indices) {
            self.heap.fill_array_tail(array, value);
            return true;
        }
        for index in dense.max(indices.start)..indices.end {
            self.store_validated_array_element(array, index, value);
        }
        true
    }

    /// The copy step of `concat` and `slice`: the indices `source_range` of `source` defined on
    /// `target` from index `dest` on. Present own data elements of the range are defined as a run
    /// (`append_dense_definitions`), which observes nothing; any other range goes index by index
    /// through HasProperty, Get and CreateDataPropertyOrThrow, a hole leaving its index undefined.
    pub(in crate::vm) fn copy_present_range(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        dest: usize,
        source: Value,
        source_range: std::ops::Range<usize>,
    ) -> Result<(), JsError> {
        let (first, count) = (source_range.start, source_range.len());
        if let Some(values) = self
            .present_dense_elements(source, source_range)
            .map(|values| values.into_owned())
            && self.append_dense_definitions(target, dest, &values)
        {
            return Ok(());
        }
        for offset in 0..count {
            let source_key = Value::number((first + offset) as f64);
            if self.has_property(p, source, source_key)? {
                let value = self.get_index(p, source, source_key)?;
                self.create_data_property_or_throw(p, target, dest + offset, value)?;
            }
        }
        Ok(())
    }

    /// `this[index] = value` into a hole below a dense array's length (`dense_array_length`):
    /// OrdinarySet finds no own element there and, while no prototype claims the index
    /// (`inherited_index_unclaimed`), defines a writable, enumerable, configurable data
    /// element, which the hole's slot then holds.
    pub(in crate::vm) fn fill_dense_hole(
        &mut self,
        this: Value,
        index: usize,
        value: Value,
    ) -> bool {
        if self
            .dense_array_length(this)
            .is_none_or(|length| index >= length)
            || !self.heap.array(this).is_some_and(|object| {
                !object.is_one_based(self.heap.extras_arena(), self.heap.element_arena()) && object.element_at(index, self.heap.extras_arena(), self.heap.element_arena()).is_some_and(Value::is_deleted)
            })
            || !self.inherited_index_unclaimed(this, index)
        {
            return false;
        }
        let Some(object) = self.heap.array_mut(this) else {
            unreachable!("matched an array above");
        };
        super::super::index::set_dense_element(object.elements_mut(self.heap.extras_arena(), self.heap.element_arena()), index, value);
        true
    }

    pub(in crate::vm) fn set_array_like_length(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        length: usize,
    ) -> Result<(), JsError> {
        // A dense array's writable `length` already holding `length` stays as it is.
        if self.dense_array_length(object) == Some(length) {
            return Ok(());
        }
        let atom = self.atom.length;
        if self.heap.array(object).is_some()
            && !self
                .object_data(object)
                .is_some_and(|object| object.is_arguments_object(self.heap.extras_arena()))
        {
            if self
                .property_attributes(object, PropertyKey::string(atom))
                .is_some_and(|attributes| !attributes.writable)
            {
                return Err(self.type_error(p, "array length is not writable".into()));
            }
            if !self.set_array_length(p, object, Value::number(length as f64))? {
                return Err(self.type_error(p, "cannot set array length".into()));
            }
            return Ok(());
        }
        let success =
            self.set_property_with_receiver(p, object, atom, Value::number(length as f64), object)?;
        if success {
            Ok(())
        } else {
            Err(self.type_error(p, "cannot set array-like length".into()))
        }
    }
}
