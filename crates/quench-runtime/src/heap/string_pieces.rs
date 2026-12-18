//! Strings of pieces: a string whose text is a sequence of ranges of flat strings. A piece is a
//! (record, start, length) range of a flat record's units, and the pieces of a string are kept in
//! the side table (`string_parts`) beside its parts, held by its record's slot. A replace of a long
//! flat string keeps the subject's text where it is: its gaps are ranges of the subject and its
//! replacements are ranges of one shared record, so no unit is copied (`alloc_replaced_pieces`).
//!
//! A read of a pieces string never writes it back. Its length is its record's; a unit is found by
//! search over the pieces' offsets (`pieces_unit_at`); a string made from its units is copied out
//! (`pieces_string`); and a reader that needs the units in one run gets a copy of them kept in
//! `PiecesFlat` until the next collection (`pieces_units`).
use super::slab::Slab;
use super::string_parts::Held;
use super::string_record::StringRecord;
use super::*;
use crate::staged::string_layout::StringText;
use crate::staged::string_replace::{self, Piece as Span};
use crate::vm::wtf16::{JsString, MAX_STRING_UNITS, Units, charge_materialized_units};
use std::cell::RefCell;
use std::convert::Infallible;
use std::ops::Range;

/// The fewest units a pieces string is made of: a shorter replace result is copied flat, as before.
pub(crate) const PIECES_MIN_UNITS: usize = 4096;

/// A range of a flat record's units, and where it begins in the string.
#[derive(Clone, Copy)]
pub(crate) struct Piece {
    /// The flat record (or view) whose units the piece reads.
    record: u32,
    /// The piece's first unit in that record.
    start: u32,
    /// The piece's length in units, never zero.
    len: u32,
    /// The units of the string before the piece: the offset of the piece's first unit.
    offset: u32,
}

/// The pieces of a string in order, each one's offset the units before it. Adjacent ranges of one
/// record are a single piece.
#[derive(Default)]
pub(crate) struct Pieces(Vec<Piece>);

impl Pieces {
    /// The string's length in units: the end of its last piece.
    pub(crate) fn len(&self) -> usize {
        self.0.last().map_or(0, |last| (last.offset + last.len) as usize)
    }

    /// Appends the `len` units of `record` from `start`, joined to the last piece when they
    /// continue it. Empty ranges are no piece.
    pub(crate) fn push(&mut self, record: u32, start: u32, len: u32) {
        if len == 0 {
            return;
        }
        if let Some(last) = self.0.last_mut()
            && last.record == record
            && last.start + last.len == start
        {
            last.len += len;
            return;
        }
        let offset = self.len() as u32;
        self.0.push(Piece { record, start, len, offset });
    }

    /// Appends the units of `range` of the string `source`, as the pieces that cover them.
    fn push_range_of(&mut self, source: &Pieces, range: Range<usize>) {
        let first = source
            .0
            .partition_point(|piece| piece.offset as usize <= range.start)
            .saturating_sub(1);
        for piece in &source.0[first..] {
            let offset = piece.offset as usize;
            let from = offset.max(range.start);
            let end = (offset + piece.len as usize).min(range.end);
            if from >= end {
                break;
            }
            self.push(piece.record, piece.start + (from - offset) as u32, (end - from) as u32);
        }
    }

    /// The record and the unit within it that string unit `index` is; `None` past the end.
    fn locate(&self, index: usize) -> Option<(u32, usize)> {
        if index >= self.len() {
            return None;
        }
        let at = self
            .0
            .partition_point(|piece| piece.offset as usize <= index)
            .saturating_sub(1);
        let piece = self.0[at];
        Some((piece.record, piece.start as usize + index - piece.offset as usize))
    }

    /// The pieces, in order.
    pub(crate) fn each(&self) -> impl Iterator<Item = &Piece> + '_ {
        self.0.iter()
    }

    /// The records the pieces read: what a collector traces.
    pub(crate) fn records(&self) -> impl Iterator<Item = u32> + '_ {
        self.0.iter().map(|piece| piece.record)
    }
}

/// The table entry of a pieces string: `pieces` in the slot its record names.
fn pieces_in(table: &Slab<Held>, slot: u32) -> &Pieces {
    match table.get(slot) {
        Some(Held::Pieces(pieces)) => pieces,
        _ => unreachable!("a pieces record holds its pieces in the table"),
    }
}

/// The flat copies `Heap::pieces_units` made, by record id, each a run of the string arenas. A
/// copy lives until the next collection, which releases them (`release_pieces_flat`).
#[derive(Default)]
pub(crate) struct PiecesFlat(RefCell<Vec<(u32, StringText)>>);

