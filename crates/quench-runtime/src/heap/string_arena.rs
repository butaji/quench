//! String text in side arenas. A flat string's code units live in one run of a side arena: bytes
//! of `latin1` for ASCII and Latin-1 text (one byte per unit), `u16`s of `wide` for the rest. A
//! rope names its two halves by string slot id and holds no run. A `StringText` is the
//! record-side form of that text: plain integers, so a record holds it with no address.

use super::side_arena::{ArenaId, NO_PART, Relocatable, SideArena};
use crate::vm::wtf16::Units;

/// The kinds of `StringText`: ASCII bytes, Latin-1 bytes, wide units, and a rope.
pub(crate) const KIND_ASCII: u8 = 0;
pub(crate) const KIND_LATIN1: u8 = 1;
pub(crate) const KIND_WIDE: u8 = 2;
pub(crate) const KIND_ROPE: u8 = 3;

/// The side arenas that hold flat string text, one per unit width.
pub(crate) struct StringArenas {
    /// ASCII and Latin-1 units, one byte each.
    pub(crate) latin1: SideArena<u8>,
    /// Units past U+00FF, two bytes each.
    pub(crate) wide: SideArena<u16>,
}

/// A string's text as a record holds it. A flat kind names its run by `run` (`NO_PART` for an
/// empty one) and has `len` units; a rope names its halves by string slot id in `left` and
/// `right`, and its `len` is their total.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub(crate) struct StringText {
    pub(crate) kind: u8,
    pub(crate) len: u32,
    pub(crate) run: u32,
    pub(crate) left: u32,
    pub(crate) right: u32,
}

// SAFETY: `StringText` is `repr(C)` integers only: no address in any field, and every bit
// pattern is a value of each field.
unsafe impl Relocatable for StringText {}

impl StringText {
    /// The text of a flat run of `len` units of `kind` at `run`.
    pub(crate) const fn flat(kind: u8, len: u32, run: u32) -> Self {
        Self { kind, len, run, left: NO_PART, right: NO_PART }
    }

    /// The text of a rope of `len` units whose halves are the string slots `left` and `right`.
    pub(crate) const fn rope(len: u32, left: u32, right: u32) -> Self {
        Self { kind: KIND_ROPE, len, run: NO_PART, left, right }
    }

    pub(crate) const fn is_rope(self) -> bool {
        self.kind == KIND_ROPE
    }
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

    /// Copies `units` into the arena of their width and returns their text. Panics when the
    /// arena is exhausted, as the string record space does.
    pub(crate) fn store(&mut self, units: Units<'_>) -> StringText {
        match units {
            Units::Ascii(bytes) => self.store_narrow(KIND_ASCII, bytes),
            Units::Latin1(bytes) => self.store_narrow(KIND_LATIN1, bytes),
            Units::Wide(wide) => self.store_wide(wide),
        }
    }

    fn store_narrow(&mut self, kind: u8, bytes: &[u8]) -> StringText {
        let len = u32::try_from(bytes.len()).expect("a string's length is within MAX_STRING_UNITS");
        if bytes.is_empty() {
            return StringText::flat(kind, 0, NO_PART);
        }
        let id = self.latin1.alloc(len).expect("string arena exhausted");
        self.latin1.run_mut(id, len).copy_from_slice(bytes);
        StringText::flat(kind, len, id.raw())
    }

    fn store_wide(&mut self, units: &[u16]) -> StringText {
        let len = u32::try_from(units.len()).expect("a string's length is within MAX_STRING_UNITS");
        if units.is_empty() {
            return StringText::flat(KIND_WIDE, 0, NO_PART);
        }
        let id = self.wide.alloc(len).expect("string arena exhausted");
        self.wide.run_mut(id, len).copy_from_slice(units);
        StringText::flat(KIND_WIDE, len, id.raw())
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
                debug_assert!(false, "a rope is flattened before its text is read");
                Units::Latin1(&[])
            }
        }
    }

    /// Returns the run of a flat text to its arena for reuse. A rope names no run of its own,
    /// so nothing is freed for it; its halves are released by their own records.
    pub(crate) fn release(&mut self, t: StringText) {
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
    pub(crate) fn flatten(&mut self, rope: StringText, left: StringText, right: StringText) -> StringText {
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
