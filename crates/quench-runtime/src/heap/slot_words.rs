//! Raw slot-word copies between objects whose slots encode alike (`ValueArena::encodings_match`):
//! the words of a source's values become the target's words, with no decode. The
//! write barrier and the storage replacement are those of `initialize_object_properties`.
use super::*;
use quench_edge::ShapeId;

impl Heap {
    /// The epoch under which slot encodings are current (`ValueArena::owner_epoch`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn slot_encoding_epoch(&self) -> u64 {
        self.properties.owner_epoch()
    }

    /// Whether the first `len` slots of shapes `source` and `target` encode alike
    /// (`ValueArena::encodings_match`).
    pub(crate) fn slot_encodings_match(&self, source: ShapeId, target: ShapeId, len: usize) -> bool {
        self.properties.encodings_match(source, target, len)
    }

    /// Gives `target`, an empty object, the `shape` values of `source` as one arena run of its own,
    /// copying the words as they are. `source` must be an object outside dictionary storage whose
    /// `shape` lists `len` slots in arena words, and the caller proved the encodings match. Tracking
    /// needs no join: the words are the source's, whose owners hold their types, and the target's
    /// owners hold the same types (`encodings_match`). `false`, before any effect, for a source
    /// whose values are not one compact wide run.
    pub(crate) fn copy_slot_words(&mut self, target: Value, source: Value, shape: ShapeId) -> bool {
        let Some(source_vector) = self.object(source).map(|object| object.properties(&self.extras_arena)) else {
            return false;
        };
        let len = self.properties.shape_length(shape);
        if len == 0
            || self.properties.len(source_vector) != len
            || !source_vector.has_compact_range()
            || source_vector.is_narrow()
            || self.object(target).is_none()
        {
            return false;
        }
        let Some(vector) = self.properties.copy_run(source_vector, len, shape) else {
            return false;
        };
        let (object, arena, extras, elements) = self
            .object_arenas_mut(target)
            .expect("property owner is an object");
        let previous = object.replace_property_storage(
            vector,
            [Value::UNDEFINED; INLINE_PROPERTY_COUNT],
            arena,
            extras,
            elements,
        );
        arena.release(previous);
        true
    }
}
