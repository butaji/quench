//! Small strings: strings of parts (two or three, at most one a Number) in a 12-byte record
//! of their own space, where a string of parts (`JsString::from_parts`) takes a 24-byte string
//! record. Their ids are string ids of the hole the string record space keeps
//! (`records::STRING_RECORD_HOLE`), so a Value names one as it names any string and stays
//! narrow. The text is made on first read and replaces the parts in the record: the run of its
//! ASCII bytes in the Latin-1 arena (`StringArenas`), named by id, the 12 bytes still, so the
//! space is `Relocatable` and a snapshot keeps it as an image. The sweep releases the run when the
//! record dies. A read is answered by a view of that text (`SmallViews`), a copy held until the
//! next collection, which no reference outlives.
use super::records::STRING_RECORD_HOLE;
use super::*;
use crate::vm::wtf16::Part;
use crate::vm::wtf16::Units;
use std::cell::UnsafeCell;
use std::mem::ManuallyDrop;
use std::ptr::NonNull;

mod parts;
mod views;
pub use parts::SmallParts;
pub(super) use views::SmallViews;

/// The small string records, by local id (a string id less `STRING_RECORD_HOLE`).
pub(super) type SmallStringSpace = records::RecordSpace<SmallParts, STRING_RECORD_HOLE>;

/// A string's existing flat units (`Heap::flat_text`): borrowed from its record, or a small
/// string's text, borrowed from its run in the Latin-1 arena.
pub enum FlatText<'a> {
    Record(Units<'a>),
    /// A small string's text: ASCII, borrowed from its run in the Latin-1 arena.
    Small(&'a [u8]),
}

impl FlatText<'_> {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn units(&self) -> Units<'_> {
        match self {
            Self::Record(units) => *units,
            Self::Small(bytes) => Units::Ascii(bytes),
        }
    }
}

/// A string id is small when its bits under this mask are `SMALL_STRING_ID_BASE`: native
/// readers, which read string records in place, leave at their miss for one.
pub use crate::staged::layout_offsets::{SMALL_STRING_ID_BASE, SMALL_STRING_ID_MASK};

/// The local id of the string `record_id` when it is small.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) const fn small_string_local(record_id: u32) -> Option<u32> {
    if record_id as usize & !(STRING_RECORD_HOLE - 1) == STRING_RECORD_HOLE {
        Some(record_id - STRING_RECORD_HOLE as u32)
    } else {
        None
    }
}

/// Whether the string `record_id` is small: a string id no string record has.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub const fn is_small_string(record_id: u32) -> bool {
    small_string_local(record_id).is_some()
}

/// The string Value of the small string `local`.
#[inline]
pub(super) fn small_string_value(local: RecordId) -> Value {
    Value::direct_string(local + STRING_RECORD_HOLE as u32)
}

/// Views made since the last collection past which the next safepoint collects, which drops
/// them: about 2 MiB of views at most.
const VIEW_COLLECTION_LIMIT: u32 = 1 << 16;
/// Templates: pairs of strings that a Number joins (`SHAPE_WIDE_MIDDLE`), so `"a" + x + "b"`
/// with any Number `x` takes a 12-byte small string. Each pair is interned once; its strings
/// are rooted for the heap's life, which the bounds on the count and on each part's length
/// (`Vm::string_of_parts`) keep to a few hundred kilobytes at most.
#[derive(Default)]
pub(crate) struct SmallTemplates {
    pairs: Vec<(u32, u32)>,
    index: rustc_hash::FxHashMap<(u32, u32), u32>,
}

/// Templates a heap interns; a pair past them takes a string-of-parts record.
const TEMPLATE_CAPACITY: usize = 4096;

impl Heap {
    /// The template of the strings `prefix` and `suffix` around a Number, interned now if it
    /// is new; `None` once the table is full.
    #[inline]
    pub(crate) fn small_template(&mut self, prefix: u32, suffix: u32) -> Option<u32> {
        if let Some(&template) = self.small_templates.index.get(&(prefix, suffix)) {
            return Some(template);
        }
        if self.small_templates.pairs.len() >= TEMPLATE_CAPACITY {
            return None;
        }
        // The pair's strings live as long as the table names them.
        self.roots.insert(Value::direct_string(prefix));
        self.roots.insert(Value::direct_string(suffix));
        let template = self.small_templates.pairs.len() as u32;
        self.small_templates.pairs.push((prefix, suffix));
        self.small_templates
            .index
            .insert((prefix, suffix), template);
        Some(template)
    }

    /// Bytes the small strings' records and views take, past their texts' own storage.
    pub(super) fn small_string_bytes(&self) -> usize {
        self.small_strings.allocated_bytes() + self.small_views.get().allocated_bytes()
    }

