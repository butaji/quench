//! The parts of a small string: its string ids and Numbers in 12 bytes, and, once written, the
//! run of its text in the Latin-1 arena (`WRITTEN`). The record holds no address, so it is
//! `Relocatable` and a snapshot keeps the space as an image.

use super::records::STRING_RECORD_CAPACITY;
use super::*;
use crate::heap::side_arena::Relocatable;
use crate::staged::string_layout::{KIND_ASCII, StringText};
use crate::vm::wtf16::MAX_PARTS;

/// The bits of `SmallParts::head` and `tail` that hold a string id.
const ID_MASK: u32 = (1 << 28) - 1;
/// No string part in that place.
const NO_TEXT: u32 = ID_MASK;
/// Where `SmallParts::head` keeps its shape, one of the `SHAPE_*`.
const SHAPE_SHIFT: u32 = 28;
/// `[head] Number [tail]`, either string absent (`NO_TEXT`); `extra` holds the Number, an int32.
const SHAPE_INT_MIDDLE: u32 = 0;
/// `head tail Number`, the Number an int32 in `extra`.
const SHAPE_INT_LAST: u32 = 1;
/// `Number head tail`, the Number an int32 in `extra`.
const SHAPE_INT_FIRST: u32 = 2;
/// `head tail [extra]`, strings only; `extra` holds the third id, or `NO_TEXT`.
const SHAPE_TEXTS: u32 = 3;
/// `Number head`: one string and a Number of any value, its bits in `tail` (low) and `extra`.
const SHAPE_WIDE_FIRST: u32 = 4;
/// `head Number`, as `SHAPE_WIDE_FIRST`.
const SHAPE_WIDE_LAST: u32 = 5;
/// `prefix Number suffix`: `head` holds a template (`SmallTemplates`), the pair of strings
/// around the Number, which may be any double, in `tail` (low) and `extra`.
const SHAPE_WIDE_MIDDLE: u32 = 6;
/// `SmallParts::head`'s flag once the text has been made: the bits below it hold the text's
/// length, `tail` holds the text's run in the Latin-1 arena (`StringArenas`), and `extra` the
/// slot of its latest view (`SmallViews`), which may be stale.
const WRITTEN: u32 = 1 << 31;
/// No view yet.
pub(super) const NO_VIEW: u32 = u32::MAX;
/// The index of a string of three parts' last part, and the two-text count of a string of parts.
const LAST_PART_INDEX: usize = 2;
const TWO_TEXTS: usize = 2;
const _: () =
    assert!(STRING_RECORD_CAPACITY as u32 <= NO_TEXT && SHAPE_WIDE_MIDDLE << SHAPE_SHIFT < WRITTEN);
const _: () = assert!(VIEW_COLLECTION_LIMIT < NO_VIEW);

/// The parts of a string of parts (`Parts`: two or three, at most one a Number) in 12 bytes:
/// string ids in `head` (below its shape) and `tail`, and a third id or an int32 Number in
/// `extra`; a Number beside one string may be any double, in `tail` and `extra`. Once read, the
/// record names its text's run instead (`WRITTEN`).
#[repr(C)]
pub struct SmallParts {
    head: u32,
    tail: u32,
    extra: u32,
}
const _: () = assert!(size_of::<SmallParts>() == 12);

// SAFETY: `SmallParts` is three `u32`s in `repr(C)`, with no padding and no drop glue: it owns
// nothing, and its written text is a run of the Latin-1 arena that the sweep releases (`text`).
// Every bit pattern is a valid record. It holds no address: an unwritten record names its
// template by index (`SmallTemplates`), which only the templates of a heap hold, so a snapshot
// writes every small string out first (`write_out_all_strings`) and the image holds only written
// records, each naming its run by id.
unsafe impl Relocatable for SmallParts {}

