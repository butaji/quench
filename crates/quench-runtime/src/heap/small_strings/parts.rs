//! The parts of a small string: its string ids and Numbers in 12 bytes, and the text
//! a written one owns (`WRITTEN`).

use super::records::STRING_RECORD_CAPACITY;
use super::*;
use crate::value_vec::HALF_WORD_BITS;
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
/// length, and `tail` (low) with `extra` one word (`written_word`): the address `Rc::into_raw`
/// gave for its storage over `VIEW_BITS`, and below them the slot of its latest view
/// (`SmallViews`), which may be stale.
const WRITTEN: u32 = 1 << 31;
/// Bits of the written word holding the view slot.
const VIEW_BITS: u32 = 19;
pub(super) const VIEW_MASK: u64 = (1 << VIEW_BITS) - 1;
/// No view yet, or a slot the word cannot hold.
pub(super) const NO_VIEW: u32 = VIEW_MASK as u32;
/// Low bits a text storage address always has clear (its `Rc` is word aligned).
const TEXT_ALIGN_BITS: u32 = 3;
/// The index of a string of three parts' last part, and the two-text count of a string of parts.
const LAST_PART_INDEX: usize = 2;
const TWO_TEXTS: usize = 2;
const _: () =
    assert!(STRING_RECORD_CAPACITY as u32 <= NO_TEXT && SHAPE_WIDE_MIDDLE << SHAPE_SHIFT < WRITTEN);
const _: () = assert!(VIEW_COLLECTION_LIMIT < NO_VIEW && 48 - TEXT_ALIGN_BITS + VIEW_BITS <= 64);

/// The parts of a string of parts (`Parts`: two or three, at most one a Number) in 12 bytes:
/// string ids in `head` (below its shape) and `tail`, and a third id or an int32 Number in
/// `extra`; a Number beside one string may be any double, in `tail` and `extra`. Once read, the
/// record owns its text instead (`WRITTEN`).
#[repr(C)]
pub struct SmallParts {
    head: u32,
    pub(super) tail: u32,
    extra: u32,
}
const _: () = assert!(size_of::<SmallParts>() == 12);

impl SmallParts {
    /// The record of the parts of a `Parts` string: its string ids in order, the first `texts`
    /// of `ids`, and its Number with the Number's position, if it has one; `None` when an id
    /// cannot be held, or a Number beside two strings is not an int32.
    #[inline(always)]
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
            extra: (bits >> HALF_WORD_BITS) as u32,
        })
    }

    /// The record of `prefix Number suffix` whose strings are the pair `template`
    /// (`Heap::small_template`).
    #[inline(always)]
    pub(crate) fn templated(template: u32, number: f64) -> Self {
        debug_assert!(template < NO_TEXT);
        let bits = number.to_bits();
        Self {
            head: SHAPE_WIDE_MIDDLE << SHAPE_SHIFT | template,
            tail: bits as u32,
            extra: (bits >> HALF_WORD_BITS) as u32,
        }
    }

    /// A record that owns `text`, already made (`WRITTEN`).
    pub(in crate::heap) fn written(text: JsString) -> Self {
        let text = text.into_shared_ascii();
        let length = u32::try_from(text.len())
            .ok()
            .filter(|length| length & WRITTEN == 0)
            .expect("a short text");
        let address = Rc::into_raw(text).cast::<u8>() as u64;
        debug_assert!(address.trailing_zeros() >= TEXT_ALIGN_BITS && address >> 48 == 0);
        let word = address >> TEXT_ALIGN_BITS << VIEW_BITS | u64::from(NO_VIEW);
        Self {
            head: WRITTEN | length,
            tail: word as u32,
            extra: (word >> HALF_WORD_BITS) as u32,
        }
    }

    /// `tail` and `extra` as one word: a wide Number's bits, or a written text's address and view.
    #[inline(always)]
    fn word(&self) -> u64 {
        u64::from(self.tail) | u64::from(self.extra) << HALF_WORD_BITS
    }

    /// The slot of a written record's latest view, possibly stale (`NO_VIEW` for none).
    #[inline(always)]
    pub(super) fn view_slot(&self) -> u32 {
        (self.word() & VIEW_MASK) as u32
    }

    /// Whether its text has been made.
    #[inline(always)]
    pub(super) fn is_written(&self) -> bool {
        self.head & WRITTEN != 0
    }

    /// Whether dropping it writes no reference count: it holds no text yet (a written
    /// text's `Rc` may have been cloned out through a view).
    pub(in crate::heap) fn drop_is_local(&self) -> bool {
        !self.is_written()
    }

    /// Its text's storage, once made, still owned by the record.
    #[inline(always)]
    pub(super) fn text(&self) -> Option<ManuallyDrop<Rc<str>>> {
        self.is_written().then(|| {
            let address = (self.word() >> VIEW_BITS) << TEXT_ALIGN_BITS;
            let bytes = std::ptr::slice_from_raw_parts(
                address as *const u8,
                (self.head & !WRITTEN) as usize,
            );
            // SAFETY: `written` kept this storage's `Rc::into_raw`, and the record still owns it.
            ManuallyDrop::new(unsafe { Rc::from_raw(bytes as *const str) })
        })
    }

    /// A string of its text, which it has; for a snapshot.
    pub(in crate::heap) fn written_text(&self) -> JsString {
        JsString::from_shared_text(&self.text().expect("the small string was written out"))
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
    #[inline(always)]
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
    #[inline(always)]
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

impl Drop for SmallParts {
    fn drop(&mut self) {
        if let Some(text) = self.text() {
            drop(ManuallyDrop::into_inner(text));
        }
    }
}