    /// A small string of `parts`; `None` when the space is full.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn alloc_small_string(&mut self, parts: SmallParts) -> Option<Value> {
        let local = self.small_strings.try_insert(parts).ok()?;
        self.allocated += 1;
        Some(small_string_value(local))
    }

    /// The text of the small string `local`, made first if it has none.
    ///
    /// # Safety
    /// `local` names a live small string, retained by a reachable Value.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) unsafe fn small_string_text(&self, local: RecordId) -> &JsString {
        // SAFETY: the caller's contract.
        let record = unsafe { self.small_strings.get_live(local) };
        if record.is_written()
            && let Some(view) = self.small_views.get().get(record.view_slot(), local)
        {
            return view;
        }
        // SAFETY: as above.
        unsafe { self.view_small_string(local) }
    }

    /// Writes out the small string `local` if it is parts: its text replaces them.
    ///
    /// # Safety
    /// As `small_string_text`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    unsafe fn write_out_small_string(&self, local: RecordId) -> &SmallParts {
        // SAFETY: the caller's contract.
        let record = unsafe { self.small_strings.get_live(local) };
        if !record.is_written() {
            // SAFETY: as above.
            unsafe { self.replace_parts_with_text(local) };
        }
        // SAFETY: as above.
        unsafe { self.small_strings.get_live(local) }
    }

    #[cold]
    #[inline(never)]
    unsafe fn replace_parts_with_text(&self, local: RecordId) {
        // SAFETY: the caller's contract.
        let text = self.small_parts_text(unsafe { self.small_strings.get_live(local) });
        let stored = self.string_arenas.store(text.units());
        let written = ManuallyDrop::new(SmallParts::written(stored));
        let base = self
            .small_strings
            .base_ptr()
            .expect("a live record has a space")
            .cast_mut();
        // SAFETY: the record is live; its parts own nothing (`SmallParts` has no drop glue), so
        // overwriting drops nothing, and no reference to it is held across this (callers read
        // it again after). The collector does not run now. Its text is a run, not an edge, so an
        // old record needs no barrier; the parts it no longer names are not traced from now on.
        unsafe {
            std::ptr::copy_nonoverlapping(
                &*written as *const SmallParts,
                base.add(local as usize),
                1,
            )
        };
    }

    /// The ASCII text a written small string names in the Latin-1 arena.
    fn written_bytes(&self, record: &SmallParts) -> &[u8] {
        match record.text().map(|text| self.string_arenas.text(text)) {
            Some(Units::Ascii(bytes)) => bytes,
            _ => unreachable!("a small string is written out before its text is read"),
        }
    }

    /// Writes out the small string `local` if it is parts, and makes a view of its text.
    #[cold]
    #[inline(never)]
    unsafe fn view_small_string(&self, local: RecordId) -> &JsString {
        // SAFETY: the caller's contract.
        let record = unsafe { self.write_out_small_string(local) };
        let bytes = self.written_bytes(record);
        let view = JsString::from_ascii_bytes(bytes);
        let charge = size_of::<(u32, Option<JsString>)>() + bytes.len();
        crate::vm::wtf16::charge_materialized_beside(charge);
        let slot = self.small_views.push_shared(local, view);
        if slot + 1 >= VIEW_COLLECTION_LIMIT {
            // A collection drops the views; a loop reading many strings once would keep them all.
            self.request_collection();
        }
        let base = self
            .small_strings
            .base_ptr()
            .expect("a live record has a space")
            .cast_mut();
        // SAFETY: as above; the view slot of a written record is only a hint, read by copy.
        let record = unsafe { &mut *base.add(local as usize) };
        record.set_view_slot(slot);
        self.small_views
            .get()
            .get(slot, local)
            .expect("the view just made")
    }

    /// `string(value)?.existing_flat()?.ascii_len()` with no view made of a small string.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn existing_ascii_len(&self, value: Value) -> Option<usize> {
        let record_id = value.direct_string_index()?;
        if let Some(local) = small_string_local(record_id) {
            // SAFETY: string Values come only from allocation and stay live while reachable.
            return Some(unsafe { self.write_out_small_string(local) }.text_bytes());
        }
        // SAFETY: string Values keep their live record until collection.
        if unsafe { self.string_records.get_live(record_id) }.is_rope_or_pieces() {
            return None;
        }
        // SAFETY: as above.
        match unsafe { self.record_units(record_id) } {
            Units::Ascii(bytes) => Some(bytes.len()),
            Units::Latin1(_) | Units::Wide(_) => None,
        }
    }

    /// Flat units of `value` when not held as an unflattened heap rope (`flat_text` otherwise).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn existing_flat_text(&self, value: Value) -> Option<FlatText<'_>> {
        let id = value.direct_string_index()?;
        // SAFETY: string Values keep their live record until collection.
        if small_string_local(id).is_none() && unsafe { self.string_records.get_live(id) }.is_rope_or_pieces() {
            return None;
        }
        // SAFETY: as above.
        Some(unsafe { self.flat_text_by_id(id) })
    }

    /// The existing flat units of the string `value`, as `string(value)?.existing_flat()?.view()`
    /// reads them, but with no view made of a small string: what a reader that only copies or
    /// measures the units takes.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn flat_text(&self, value: Value) -> Option<FlatText<'_>> {
        let id = value.direct_string_index()?;
        // SAFETY: the value keeps its record live.
        Some(unsafe { self.flat_text_by_id(id) })
    }

    /// # Safety
    /// The id must belong to a live string.
    #[inline]
    unsafe fn flat_text_by_id(&self, id: u32) -> FlatText<'_> {
        if let Some(local) = small_string_local(id) {
            // SAFETY: the caller holds the small string live.
            let record = unsafe { self.write_out_small_string(local) };
            return FlatText::Small(self.written_bytes(record));
        }
        // SAFETY: the caller holds the string live.
        FlatText::Record(unsafe { self.record_units(id) })
    }

    /// Establish both string identities before requesting either text. Equal
    /// identities decide even a pair of deferred strings without writing them out.
    #[inline]
    fn compare_strings<R>(
        &self,
        left: Value,
        right: Value,
        identical: R,
        compare: impl FnOnce(Units<'_>, Units<'_>) -> R,
    ) -> Option<R> {
        let (a, b) = (left.direct_string_index()?, right.direct_string_index()?);
        if a == b {
            return Some(identical);
        }
        // SAFETY: both values name live strings. Neither read calls guest code
        // or collects, and each view retains its storage through the comparison.
        let (a, b) = unsafe { (self.flat_text_by_id(a), self.flat_text_by_id(b)) };
        Some(compare(a.units(), b.units()))
    }

    pub(crate) fn strings_equal(&self, left: Value, right: Value) -> Option<bool> {
        let (a, b) = (left.direct_string_index()?, right.direct_string_index()?);
        if let Some(equal) = self.ids_equal(a, b) {
            return Some(equal);
        }
        // SAFETY: as `compare_strings`.
        let (a, b) = unsafe { (self.flat_text_by_id(a), self.flat_text_by_id(b)) };
        Some(a.units() == b.units())
    }

    /// The equality of two strings where their ids or their records' heads decide it (`record_heads_equal`),
    /// reading no text that would have to be written out; `None` for a pair that is not two strings or that
    /// only the units decide.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn string_heads_equal(&self, left: Value, right: Value) -> Option<bool> {
        self.ids_equal(left.direct_string_index()?, right.direct_string_index()?)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn ids_equal(&self, a: u32, b: u32) -> Option<bool> {
        if a == b {
            return Some(true);
        }
        self.record_heads_equal(a, b)
    }

    /// The equality of two distinct string records their heads decide: unequal lengths (a rope's
    /// counts too), else two flat ASCII runs compared in place. `None` for a small string, a string
    /// of parts (no count until written out), or any other pair, which the units decide.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn record_heads_equal(&self, a: u32, b: u32) -> Option<bool> {
        use crate::staged::string_layout::{KIND_ASCII, KIND_PARTS};
        if small_string_local(a).is_some() || small_string_local(b).is_some() {
            return None;
        }
        // SAFETY: both ids name live string records (`strings_equal`'s values keep them).
        let (a, b) = unsafe { (self.string_records.get_live(a).text(), self.string_records.get_live(b).text()) };
        if a.kind == KIND_PARTS || b.kind == KIND_PARTS {
            return None;
        }
        if a.len != b.len {
            return Some(false);
        }
        if a.kind != KIND_ASCII || b.kind != KIND_ASCII {
            return None;
        }
        Some(short_bytes_equal(
            self.string_arenas.ascii_run(a),
            self.string_arenas.ascii_run(b),
        ))
    }

    pub(crate) fn string_order(&self, left: Value, right: Value) -> Option<std::cmp::Ordering> {
        self.compare_strings(left, right, std::cmp::Ordering::Equal, |a, b| a.cmp(&b))
    }

    /// The text of the parts of `record`, each part written out first.
    fn small_parts_text(&self, record: &SmallParts) -> JsString {
        let mut number = crate::number_to_string::Short::new();
        let pieces = record.each(&self.small_templates).map(|part| match part {
            None => &[][..],
            // SAFETY: a part is a string its small string keeps alive.
            Some(Part::Text(id)) => match unsafe { self.record_units(id) } {
                Units::Ascii(bytes) => bytes,
                Units::Latin1(_) | Units::Wide(_) => {
                    unreachable!("a part is ASCII (`Vm::string_of_parts`)")
                }
            },
            Some(Part::Number(value)) => {
                crate::number_to_string::write(value, &mut number);
                b""
            }
        });
        let length = pieces.iter().map(|piece| piece.len()).sum::<usize>() + number.len();
        let at = record
            .each(&self.small_templates)
            .iter()
            .position(|part| matches!(part, Some(Part::Number(_))));
        JsString::from_ascii_parts(
            length,
            pieces.iter().enumerate().map(|(position, piece)| {
                if Some(position) == at {
                    number.as_slice()
                } else {
                    piece
                }
            }),
        )
    }
}

/// Two byte runs of one length, equal: a short run unit by unit in line (most compared strings are a
/// character or a key), a longer one by the library's compare.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn short_bytes_equal(left: &[u8], right: &[u8]) -> bool {
    const SHORT: usize = 8;
    if left.len() != right.len() {
        return false;
    }
    if left.len() > SHORT {
        return left == right;
    }
    let mut differ = 0u8;
    for (x, y) in left.iter().zip(right) {
        differ |= x ^ y;
    }
    differ == 0
}
