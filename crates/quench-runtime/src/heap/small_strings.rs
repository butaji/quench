//! Small strings: strings of parts (two or three, at most one a Number) in a 12-byte record
//! of their own space, where a string of parts (`JsString::from_parts`) takes a 24-byte string
//! record. Their ids are string ids of the hole the string record space keeps
//! (`records::STRING_RECORD_HOLE`), so a Value names one as it names any string and stays
//! narrow. The text is made on first read and replaces the parts in the record: the run of its
//! ASCII bytes in the Latin-1 arena (`StringArenas`), named by id, the 12 bytes still, so the
//! space is `Relocatable` and a snapshot keeps it as an image. The sweep releases the run when the
//! record dies. A read is answered by a view of that text (`SmallViews`), a copy held until the
//! next collection, which no reference outlives.
use super::records::{ParallelRecordMarks, STRING_RECORD_HOLE};
use super::string_record::StringRecord;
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
    #[inline(always)]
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
#[inline(always)]
pub(crate) const fn small_string_local(record_id: u32) -> Option<u32> {
    if record_id as usize & !(STRING_RECORD_HOLE - 1) == STRING_RECORD_HOLE {
        Some(record_id - STRING_RECORD_HOLE as u32)
    } else {
        None
    }
}

/// Whether the string `record_id` is small: a string id no string record has.
#[inline(always)]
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
/// Marks the string part `part` of a small string where the trace finds it, as `trace_parts`
/// does; any other part goes to `work`.
#[inline(always)]
fn mark_part(mark_flat: impl FnOnce(RecordId) -> bool, part: u32, work: &mut Vec<Value>) {
    if !mark_flat(part) {
        work.push(Value::direct_string(part));
    }
}

/// The parts the just-marked small string `local` holds, marked or pushed onto `work`.
pub(super) fn trace_small(
    small: &SmallStringSpace,
    records: &mut records::StringRecordSpace,
    local: RecordId,
    work: &mut Vec<Value>,
) {
    // SAFETY: the caller just marked the record, so it is occupied.
    let parts = unsafe { small.get_live(local) };
    parts.for_each_text(|part| mark_part(|id| string_parts::mark_flat(records, id), part, work));
}

/// `trace_small` through a parallel view.
pub(super) fn trace_small_if_new(
    small: &ParallelRecordMarks<'_, SmallParts>,
    records: &ParallelRecordMarks<'_, StringRecord>,
    local: RecordId,
    work: &mut Vec<Value>,
) {
    // SAFETY: the caller's view just marked the occupied record.
    let parts = unsafe { small.get(local) };
    parts.for_each_text(|part| {
        mark_part(|id| string_parts::mark_flat_if_new(records, id), part, work)
    });
}

/// Marks the small string `local` that an object property holds where the trace finds it,
/// and traces its parts as its visit would (`string_parts::mark_leaf_string_if_new`).
#[inline(always)]
pub(super) fn mark_leaf_small_if_new(
    small: &ParallelRecordMarks<'_, SmallParts>,
    records: &ParallelRecordMarks<'_, StringRecord>,
    local: RecordId,
    work: &mut Vec<Value>,
) -> bool {
    if small.mark_if_new(local) {
        trace_small_if_new(small, records, local, work);
    }
    true
}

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
    #[inline(always)]
    pub(crate) fn alloc_small_string(&mut self, parts: SmallParts) -> Option<Value> {
        let local = self.small_strings.try_insert(parts).ok()?;
        self.allocated += 1;
        Some(small_string_value(local))
    }

    /// The text of the small string `local`, made first if it has none.
    ///
    /// # Safety
    /// `local` names a live small string, retained by a reachable Value.
    #[inline(always)]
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
    #[inline(always)]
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
    #[inline(always)]
    pub(crate) fn existing_ascii_len(&self, value: Value) -> Option<usize> {
        let record_id = value.direct_string_index()?;
        if let Some(local) = small_string_local(record_id) {
            // SAFETY: string Values come only from allocation and stay live while reachable.
            return Some(unsafe { self.write_out_small_string(local) }.text_bytes());
        }
        // SAFETY: as above.
        match unsafe { self.record_units(record_id) } {
            Units::Ascii(bytes) => Some(bytes.len()),
            Units::Latin1(_) | Units::Wide(_) => None,
        }
    }

    /// The existing flat units of the string `value`, as `string(value)?.existing_flat()?.view()`
    /// reads them, but with no view made of a small string: what a reader that only copies or
    /// measures the units takes.
    #[inline(always)]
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
        self.compare_strings(left, right, true, |a, b| a == b)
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
