//! String text in side arenas. A flat string's code units live in one run of a side arena: bytes
//! of `latin1` for ASCII and Latin-1 text (one byte per unit), `u16`s of `wide` for the rest. A
//! rope names its two halves by string record id and holds no run. The record-side form,
//! `StringText`, is defined once in `staged::string_layout`, which native code reads too.
//!
//! Stores take `&self`: a store writes only a fresh run (`SideArena::write_fresh`), so no borrowed
//! run is written through, and the arenas need no exclusive borrow to flatten a rope.

use super::side_arena::{ArenaId, ArenaReader, NO_PART, Relocatable, SideArena};
use crate::staged::string_layout::{KIND_ASCII, KIND_LATIN1, KIND_WIDE, NO_RUN, StringText};
use crate::vm::wtf16::Units;

// The run of a text with none is the arena's `NO_PART`, which an arena never hands out.
const _: () = assert!(NO_RUN == NO_PART);

// SAFETY: `StringText` is `repr(C)` integers only: no address in any field, and every bit
// pattern is a value of each field.
unsafe impl Relocatable for StringText {}

/// The side arenas that hold flat string text, one per unit width.
pub(crate) struct StringArenas {
    /// ASCII and Latin-1 units, one byte each.
    pub(crate) latin1: SideArena<u8>,
    /// Units past U+00FF, two bytes each.
    pub(crate) wide: SideArena<u16>,
}

impl Default for StringArenas {
    fn default() -> Self {
        Self::new().expect("the system reserves the string arenas")
    }
}

impl StringArenas {
    /// Both arenas, or `None` where the system refuses their floor reservations.
    pub(crate) fn new() -> Option<Self> {
        Some(Self { latin1: SideArena::new()?, wide: SideArena::new()? })
    }

    /// Read-only snapshots of both arenas for a round's workers (`StringReader`).
    pub(crate) fn reader(&self) -> StringReader {
        StringReader { latin1: self.latin1.reader(), wide: self.wide.reader() }
    }

    /// The base addresses of the two arenas, which native code adds a run's id times the unit
    /// size to (`staged::string_layout::StringBases`).
    pub(crate) fn unit_bases(&self) -> (usize, usize) {
        (self.latin1.base_addr(), self.wide.base_addr())
    }

    /// Copies `units` into the arena of their width and returns their text. Panics when the
    /// arena is exhausted, as the string record space does.
    pub(crate) fn store(&self, units: Units<'_>) -> StringText {
        match units {
            Units::Ascii(bytes) => self.store_narrow(KIND_ASCII, bytes),
            Units::Latin1(bytes) => self.store_narrow(KIND_LATIN1, bytes),
            Units::Wide(wide) => self.store_wide(wide),
        }
    }

    fn store_narrow(&self, kind: u8, bytes: &[u8]) -> StringText {
        let len = u32::try_from(bytes.len()).expect("a string's length is within MAX_STRING_UNITS");
        if bytes.is_empty() {
            return StringText::flat(kind, 0, NO_RUN);
        }
        let id = self.latin1.alloc(len).expect("string arena exhausted");
        self.latin1.write_fresh(id, bytes);
        StringText::flat(kind, len, id.raw())
    }

    fn store_wide(&self, units: &[u16]) -> StringText {
        let len = u32::try_from(units.len()).expect("a string's length is within MAX_STRING_UNITS");
        if units.is_empty() {
            return StringText::flat(KIND_WIDE, 0, NO_RUN);
        }
        let id = self.wide.alloc(len).expect("string arena exhausted");
        self.wide.write_fresh(id, units);
        StringText::flat(KIND_WIDE, len, id.raw())
    }

    /// Copies `text` into the arenas: ASCII narrow, anything else as UTF-16 units. Used for text
    /// that Rust holds as `str` (symbol descriptions).
    pub(crate) fn store_text(&self, text: &str) -> StringText {
        if text.is_ascii() {
            return self.store(Units::Ascii(text.as_bytes()));
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        self.store(Units::Wide(&wide))
    }

    /// The text of a flat run as a Rust string. The arenas hold only text that was valid Unicode
    /// when stored (`store_text`), so nothing is lost.
    pub(crate) fn text_string(&self, t: StringText) -> String {
        String::from_utf8_lossy(&self.text(t).to_utf8()).into_owned()
    }

    /// The units of a flat text, borrowed from its arena. A rope has none of its own: flatten it
    /// (`flatten`) before reading it. Reading a rope is a caller error (debug-asserted); in
    /// release it answers no units.
    pub(crate) fn text(&self, t: StringText) -> Units<'_> {
        match t.kind {
            KIND_ASCII => Units::Ascii(narrow_run(&self.latin1, t)),
            KIND_LATIN1 => Units::Latin1(narrow_run(&self.latin1, t)),
            KIND_WIDE => Units::Wide(wide_run(&self.wide, t)),
            _ => {
                debug_assert!(false, "a rope or parts string is written out before its text is read");
                Units::Latin1(&[])
            }
        }
    }

