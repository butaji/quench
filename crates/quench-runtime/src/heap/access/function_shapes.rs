//! Which shapes live function records hold, for native plans that must not take a read
//! of such a shape for a direct object's.

use crate::bitset::BitSet;
use crate::heap::Heap;

impl Heap {
    /// The shapes live function records hold now, by shape id: a field read planned for one
    /// of them proves a readable record, not a direct object (`NativeFieldLoad::function_shape`).
    pub fn function_shapes(&self) -> BitSet {
        let mut shapes = BitSet::new(0);
        self.function_records.for_each_live(|_, function| {
            shapes.insert_growing(function.object.shape().index());
        });
        shapes
    }
}

#[cfg(test)]
#[path = "function_shapes/tests.rs"]
mod tests;
