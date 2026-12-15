//! Releasing a dead object's storage: its values in the value arena, then its extras and elements.

use super::*;

impl Object {

    /// Releases a dead object's storage in `arena` (`ValueArena::release`), and answers
    /// whether it owns extras, which its drop frees. Inline values hold no arena words;
    /// without extras the payload word is the storage position alone, upper half zero
    /// (`plain_storage_start`).
    /// Releases a dead object's storage: its values in `values`, and its extras record and rare
    /// extras in `extras`. Inline values hold no arena words; without extras the payload word is
    /// the storage position alone, upper half zero (`plain_storage_start`).
    #[inline(always)]
    pub(crate) fn release_storage(
        &self,
        values: &mut ValueArena,
        extras: &mut ExtrasArena,
        elements: &mut ElementArena,
    ) {
        self.release_values(values, extras);
        if let Some(id) = self.extras_id() {
            elements.release(extras.record(id).elements.run());
            extras.release(id);
        }
    }

    /// Releases a dead object's values in `values`, read through `extras` before its extras
    /// record goes (`release_storage`). An object with inline values holds no arena words.
    pub(crate) fn release_values(&self, values: &mut ValueArena, extras: &ExtrasArena) {
        // An array's sweep releases its properties (`ValueArena::release_ordinary`).
        debug_assert!(!self.is_array());
        if self.meta() & OBJECT_INLINE_STORAGE != 0 {
            return;
        }
        if self.payload >> u32::BITS == 0 {
            values.release(ValueVec::from_parts(self.payload as u32, self.aux()));
            return;
        }
        values.release(self.properties(extras));
    }

}