    /// Returns the run of a flat text to its arena for reuse. A rope names no run of its own,
    /// so nothing is freed for it; its halves are released by their own records.
    pub(crate) fn release(&self, t: StringText) {
        match t.kind {
            KIND_ASCII | KIND_LATIN1 => {
                if let Some(id) = ArenaId::from_raw(t.run) {
                    self.latin1.release(id, t.len);
                }
            }
            KIND_WIDE => {
                if let Some(id) = ArenaId::from_raw(t.run) {
                    self.wide.release(id, t.len);
                }
            }
            _ => {}
        }
    }

    /// The flat text of rope `rope` once its halves `left` and `right` are flat: both halves in
    /// one new run, as wide when either half is wide, else narrow (ASCII only when both are).
    /// `rope` is not released; its caller releases it. Panics as `store` does.
    pub(crate) fn flatten(&self, rope: StringText, left: StringText, right: StringText) -> StringText {
        debug_assert!(rope.is_rope() && !left.is_rope() && !right.is_rope());
        let total = rope.len as usize;
        if left.kind == KIND_WIDE || right.kind == KIND_WIDE {
            let mut units = Vec::with_capacity(total);
            extend_units(&mut units, self.text(left));
            extend_units(&mut units, self.text(right));
            return self.store(Units::Wide(&units));
        }
        let mut bytes = Vec::with_capacity(total);
        bytes.extend_from_slice(narrow_bytes(self.text(left)));
        bytes.extend_from_slice(narrow_bytes(self.text(right)));
        let both_ascii = left.kind == KIND_ASCII && right.kind == KIND_ASCII;
        let units = if both_ascii { Units::Ascii(&bytes) } else { Units::Latin1(&bytes) };
        self.store(units)
    }
}

/// Read-only snapshots of the string arenas, for workers that read flat text while the mutator is
/// stopped. A flat text reads through `narrow_run`/`wide_run` as the arenas do.
#[derive(Clone, Copy)]
pub(crate) struct StringReader {
    latin1: ArenaReader<u8>,
    wide: ArenaReader<u16>,
}

impl StringReader {
    /// The units of a flat text, read from the snapshot. A rope names no run (as `StringArenas::text`).
    pub(crate) fn text(&self, t: StringText) -> Units<'_> {
        match t.kind {
            KIND_ASCII => Units::Ascii(reader_run(&self.latin1, t)),
            KIND_LATIN1 => Units::Latin1(reader_run(&self.latin1, t)),
            KIND_WIDE => Units::Wide(reader_run(&self.wide, t)),
            _ => Units::Latin1(&[]),
        }
    }
}

/// The run of `t` in `reader`, `t.len` elements; empty for an empty run.
fn reader_run<T: Relocatable>(reader: &ArenaReader<T>, t: StringText) -> &[T] {
    match ArenaId::from_raw(t.run) {
        Some(id) => reader.run(id, t.len),
        None => &[],
    }
}

/// The bytes of a flat run of `t` in `arena`; empty for an empty run.
fn narrow_run(arena: &SideArena<u8>, t: StringText) -> &[u8] {
    match ArenaId::from_raw(t.run) {
        Some(id) => arena.run(id, t.len),
        None => &[],
    }
}

/// The units of a flat run of `t` in `arena`; empty for an empty run.
fn wide_run(arena: &SideArena<u16>, t: StringText) -> &[u16] {
    match ArenaId::from_raw(t.run) {
        Some(id) => arena.run(id, t.len),
        None => &[],
    }
}

/// The bytes of narrow units; empty for wide units, which `flatten` never asks for.
fn narrow_bytes(units: Units<'_>) -> &[u8] {
    match units {
        Units::Ascii(bytes) | Units::Latin1(bytes) => bytes,
        Units::Wide(_) => &[],
    }
}

/// Appends the units of `units` to `out`, widening narrow units.
fn extend_units(out: &mut Vec<u16>, units: Units<'_>) {
    match units {
        Units::Ascii(bytes) | Units::Latin1(bytes) => out.extend(bytes.iter().map(|b| u16::from(*b))),
        Units::Wide(wide) => out.extend_from_slice(wide),
    }
}
