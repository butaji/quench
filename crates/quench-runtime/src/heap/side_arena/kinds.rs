//! Side arena enumeration and snapshot/reclaim trait across a heap's side arenas.

use super::*;

/// The kinds of side arena a heap holds. A snapshot names each arena's section by its kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ArenaKind {
    /// The string record space's records, verbatim (`RecordSpace::image_bytes`, `records::image`).
    StringRecords,
    /// The object record space's records, verbatim (`records::image`).
    ObjectRecords,
    /// The array record space's records, verbatim (`records::image`).
    ArrayRecords,
    /// The function record space's records, verbatim (`records::image`).
    FunctionRecords,
    /// The collection record space's records, verbatim (`records::image`).
    CollectionRecords,
    /// The promise record space's records, verbatim (`records::image`).
    PromiseRecords,
    /// The iterator record space's records, verbatim (`records::image`).
    IteratorRecords,
    /// The symbol record space's records, verbatim (`records::image`).
    SymbolRecords,
    /// The environment record space's records, verbatim (`records::image`): each holds ids only.
    EnvironmentRecords,
    /// The small string record space's records, verbatim (`records::image`): each names its
    /// text's run in the Latin-1 arena.
    SmallStringRecords,
    /// Object extras: the out-of-line parts of an object record.
    Extras,
    /// Environment slot runs: each environment record's slots, with its header and link.
    EnvironmentRuns,
    /// Array element backings.
    Elements,
    /// String code units: the Latin-1 (one byte per unit) run of a flat string.
    Strings,
    /// String code units past U+00FF: the wide run of a flat string.
    WideStrings,
    /// Collection table keys.
    CollectionKeys,
    /// Collection table values of a Map.
    CollectionValues,
    /// Collection table folded hashes.
    CollectionHashes,
    /// Collection open-addressed index tags.
    CollectionIndexTags,
    /// Collection open-addressed index slots.
    CollectionIndexSlots,
    /// Collection live iterator cursors.
    CollectionIterators,
}

/// A side arena as a snapshot sees it: its used bytes and free lists out, and a section back in.
pub(crate) trait ArenaImage {
    /// The used bytes, which a snapshot writes verbatim, and the free lists.
    fn used_image(&self) -> (&[u8], Ref<'_, Vec<Vec<u32>>>);
    /// Restores the arena from a section and its free lists (`SideArena::map_image`).
    fn restore_image(&mut self, pages: ImagePages<'_>, free: Vec<Vec<u32>>) -> Option<()>;
    /// Coalesces freed runs, lowers `top` down to `floor`, and returns whole dead pages.
    fn return_free_pages(&mut self, floor: u32);
    /// Like `return_free_pages`, skipped on minor collections while released bytes fit warm headroom.
    fn return_minor_free_pages(&mut self, floor: u32);
}

impl Heap {
    /// Every side arena of the heap, with its kind, for the snapshot writer. Each arena that
    /// joins adds its entry to this list and to `side_arenas_mut`.
    pub(crate) fn side_arenas(&self) -> impl Iterator<Item = (ArenaKind, &dyn ArenaImage)> {
        let arenas: [(ArenaKind, &dyn ArenaImage); 5] = [
            (ArenaKind::Strings, &self.string_arenas.latin1),
            (ArenaKind::WideStrings, &self.string_arenas.wide),
            (ArenaKind::Elements, &self.element_arena.words),
            (ArenaKind::Extras, &self.extras_arena.records),
            (ArenaKind::EnvironmentRuns, &self.environment_runs.words),
        ];
        arenas.into_iter().chain(self.collection_arenas.kinds())
    }

    /// Every side arena of the heap, with its kind, for a restore to map sections into.
    pub(crate) fn side_arenas_mut(
        &mut self,
    ) -> impl Iterator<Item = (ArenaKind, &mut dyn ArenaImage)> {
        let arenas: [(ArenaKind, &mut dyn ArenaImage); 5] = [
            (ArenaKind::Strings, &mut self.string_arenas.latin1),
            (ArenaKind::WideStrings, &mut self.string_arenas.wide),
            (ArenaKind::Elements, &mut self.element_arena.words),
            (ArenaKind::Extras, &mut self.extras_arena.records),
            (ArenaKind::EnvironmentRuns, &mut self.environment_runs.words),
        ];
        arenas.into_iter().chain(self.collection_arenas.kinds_mut())
    }
}
