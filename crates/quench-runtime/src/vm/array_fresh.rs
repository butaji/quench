//! Stores into dense arrays no guest code reaches yet: the arrays builtins build.

use super::{Value, Vm};

impl Vm {
    /// Append an own data element to an unexposed dense array. No guest code runs.
    pub(super) fn append_fresh_array_element(&mut self, array: Value, value: Value) -> usize {
        let Some(grown) = self.heap.array_mutation(array).map(|mut edge| edge.push_element(value)) else {
            unreachable!("fresh array owner remains an array");
        };
        self.heap.charge_grown_elements(grown);
        self.heap
            .indexed_element_len(array)
            .expect("fresh array owner remains an array")
    }

    /// Store element `index` of a dense array no guest code reaches, at most one past its
    /// end: its own data property, every element a default one. The store passes the write
    /// barrier, since the array may have been promoted while guest code ran.
    ///
    /// An element inside the array's storage is one store (`Mutation::write_element`), inlined into
    /// each step; only the growth past the end (`grow_fresh_array_element`) is out of line.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn store_fresh_array_element(&mut self, array: Value, index: usize, value: Value) {
        let Some(len) = self.heap.indexed_element_len(array) else {
            unreachable!("fresh array owner remains an array");
        };
        if index < len {
            // In place where the backing takes it: `hole_array`'s double holes stay unwidened.
            let Some(mut edge) = self.heap.array_mutation(array) else {
                unreachable!("fresh array owner remains an array");
            };
            edge.write_element(index, value);
        } else {
            self.grow_fresh_array_element(array, index, value);
        }
    }

    /// `store_fresh_array_element` of `index`, the element one past a fresh array's end: the
    /// array grows by it, and the growth is charged to the heap.
    #[cold]
    #[inline(never)]
    fn grow_fresh_array_element(&mut self, array: Value, index: usize, value: Value) {
        debug_assert_eq!(
            Some(index),
            self.heap.indexed_element_len(array),
            "a fresh array grows by one element at a time"
        );
        let Some(grown) = self.heap.array_mutation(array).map(|mut edge| edge.push_element(value)) else {
            unreachable!("fresh array owner remains an array");
        };
        self.heap.charge_grown_elements(grown);
    }
}