impl SmallParts {
    /// The record of the parts of a `Parts` string: its string ids in order, the first `texts`
    /// of `ids`, and its Number with the Number's position, if it has one; `None` when an id
    /// cannot be held, or a Number beside two strings is not an int32.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn new(ids: [u32; 3], texts: usize, number: Option<(f64, usize)>) -> Option<Self> {
        debug_assert!((2..=3).contains(&(texts + usize::from(number.is_some()))));
        let id = |index: usize| if index < texts { ids[index] } else { NO_TEXT };
        if (0..texts).any(|index| ids[index] >= NO_TEXT) {
            return None;
        }
        let Some((number, at)) = number else {
            return Some(Self {
                head: SHAPE_TEXTS << SHAPE_SHIFT | id(0),
                tail: id(1),
                extra: id(LAST_PART_INDEX),
            });
        };
        let Some(int) = crate::value::exact_int32(number) else {
            return Self::wide_number(ids[0], texts, number, at);
        };
        let (shape, head, tail) = match (at, texts) {
            (0, TWO_TEXTS) => (SHAPE_INT_FIRST, id(0), id(1)),
            (0, _) => (SHAPE_INT_MIDDLE, NO_TEXT, id(0)),
            (LAST_PART_INDEX, _) => (SHAPE_INT_LAST, id(0), id(1)),
            _ => (SHAPE_INT_MIDDLE, id(0), id(1)),
        };
        Some(Self {
            head: shape << SHAPE_SHIFT | head,
            tail,
            extra: int as u32,
        })
    }

    /// The record of a Number beside one string, when the Number is no int32: its bits take
    /// `tail` and `extra`. Out of line, as the wide Numbers are the rare shapes.
    #[cold]
    #[inline(never)]
    fn wide_number(text: u32, texts: usize, number: f64, at: usize) -> Option<Self> {
        if texts != 1 {
            return None;
        }
        let shape = if at == 0 {
            SHAPE_WIDE_FIRST
        } else {
            SHAPE_WIDE_LAST
        };
        let bits = number.to_bits();
        Some(Self {
            head: shape << SHAPE_SHIFT | text,
            tail: bits as u32,
            extra: (bits >> u32::BITS) as u32,
        })
    }

    /// The record of `prefix Number suffix` whose strings are the pair `template`
    /// (`Heap::small_template`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn templated(template: u32, number: f64) -> Self {
        debug_assert!(template < NO_TEXT);
        let bits = number.to_bits();
        Self {
            head: SHAPE_WIDE_MIDDLE << SHAPE_SHIFT | template,
            tail: bits as u32,
            extra: (bits >> u32::BITS) as u32,
        }
    }

    /// A record that names `text`, already made (`WRITTEN`): a flat ASCII run of the Latin-1 arena
    /// (`StringArenas::store`), which the record owns and the sweep releases.
    pub(in crate::heap) fn written(text: StringText) -> Self {
        debug_assert!(text.kind == KIND_ASCII && !text.is_rope());
        assert!(text.len < WRITTEN, "a short text");
        Self {
            head: WRITTEN | text.len,
            tail: text.run,
            extra: NO_VIEW,
        }
    }

    /// `tail` and `extra` as one word: a wide Number's bits.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn word(&self) -> u64 {
        u64::from(self.tail) | u64::from(self.extra) << u32::BITS
    }

    /// The slot of a written record's latest view, possibly stale (`NO_VIEW` for none).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn view_slot(&self) -> u32 {
        self.extra
    }

    /// Names `slot` as the latest view of a written record, a hint (`view_slot`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn set_view_slot(&mut self, slot: u32) {
        self.extra = slot;
    }

    /// Whether its text has been made.
    #[inline]
    pub(super) fn is_written(&self) -> bool {
        self.head & WRITTEN != 0
    }

    /// The run of its text, once made: the text the record owns, released by the sweep when the
    /// record dies (`StringArenas::release`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap) fn text(&self) -> Option<StringText> {
        self.is_written()
            .then(|| StringText::flat(KIND_ASCII, self.head & !WRITTEN, self.tail))
    }

    /// Bytes of its text, once made: what the payload ledger counts.
    pub(in crate::heap) fn text_bytes(&self) -> usize {
        if self.is_written() {
            (self.head & !WRITTEN) as usize
        } else {
            0
        }
    }

    /// Its parts in order, each a string id (`NO_TEXT` for none) or a Number; none once written.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn each(&self, templates: &SmallTemplates) -> [Option<Part>; 3] {
        let text = |id: u32| (id != NO_TEXT).then_some(Part::Text(id));
        let (head, tail) = (text(self.head & ID_MASK), text(self.tail));
        let int = Some(Part::Number(f64::from(self.extra as i32)));
        let wide = Some(Part::Number(f64::from_bits(self.word())));
        match self.head >> SHAPE_SHIFT {
            SHAPE_INT_MIDDLE => [head, int, tail],
            SHAPE_INT_LAST => [head, tail, int],
            SHAPE_INT_FIRST => [int, head, tail],
            SHAPE_TEXTS => [head, tail, text(self.extra)],
            SHAPE_WIDE_FIRST => [wide, head, None],
            SHAPE_WIDE_LAST => [head, wide, None],
            SHAPE_WIDE_MIDDLE => {
                let (prefix, suffix) = templates.pairs[(self.head & ID_MASK) as usize];
                [Some(Part::Text(prefix)), wide, Some(Part::Text(suffix))]
            }
            _ => [None; MAX_PARTS],
        }
    }

    /// The string parts not yet written out: what a collector traces. Every shape but
    /// `SHAPE_WIDE_MIDDLE`, whose template's strings stay rooted (`SmallTemplates`), keeps an id
    /// in `head`; all but the wide shapes one in `tail`, and only `SHAPE_TEXTS` a third in `extra`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap) fn for_each_text(&self, mut visit: impl FnMut(u32)) {
        if self.is_written() {
            return;
        }
        let shape = self.head >> SHAPE_SHIFT;
        let head = self.head & ID_MASK;
        if head != NO_TEXT && shape != SHAPE_WIDE_MIDDLE {
            visit(head);
        }
        if shape <= SHAPE_TEXTS && self.tail != NO_TEXT {
            visit(self.tail);
        }
        if shape == SHAPE_TEXTS && self.extra != NO_TEXT {
            visit(self.extra);
        }
    }
}