impl Piece {
    /// The units of this piece, a range of its record's units.
    fn units(self, heap: &Heap) -> Units<'_> {
        // SAFETY: a pieces record traces each piece's record (`for_each_held`), so every piece
        // record is live while the pieces string is.
        let units = unsafe { heap.record_units(self.record) };
        units
            .get_range(self.start as usize..(self.start + self.len) as usize)
            .expect("a piece lies within its record")
    }
}

/// The length of a replace's result when it is a pieces string: at least `PIECES_MIN_UNITS`, and
/// within the string length limit. `None` otherwise.
fn pieces_length(subject_len: usize, template_len: usize, ranges: &[Range<usize>]) -> Option<usize> {
    let removed: usize = ranges.iter().map(Range::len).sum();
    let length = (subject_len - removed).checked_add(ranges.len().checked_mul(template_len)?)?;
    (PIECES_MIN_UNITS..=MAX_STRING_UNITS).contains(&length).then_some(length)
}

/// The pieces of replacing each of `ranges` in the flat or pieces record `subject` (`subject_id`)
/// by the `template_len` units of the record `template`: a gap of the subject is its ranges, a
/// match the template's whole record.
fn replaced_pieces(
    heap: &Heap,
    (subject_id, subject): (u32, StringRecord),
    (template, template_len): (Option<u32>, usize),
    ranges: &[Range<usize>],
) -> Pieces {
    let table = heap.string_parts.borrow();
    let source = subject.held_slot().map(|slot| pieces_in(&table, slot));
    let mut pieces = Pieces::default();
    let Ok(()) = string_replace::walk_matches::<_, Infallible>(
        subject.len(),
        ranges.iter().cloned(),
        Range::clone,
        |span| {
            match span {
                Span::Gap(gap) => match source {
                    Some(source) => pieces.push_range_of(source, gap),
                    None => pieces.push(subject_id, gap.start as u32, gap.len() as u32),
                },
                Span::Match(_) => {
                    if let Some(template) = template {
                        pieces.push(template, 0, template_len as u32);
                    }
                }
            }
            Ok(())
        },
    );
    pieces
}

impl Heap {
    /// Allocates the record of the pieces string `pieces`, ASCII when `ascii` says so.
    fn alloc_pieces_string(&mut self, pieces: Pieces, ascii: bool) -> Value {
        let len = pieces.len() as u32;
        let slot = self
            .string_parts
            .get_mut()
            .insert(Held::Pieces(pieces))
            .expect("string pieces slab exhausted");
        self.insert_string_record(StringRecord::pieces(len, slot, ascii))
    }

    /// The string that replacing each of `ranges` in `subject` with `template` makes, as a pieces
    /// string, when `subject` is a flat or pieces record and the result is long enough to be one
    /// (`pieces_length`). `None` otherwise: the caller copies the result flat.
    pub(crate) fn alloc_replaced_pieces(
        &mut self,
        subject: Value,
        template: &JsString,
        ranges: &[Range<usize>],
    ) -> Option<Value> {
        let subject_id = subject.direct_string_index()?;
        if super::small_strings::small_string_local(subject_id).is_some() {
            return None;
        }
        // SAFETY: a string Value keeps its record live while it is reachable.
        let record = *unsafe { self.string_records.get_live(subject_id) };
        if !(record.is_flat() || record.is_pieces()) {
            return None;
        }
        let template_units = template.units();
        let length = pieces_length(record.len(), template_units.len(), ranges)?;
        let ascii = record.ascii() && matches!(template_units, Units::Ascii(_));
        let template_record = match template_units.len() {
            0 => None,
            _ => Some(
                self.alloc_string(template.unkept_flat())
                    .direct_string_index()?,
            ),
        };
        let pieces = replaced_pieces(
            self,
            (subject_id, record),
            (template_record, template_units.len()),
            ranges,
        );
        debug_assert_eq!(pieces.len(), length);
        Some(self.alloc_pieces_string(pieces, ascii))
    }

