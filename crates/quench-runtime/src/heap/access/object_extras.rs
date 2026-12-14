//! Object extras reached through the heap: an object's `ExtrasRecord` and its `RareExtras`, read
//! and changed with the extras arena beside the object records. The `Object` methods take the
//! arena; these name the object by its value.

use super::super::extras_arena::{ExtrasArena, ExtrasRecord};
use super::super::{Heap, Object, RareExtras};
use super::widen_narrow_run;
use crate::value::Value;

impl Heap {
    /// The extras record of the object `value`, where it has one.
    pub(crate) fn object_extras(&self, value: Value) -> Option<&ExtrasRecord> {
        self.object(value)?.extras(&self.extras_arena)
    }

    /// The rare extras of the object `value`, where it has any.
    pub(crate) fn object_rare(&self, value: Value) -> Option<&RareExtras> {
        self.object(value)?.rare(&self.extras_arena)
    }

    /// The rare extras of the object `value` for a change, made empty on first use.
    pub(crate) fn object_rare_mut(&mut self, value: Value) -> Option<&mut RareExtras> {
        let (object, extras) = self.object_and_extras_mut(value)?;
        Some(object.rare_mut(extras))
    }

    /// The object `value` and the extras arena, borrowed apart for a change. Direct objects and
    /// arrays only: the other families' objects keep their extras through their own records.
    fn object_and_extras_mut(&mut self, value: Value) -> Option<(&mut Object, &mut ExtrasArena)> {
        let object: &mut Object = if let Some(record_id) = value.direct_object_index() {
            // SAFETY: a direct-object Value names a live record; `&mut self` is exclusive.
            let object = unsafe { self.object_records.get_live_mut(record_id) };
            widen_narrow_run(object, &mut self.properties, &mut self.extras_arena);
            object
        } else {
            let record_id = value.direct_array_index()?;
            // SAFETY: a direct-array Value names a live array record; the array's object is its
            // first field.
            unsafe { self.array_records.get_live_mut(record_id) }
        };
        Some((object, &mut self.extras_arena))
    }
}
