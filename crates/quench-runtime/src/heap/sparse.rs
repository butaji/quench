use super::*;

impl Heap {
    pub(crate) fn sparse_set(&mut self, array: Value, index: usize, value: Value) {
        self.note_prototype_elements(array);
        self.write_barrier(array);
        if let Some(object) = self.object_mut(array) {
            object.mark_sparse_elements();
        }
        let arrays = self
            .sparse_arrays
            .get_or_insert_with(|| Box::new(FxHashMap::default()));
        let elements = arrays.entry(array).or_default();
        elements.values.insert(index, value);
        elements.length = elements.length.max(index.saturating_add(1));
        let (length, sparse_count) = (elements.length, elements.values.len());
        // Dense storage of the whole length takes no more words than the elements hold. Holes
        // in the dense prefix are not elements; counting them would promote an array whose
        // writes only grow its length, doubling its storage at every far write.
        let fills = |count: usize| dense_storage_fits(count.saturating_add(sparse_count), length);
        // Counting the dense prefix's elements is linear, so it runs as the sparse count
        // doubles: a promotion comes at most twice as late, and a write stays O(1) amortized.
        let dense = self.array_elements(array);
        let dense_enough = sparse_count.is_power_of_two()
            && fills(dense.map_or(0, |dense| dense.len()))
            && fills(dense.map_or(0, |dense| {
                dense.iter().filter(|value| !value.is_deleted()).count()
            }));
        if length <= MAX_DENSE_ARRAY_HOLE_LENGTH || dense_enough {
            self.materialize_sparse_array(array, length);
        }
    }
    pub(crate) fn sparse_set_length(&mut self, array: Value, length: usize) {
        self.note_prototype_elements(array);
        let Some(elements) = self.array_elements(array) else {
            return;
        };
        let dense_length = elements.len();
        let sparse_length = self.sparse_length(array);
        if sparse_length.is_none() && length == dense_length {
            return;
        }
        if length <= MAX_DENSE_ARRAY_HOLE_LENGTH || length <= dense_length {
            self.materialize_sparse_array(array, length);
            return;
        }
        if let Some(object) = self.object_mut(array) {
            object.mark_sparse_elements();
        }
        let arrays = self
            .sparse_arrays
            .get_or_insert_with(|| Box::new(FxHashMap::default()));
        let elements = arrays.entry(array).or_default();
        if length < elements.length {
            elements.values.retain(|index, _| *index < length);
        }
        elements.length = length;
    }
    pub(super) fn materialize_sparse_array(&mut self, array: Value, length: usize) {
        let sparse = self
            .sparse_arrays
            .as_mut()
            .and_then(|arrays| arrays.remove(&array));
        if let Some(arrays) = &mut self.sparse_arrays
            && arrays.is_empty()
        {
            self.sparse_arrays = None;
        }
        self.grow_array_elements(array, |elements| {
            let dense_length = elements.len();
            elements.resize(length, Value::DELETED);
            for (index, value) in sparse.into_iter().flat_map(|elements| elements.values) {
                if index < length && (index >= dense_length || elements[index].is_deleted()) {
                    elements.set(index, value);
                }
            }
        });
    }
}
