//! String text in side arenas. A flat string's code units live in one run of a side arena: bytes
//! of `latin1` for ASCII and Latin-1 text (one byte per unit), `u16`s of `wide` for the rest. A
//! rope names its two halves by string record id and holds no run. The record-side form,
//! `StringText`, is defined once in `staged::string_layout`, which native code reads too.
//!
//! Stores take `&self`: a store writes only a fresh run (`SideArena::write_fresh`), so no borrowed
//! run is written through, and the arenas need no exclusive borrow to flatten a rope.

use super::side_arena::{ArenaId, NO_PART, Relocatable, SideArena};
use crate::staged::string_layout::{KIND_ASCII, KIND_LATIN1, KIND_WIDE, NO_RUN, StringText};
use crate::vm::wtf16::Units;

// The run of a text with none is the arena's `NO_PART`, which an arena never hands out.
const _: () = assert!(NO_RUN == NO_PART);

// SAFETY: `StringText` is `repr(C)` integers only: no address in any field, and every bit
// pattern is a value of each field.
unsafe impl Relocatable for StringText {}

/// Minimum ASCII arena leaf size eligible for shared `Rc<str>` handles across ropes and eval sources.
pub(crate) const ROPE_SHARED_LEAF_MIN_BYTES: usize = 4096;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct RunSpan {
    run: u32,
    len: u32,
}

/// The side arenas that hold flat string text, one per unit width.
#[derive(Default)]
pub(crate) struct StringArenas {
    /// ASCII and Latin-1 units, one byte each.
    pub(crate) latin1: SideArena<u8>,
    /// Units past U+00FF, two bytes each.
    pub(crate) wide: SideArena<u16>,
    /// Weak shared ASCII `Rc<str>` handles keyed by arena run span so large leaves copy at most once.
    shared_ascii: std::cell::RefCell<rustc_hash::FxHashMap<RunSpan, std::rc::Weak<str>>>,
}


impl StringArenas {
    /// The base addresses of the two arenas, which native code adds a run's id times the unit
    /// size to (`Table::LatinUnits`, `Table::WideUnits`).
    #[inline]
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

    /// Returns one shared `Rc<str>` handle per live `KIND_ASCII` arena run (`>= ROPE_SHARED_LEAF_MIN_BYTES`),
    /// copying bytes out of `latin1` at most once while any `RopeText` / `JsString` holds a reference.
    pub(crate) fn shared_ascii_leaf(&self, text: StringText) -> std::rc::Rc<str> {
        debug_assert!(
            text.kind == KIND_ASCII && (text.len as usize) >= ROPE_SHARED_LEAF_MIN_BYTES
        );
        let key = RunSpan {
            run: text.run,
            len: text.len,
        };
        if let Some(existing) = self
            .shared_ascii
            .borrow()
            .get(&key)
            .and_then(std::rc::Weak::upgrade)
        {
            return existing;
        }
        let bytes = narrow_run(&self.latin1, text);
        // SAFETY: `KIND_ASCII` runs store valid ASCII bytes, which are valid UTF-8.
        let shared: std::rc::Rc<str> =
            std::rc::Rc::from(unsafe { std::str::from_utf8_unchecked(bytes) });
        self.shared_ascii
            .borrow_mut()
            .insert(key, std::rc::Rc::downgrade(&shared));
        shared
    }

    /// Returns the run of a flat text to its arena for reuse. A rope names no run of its own,
    /// so nothing is freed for it; its halves are released by their own records.
    pub(crate) fn release(&self, t: StringText) {
        match t.kind {
            KIND_ASCII | KIND_LATIN1 => {
                if t.kind == KIND_ASCII && (t.len as usize) >= ROPE_SHARED_LEAF_MIN_BYTES {
                    self.shared_ascii.borrow_mut().remove(&RunSpan {
                        run: t.run,
                        len: t.len,
                    });
                }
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

    /// Read the leaf widths before allocating, then copy the leaves in string order.
    /// The width pass reads descriptors only and stops at the first wide leaf.
    pub(crate) fn flatten(
        &self,
        rope: super::string_record::StringRecord,
        leaves: impl Iterator<Item = StringText> + Clone,
    ) -> StringText {
        debug_assert!(rope.is_rope());
        let total = rope.text().len as usize;
        if !rope.ascii() && leaves.clone().any(|leaf| leaf.kind == KIND_WIDE) {
            let mut units = Vec::with_capacity(total);
            for text in leaves {
                self.text(text).extend_into(&mut units);
            }
            debug_assert_eq!(units.len(), total);
            return self.store_wide(&units);
        }
        let kind = if rope.ascii() { KIND_ASCII } else { KIND_LATIN1 };
        let mut bytes = Vec::with_capacity(total);
        for text in leaves {
            match self.text(text) {
                Units::Ascii(run) | Units::Latin1(run) => bytes.extend_from_slice(run),
                Units::Wide(_) => unreachable!("the width pass selects wide storage"),
            }
        }
        debug_assert_eq!(bytes.len(), total);
        self.store_narrow(kind, &bytes)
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