    /// The units of the pieces string `record_id` in one run, from a copy `PiecesFlat` keeps until
    /// the next collection. The record keeps its pieces.
    ///
    /// # Safety
    /// `record_id` names a live pieces string, retained by a reachable Value.
    pub(super) unsafe fn pieces_units(&self, record_id: u32) -> Units<'_> {
        let mut copies = self.pieces_flat.0.borrow_mut();
        let text = match copies.iter().find(|(id, _)| *id == record_id) {
            Some((_, text)) => *text,
            None => {
                // SAFETY: the caller's contract.
                let flat = unsafe { self.pieces_string(record_id) };
                let text = self.string_arenas.store(flat.units());
                let ascii = matches!(flat.units(), Units::Ascii(_));
                charge_materialized_units(StringRecord::flat(text, ascii).payload_bytes());
                copies.push((record_id, text));
                text
            }
        };
        drop(copies);
        self.string_arenas.text(text)
    }

    /// Returns the flat copies `pieces_units` made to the string arenas. A collection calls it
    /// before a sweep can free a pieces record whose id a later string takes.
    pub(crate) fn release_pieces_flat(&self) {
        for (_, text) in std::mem::take(&mut *self.pieces_flat.0.borrow_mut()) {
            self.string_arenas.release(text);
        }
    }

    /// The text of the pieces string `record_id`, copied out of its pieces' records into a new
    /// string. The record is left as it is.
    ///
    /// # Safety
    /// `record_id` names a live pieces string, retained by a reachable Value.
    pub(super) unsafe fn pieces_string(&self, record_id: u32) -> JsString {
        // SAFETY: the caller's contract.
        let record = *unsafe { self.string_records.get_live(record_id) };
        let table = self.string_parts.borrow();
        let pieces = pieces_in(&table, record.held_slot().expect("the caller found pieces"));
        if record.ascii() {
            ascii_text(self, pieces)
        } else if pieces.each().any(|piece| matches!(piece.units(self), Units::Wide(_))) {
            wide_text(self, pieces)
        } else {
            latin1_text(self, pieces)
        }
    }

    /// The unit at `index` of the pieces string `record_id`, found among its pieces; `None` past
    /// its end.
    ///
    /// # Safety
    /// As `pieces_string`.
    pub(super) unsafe fn pieces_unit_at(&self, record_id: u32, index: usize) -> Option<u16> {
        // SAFETY: the caller's contract.
        let record = *unsafe { self.string_records.get_live(record_id) };
        let located = {
            let table = self.string_parts.borrow();
            pieces_in(&table, record.held_slot().expect("the caller found pieces")).locate(index)
        };
        let (piece_record, unit) = located?;
        // SAFETY: a piece record is live while its pieces string is.
        unsafe { self.record_units(piece_record) }.get(unit)
    }
}

/// The text of ASCII `pieces`, every piece ASCII.
fn ascii_text(heap: &Heap, pieces: &Pieces) -> JsString {
    JsString::from_ascii_parts(
        pieces.len(),
        pieces.each().map(|piece| match piece.units(heap) {
            Units::Ascii(bytes) => bytes,
            Units::Latin1(_) | Units::Wide(_) => {
                unreachable!("an ASCII pieces string holds ASCII pieces")
            }
        }),
    )
}

/// The text of narrow `pieces`, one byte a unit, with at least one non-ASCII unit.
fn latin1_text(heap: &Heap, pieces: &Pieces) -> JsString {
    JsString::from_latin1_filled(pieces.len(), |output| {
        let mut written = 0;
        for piece in pieces.each() {
            let (Units::Ascii(bytes) | Units::Latin1(bytes)) = piece.units(heap) else {
                unreachable!("a narrow pieces string holds narrow pieces")
            };
            output[written..written + bytes.len()].write_copy_of_slice(bytes);
            written += bytes.len();
        }
    })
}

/// The text of `pieces` as wide units, stored narrow when every unit is Latin-1 (`from_unit_run`).
fn wide_text(heap: &Heap, pieces: &Pieces) -> JsString {
    let mut units = Vec::with_capacity(pieces.len());
    for piece in pieces.each() {
        match piece.units(heap) {
            Units::Ascii(bytes) | Units::Latin1(bytes) => {
                units.extend(bytes.iter().map(|&unit| u16::from(unit)));
            }
            Units::Wide(wide) => units.extend_from_slice(wide),
        }
    }
    JsString::from_unit_run(Units::Wide(&units))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_join_contiguous_ranges_and_locate_units() {
        let mut source = Pieces::default();
        source.push(4, 0, 10);
        source.push(4, 10, 5);
        source.push(7, 3, 2);
        assert_eq!(source.0.len(), 2, "contiguous ranges of one record are one piece");
        assert_eq!(source.len(), 17);
        assert_eq!(source.locate(0), Some((4, 0)));
        assert_eq!(source.locate(14), Some((4, 14)));
        assert_eq!(source.locate(15), Some((7, 3)));
        assert_eq!(source.locate(16), Some((7, 4)));
        assert_eq!(source.locate(17), None);

        let mut cut = Pieces::default();
        cut.push_range_of(&source, 12..16);
        assert_eq!(cut.len(), 4);
        assert_eq!(cut.locate(0), Some((4, 12)));
        assert_eq!(cut.locate(2), Some((7, 3)));
        assert_eq!(cut.locate(3), Some((7, 4)));
    }
}
