use super::*;

impl Heap {
    /// Stores `value` at a far `index` of `object`'s indexed store, beside its dense part
    /// (`Object::sparse`); the sparse part moves into dense storage once that fits it.
    pub(crate) fn sparse_set(&mut self, object: Value, index: usize, value: Value) {
        self.note_prototype_elements(object);
        self.write_barrier(object);
        let Some(record) = self.object_mut(object) else {
            return;
        };
        record.mark_sparse_elements();
        let elements = record.sparse_mut();
        elements.values.insert(index, value);
        elements.length = elements.length.max(index.saturating_add(1));
        let (length, sparse_count) = (elements.length, elements.values.len());
        // Dense storage of the whole length takes no more words than the elements hold. Holes
        // in the dense prefix are not elements; counting them would promote an object whose
        // writes only grow its length, doubling its storage at every far write.
        let fills = |count: usize| dense_storage_fits(count.saturating_add(sparse_count), length);
        // Counting the dense prefix's elements is linear, so it runs as the sparse count
        // doubles: a promotion comes at most twice as late, and a write stays O(1) amortized.
        let dense = self.indexed_elements(object);
        let dense_enough = sparse_count.is_power_of_two()
            && fills(dense.map_or(0, |dense| dense.len()))
            && fills(dense.map_or(0, |dense| {
                dense.iter().filter(|value| !value.is_deleted()).count()
            }));
        if length <= MAX_DENSE_ARRAY_HOLE_LENGTH || dense_enough {
            self.materialize_sparse(object, length);
        }
    }
    /// An array's length past its dense part, which its sparse part records.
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
            self.materialize_sparse(array, length);
            return;
        }
        let Some(record) = self.object_mut(array) else {
            return;
        };
        record.mark_sparse_elements();
        let elements = record.sparse_mut();
        if length < elements.length {
            elements.values.retain(|index, _| *index < length);
        }
        elements.length = length;
    }
    /// Moves `object`'s sparse part into dense storage of `length` values.
    pub(super) fn materialize_sparse(&mut self, object: Value, length: usize) {
        let sparse = self.object_mut(object).and_then(Object::take_sparse);
        self.grow_elements(object, |elements| {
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
