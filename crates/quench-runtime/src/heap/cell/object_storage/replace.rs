//! Replacing and copying an object's property storage.

use super::*;

impl Object {

    pub(crate) fn replace_property_storage(
        &mut self,
        mut properties: ValueVec,
        inline_properties: [Value; INLINE_PROPERTY_COUNT],
        arena: &mut ValueArena,
        extras: &mut ExtrasArena,
        elements: &mut ElementArena,
    ) -> ValueVec {
        let previous = self.properties(extras);
        properties.preserve_integrity_from(previous);
        self.set_properties(properties, arena, extras, elements);
        // Arena storage keeps its position in the payload word (or the extras) instead.
        if properties.has_inline_property_storage() {
            self.store_inline_values(extras, elements, inline_properties);
        }
        previous
    }

    /// The storage handle and inline slots a copy of this object takes, read before the copy's
    /// target is borrowed.
    pub(crate) fn copy_source(&self, extras: &ExtrasArena) -> (ValueVec, [Value; INLINE_PROPERTY_COUNT]) {
        (self.properties(extras), self.inline_values(extras))
    }

    /// Takes `source`'s property values, given `properties`, the arena's duplicate of
    /// `source.properties()`, and the inline slots `copy_source` read, and returns the storage
    /// this object held before.
    pub(crate) fn copy_property_storage_from(
        &mut self,
        source_inline: [Value; INLINE_PROPERTY_COUNT],
        properties: ValueVec,
        arena: &mut ValueArena,
        extras: &mut ExtrasArena,
        elements: &mut ElementArena,
    ) -> ValueVec {
        let previous = self.properties(extras);
        self.set_properties(properties, arena, extras, elements);
        if properties.has_inline_property_storage() {
            self.store_inline_values(extras, elements, source_inline);
        }
        previous
    }

}
