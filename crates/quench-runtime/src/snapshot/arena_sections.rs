//! The arena table of a snapshot: each side arena's used bytes, written verbatim after a table
//! and page-aligned, so a restore maps each section from the snapshot's file instead of decoding
//! it. The heap writes the table ahead of its slots and reads it back first.
//!
//! Layout: `page` (u64, the writer's page size), the section count (u32), then per section its
//! kind, `offset` (u64, from the data start), `len` (u64, bytes) and its free lists (a `u32` count,
//! then each list as `u32s`). Zeroes follow up to the next multiple of `page`: the data start.
//! Each section sits at `data start + offset`, padded to `page`, one after another, and the reader
//! checks that they do.

use super::*;
use crate::heap::{ArenaImage, ArenaKind, ImagePages, page_bytes};

/// One section of the table: which arena it restores, and where its bytes lie in the snapshot.
pub(crate) struct ArenaSection {
    pub(crate) kind: ArenaKind,
    /// The first byte, from the snapshot's start.
    pub(crate) position: usize,
    pub(crate) len: usize,
    pub(crate) free: Vec<Vec<u32>>,
}

snapshot_enum!(arena_kind: ArenaKind {
    StringRecords,
    ObjectRecords,
    ArrayRecords,
    FunctionRecords,
    CollectionRecords,
    PromiseRecords,
    IteratorRecords,
    SymbolRecords,
    EnvironmentRecords,
    SmallStringRecords,
    Extras,
    Elements,
    EnvironmentRuns,
    Strings,
    WideStrings,
    CollectionKeys,
    CollectionValues,
    CollectionHashes,
    CollectionIndexTags,
    CollectionIndexSlots,
    CollectionIterators,
});

/// A table entry as read, before its section is placed.
struct TableEntry {
    kind: ArenaKind,
    offset: usize,
    len: usize,
    free: Vec<Vec<u32>>,
}

fn truncated() -> SnapshotError {
    SnapshotError("truncated snapshot".into())
}

impl Writer<'_> {
    /// Writes the table for `arenas` and the record `images`, then each section's used bytes, each
    /// section page-aligned. A record image has no free lists: its live ids follow in the stream.
    pub(crate) fn arena_sections<'h>(
        &mut self,
        arenas: impl Iterator<Item = (ArenaKind, &'h dyn ArenaImage)>,
        images: &[(ArenaKind, &[u8])],
    ) {
        let arenas: Vec<(ArenaKind, &dyn ArenaImage)> = arenas.collect();
        let page = page_bytes();
        self.u64(page as u64);
        self.len(arenas.len() + images.len());
        let mut offset = 0;
        for (kind, arena) in &arenas {
            let (used, free) = arena.used_image();
            offset = self.table_entry(*kind, offset, used.len(), &free, page);
        }
        for (kind, used) in images {
            offset = self.table_entry(*kind, offset, used.len(), &[], page);
        }
        self.pad_to(page);
        for (_, arena) in &arenas {
            let (used, _) = arena.used_image();
            self.wire.raw(used);
            self.pad_to(page);
        }
        for (_, used) in images {
            self.wire.raw(used);
            self.pad_to(page);
        }
    }

    /// Writes one table entry at `offset` from the data start, and returns the offset past its
    /// page-aligned section.
    fn table_entry(
        &mut self,
        kind: ArenaKind,
        offset: usize,
        len: usize,
        free: &[Vec<u32>],
        page: usize,
    ) -> usize {
        arena_kind::write(self, kind);
        self.u64(offset as u64);
        self.u64(len as u64);
        self.len(free.len());
        for list in free {
            self.u32s(list);
        }
        offset + len.next_multiple_of(page)
    }

    /// Pads with zeroes to a multiple of `multiple` bytes from the snapshot's start.
    fn pad_to(&mut self, multiple: usize) {
        let len = self.wire.bytes.len().next_multiple_of(multiple);
        self.wire.bytes.resize(len, 0);
    }
}

impl<'a> Reader<'a> {
    /// Reads the table and moves past the section data, which `section_pages` maps instead.
    pub(crate) fn read_arena_sections(&mut self) -> SnapshotResult<Vec<ArenaSection>> {
        let page = usize::try_from(self.u64()?)
            .ok()
            .filter(|page| page.is_power_of_two())
            .ok_or_else(|| SnapshotError("invalid snapshot page size".into()))?;
        let count = self.len()?;
        let mut table = Vec::with_capacity(count.min(MAX_PREALLOCATED_ITEMS));
        for _ in 0..count {
            table.push(self.arena_table_entry()?);
        }
        let data = self.wire.position().next_multiple_of(page);
        let (sections, end) = place_sections(table, data, page)?;
        self.skip_to(end)?;
        Ok(sections)
    }

    fn arena_table_entry(&mut self) -> SnapshotResult<TableEntry> {
        let kind = arena_kind::read(self)?;
        let offset = usize::try_from(self.u64()?).map_err(|_| truncated())?;
        let len = usize::try_from(self.u64()?).map_err(|_| truncated())?;
        let free = read_list(self, |reader| reader.u32s())?;
        Ok(TableEntry {
            kind,
            offset,
            len,
            free,
        })
    }

    /// The bytes of `section`, mapped from the file that holds them or copied (`ImagePages`).
    pub(crate) fn section_pages(&self, section: &ArenaSection) -> SnapshotResult<ImagePages<'a>> {
        ImagePages::of_section(self.wire.input(), section.position, section.len).ok_or_else(truncated)
    }

    /// Moves the cursor to `position` without reading what lies between. The bytes passed over
    /// are released now, and nothing after them, so a section is never released unread.
    fn skip_to(&mut self, position: usize) -> SnapshotResult<()> {
        if position < self.wire.position() || position > self.wire.input().len() {
            return Err(truncated());
        }
        self.release_through(self.wire.position());
        self.wire.seek(position);
        self.released = position;
        Ok(())
    }
}

/// Places each entry at the data start plus its offset, which must be where the previous section
/// ends, and returns the sections with the end of the last one.
fn place_sections(
    table: Vec<TableEntry>,
    data: usize,
    page: usize,
) -> SnapshotResult<(Vec<ArenaSection>, usize)> {
    let mut sections = Vec::with_capacity(table.len());
    let mut end = data;
    for entry in table {
        let position = data.checked_add(entry.offset).filter(|at| *at == end);
        let position =
            position.ok_or_else(|| SnapshotError("snapshot arena section out of place".into()))?;
        let padded = entry
            .len
            .checked_next_multiple_of(page)
            .ok_or_else(truncated)?;
        end = position.checked_add(padded).ok_or_else(truncated)?;
        sections.push(ArenaSection {
            kind: entry.kind,
            position,
            len: entry.len,
            free: entry.free,
        });
    }
    Ok((sections, end))
}
