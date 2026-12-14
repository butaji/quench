//! Strings of parts (`JsString::from_parts`) and ropes: traced while they hold records of their
//! own, and written out or flattened to flat text on first read. The parts of a string of parts
//! are kept in `StringParts`, keyed by its record id, so the record itself stays 24 bytes. The
//! texts they make are copied into the string arenas (`string_arena`), and the record takes them
//! in place.
use super::records::{ParallelRecordMarks, StringRecordSpace};
use super::string_record::StringRecord;
use super::*;
use crate::vm::wtf16::{Part, Parts, Units};
use std::collections::HashMap;

/// The parts of the strings of parts, by record id. A record of kind `KIND_PARTS` has its parts
/// here until its first read writes them out; the sweep forgets a dead one's.
#[derive(Default)]
pub(crate) struct StringParts {
    held: HashMap<u32, Parts>,
}

impl StringParts {
    /// The parts of the string `record_id`, if it has not been written out.
    pub(crate) fn get(&self, record_id: u32) -> Option<Parts> {
        self.held.get(&record_id).copied()
    }

    /// Holds `parts` for the new string of parts `record_id`.
    pub(crate) fn insert(&mut self, record_id: u32, parts: Parts) {
        self.held.insert(record_id, parts);
    }

    /// Forgets the parts of `record_id`, which a write-out or a sweep ends.
    pub(crate) fn forget(&mut self, record_id: u32) {
        self.held.remove(&record_id);
    }

    /// Forgets every string's parts (a restore replaces the records they index).
    pub(crate) fn clear(&mut self) {
        self.held.clear();
    }
}

/// The record ids a record holds: its parts' text ids, or a rope's halves.
#[inline(always)]
pub(super) fn for_each_held(
    parts: &StringParts,
    record_id: u32,
    record: &StringRecord,
    each: impl FnMut(u32),
) {
    if record.is_parts() {
        if let Some(held) = parts.get(record_id) {
            held.for_each_text(each);
        }
    } else if let Some((left, right)) = record.rope_halves() {
        let mut each = each;
        each(left);
        each(right);
    }
}

/// The strings the just-marked string `record_id` is made of, pushed onto `work`.
pub(super) fn trace_parts(
    records: &mut StringRecordSpace,
    parts: &StringParts,
    record_id: RecordId,
    work: &mut Vec<Value>,
) {
    // SAFETY: the caller just marked the record, so it is occupied.
    let record = *unsafe { records.get_live(record_id) };
    for_each_held(parts, record_id, &record, |part| {
        if !mark_leaf_part(|id| mark_flat(records, id), part) {
            work.push(Value::direct_string(part))
        }
    });
}

/// `trace_parts` through a parallel view.
pub(super) fn trace_parts_if_new(
    records: &ParallelRecordMarks<'_, StringRecord>,
    parts: &StringParts,
    record_id: RecordId,
    work: &mut Vec<Value>,
) {
    // SAFETY: the caller's view just marked the occupied record.
    let record = *unsafe { records.get(record_id) };
    for_each_held(parts, record_id, &record, |part| {
        if !mark_leaf_part(|id| mark_flat_if_new(records, id), part) {
            work.push(Value::direct_string(part))
        }
    });
}

/// Marks the string `record_id` that an object property holds where the trace finds it
/// (`Heap::object_children_marking`), and traces its held records as its visit would: a flat
/// part is marked in place and any other goes to `work`, so the string itself never enters it.
/// A small string is marked in its own space (`small_strings::mark_leaf_small_if_new`). Out of
/// line, so the property loop that calls it stays small.
#[inline(never)]
pub(super) fn mark_leaf_string_if_new(
    records: &ParallelRecordMarks<'_, StringRecord>,
    parts: &StringParts,
    small: &ParallelRecordMarks<'_, super::SmallParts>,
    record_id: RecordId,
    work: &mut Vec<Value>,
) -> bool {
    if let Some(local) = super::small_strings::small_string_local(record_id) {
        return super::small_strings::mark_leaf_small_if_new(small, records, local, work);
    }
    if records.mark_if_new(record_id) {
        trace_parts_if_new(records, parts, record_id, work);
    }
    true
}

/// Marks a flat part where the trace finds it, as an array's flat string elements are
/// (`Heap::mark_leaf`): a flat string holds no edges, so pushing it would only pop a value
/// already marked or one whose mark is the whole visit (V8-v7 Splay: three parts per leaf
/// string, about two fifths of a full collection's pops). Profiling builds push every part,
/// so each visit is counted.
#[inline(always)]
fn mark_leaf_part(mark_flat: impl FnOnce(RecordId) -> bool, part: u32) -> bool {
    mark_flat(part)
}

/// Marks the string `record_id` of an array element if it is flat, which a leaf visit would
/// skip; answers whether it did. A small string (`super::small_strings`) is left to its visit.
pub(super) fn mark_flat(records: &mut StringRecordSpace, record_id: RecordId) -> bool {
    if super::is_small_string(record_id) {
        return false;
    }
    // SAFETY: an array holds live strings.
    let flat = unsafe { records.get_live(record_id) }.is_flat();
    if flat {
        records.mark(record_id);
    }
    flat
}

/// `mark_flat` through a parallel view.
pub(super) fn mark_flat_if_new(
    records: &ParallelRecordMarks<'_, StringRecord>,
    record_id: RecordId,
) -> bool {
    if super::is_small_string(record_id) {
        return false;
    }
    // SAFETY: an array holds live strings.
    let flat = unsafe { records.get(record_id) }.is_flat();
    if flat {
        records.mark_if_new(record_id);
    }
    flat
}

impl Heap {
    /// The flat units of the string `record_id` names, written out or flattened first if it
    /// holds parts or a rope. A small string answers its own text (`small_string_text`).
    ///
    /// # Safety
    /// `record_id` names a live string, retained by a reachable Value.
    #[inline(always)]
    pub(crate) unsafe fn record_units(&self, record_id: u32) -> Units<'_> {
        if let Some(local) = super::small_strings::small_string_local(record_id) {
            // SAFETY: the caller's contract.
            return unsafe { self.small_string_text(local) }.units();
        }
        // SAFETY: the caller's contract.
        let record = *unsafe { self.string_records.get_live(record_id) };
        if record.is_parts() {
            // SAFETY: as above.
            unsafe { self.write_out_string(record_id) };
        } else if record.is_rope() {
            // SAFETY: as above.
            unsafe { self.flatten_rope(record_id) };
        }
        // SAFETY: as above; the record holds flat text now.
        let text = unsafe { self.string_records.get_live(record_id) }.text();
        self.string_arenas.text(text)
    }

    /// `alloc_string` of the string of `parts` (`Vm::parts_string`): its record, which holds
    /// the parts until a read writes them out.
    #[inline(always)]
    pub(crate) fn alloc_parts_string(&mut self, parts: Parts) -> Value {
        self.allocated += 1;
        match self.string_records.try_insert(StringRecord::parts()) {
            Ok(record_id) => {
                self.string_parts.get_mut().insert(record_id, parts);
                Value::direct_string(record_id)
            }
            Err(_) => panic!("string record space exhausted"),
        }
    }

    /// The text of `parts`, each part written out first.
    fn parts_text(&self, parts: &Parts) -> JsString {
        let mut numbers = smallvec::SmallVec::<[crate::number_to_string::Short; 1]>::new();
        let mut length = 0;
        for part in parts.each() {
            length += match part {
                // SAFETY: a part is a string the parts string keeps alive.
                Part::Text(part_id) => unsafe { self.record_units(part_id) }.len(),
                Part::Number(number) => {
                    let mut text = crate::number_to_string::Short::new();
                    crate::number_to_string::write(number, &mut text);
                    numbers.push(text);
                    numbers.last().map_or(0, |text| text.len())
                }
            };
        }
        let mut numbers = numbers.iter();
        JsString::from_ascii_parts(
            length,
            parts.each().map(|part| match part {
                // SAFETY: as above; written out by the pass before.
                Part::Text(part_id) => match unsafe { self.record_units(part_id) } {
                    Units::Ascii(bytes) => bytes,
                    Units::Latin1(_) | Units::Wide(_) => {
                        unreachable!("a part is ASCII (`Vm::string_of_parts`)")
                    }
                },
                Part::Number(_) => numbers.next().expect("a text per number").as_slice(),
            }),
        )
    }

    /// Writes the text of the parts record `record_id` into the string arenas, and forgets its
    /// parts.
    ///
    /// # Safety
    /// As `record_units`.
    #[cold]
    #[inline(never)]
    unsafe fn write_out_string(&self, record_id: u32) {
        // The table borrow ends with this statement: `parts_text` may write out other strings.
        let parts = self
            .string_parts
            .borrow()
            .get(record_id)
            .expect("the caller found parts");
        let text = self.parts_text(&parts);
        let stored = self.string_arenas.store(text.units());
        let ascii = matches!(text.units(), Units::Ascii(_));
        self.string_parts.borrow_mut().forget(record_id);
        // SAFETY: the record is live; its parts are forgotten, and nothing owns them.
        unsafe { self.set_record(record_id, StringRecord::flat(stored, ascii)) };
    }

    /// Flattens the rope `record_id`: first each rope it holds, then the rope itself, whose
    /// record takes the flat text in place. Ropes form a DAG of records, so the walk ends.
    ///
    /// # Safety
    /// As `record_units`.
    #[cold]
    #[inline(never)]
    unsafe fn flatten_rope(&self, record_id: u32) {
        let mut pending = vec![record_id];
        while let Some(&top) = pending.last() {
            // SAFETY: the caller's contract; every id here is a live rope half.
            let halves = unsafe { self.string_records.get_live(top) }.rope_halves();
            let Some((left, right)) = halves else {
                pending.pop();
                continue;
            };
            if let Some(child) = [left, right].into_iter().find(|&id| self.is_rope_record(id)) {
                pending.push(child);
                continue;
            }
            pending.pop();
            // SAFETY: as above; both halves are flat now.
            unsafe { self.flatten_one(top, left, right) };
        }
    }

    /// Whether the record `record_id` holds a rope.
    fn is_rope_record(&self, record_id: u32) -> bool {
        // SAFETY: a rope names live halves only.
        unsafe { self.string_records.get_live(record_id) }.is_rope()
    }

    /// Flattens the rope `rope_id` whose halves `left` and `right` are flat.
    ///
    /// # Safety
    /// As `flatten_rope`.
    unsafe fn flatten_one(&self, rope_id: u32, left: u32, right: u32) {
        // SAFETY: the caller's contract.
        let rope = *unsafe { self.string_records.get_live(rope_id) };
        let left = unsafe { self.string_records.get_live(left) }.text();
        let right = unsafe { self.string_records.get_live(right) }.text();
        let flat = self.string_arenas.flatten(rope.text(), left, right);
        // SAFETY: the record is live and holds no parts.
        unsafe { self.set_record(rope_id, StringRecord::flat(flat, rope.ascii())) };
    }

    /// Overwrites the record `record_id` with `record`, which needs no drop.
    ///
    /// # Safety
    /// `record_id` names a live record; no reference to it is held across this.
    unsafe fn set_record(&self, record_id: u32, record: StringRecord) {
        // A rope or parts record owned no flat units. Account for its new run
        // before a sweep can subtract it, including nested ropes.
        crate::vm::wtf16::charge_materialized_units(record.payload_bytes());
        let base = self
            .string_records
            .base_ptr()
            .expect("a live record has a space")
            .cast_mut();
        // SAFETY: the record is live and holds no reference; its old value owns nothing.
        unsafe { base.add(record_id as usize).write(record) };
    }

    /// Writes out every string of parts, for a snapshot, which holds text and ropes only.
    pub(crate) fn write_out_all_strings(&self) {
        let mut parts = Vec::new();
        self.string_records.for_each_live(|record_id, record| {
            if record.is_parts() {
                parts.push(record_id);
            }
        });
        for record_id in parts {
            // SAFETY: the id was live a moment ago and nothing was freed since.
            unsafe { self.record_units(record_id) };
        }
        let mut small = Vec::new();
        self.small_strings
            .for_each_live(|local, _| small.push(local));
        for local in small {
            // SAFETY: as above.
            unsafe { self.small_string_text(local) };
        }
    }

    /// Makes the string `value` hold `text`, its own text in other storage (an eval's program
    /// text, `Vm::keep_eval_text`). The arenas copy text, so the record keeps its own run and
    /// nothing is shared; the answer says whether `value` already holds `text`. False, and
    /// nothing changes, when `value` is no flat string record or its text differs.
    pub(crate) fn share_string_storage(&mut self, value: Value, text: JsString) -> bool {
        let Some(record_id) = value.direct_string_index() else {
            return false;
        };
        if super::small_strings::small_string_local(record_id).is_some() {
            return false;
        }
        // SAFETY: a string Value's record is live while the Value is reachable.
        let record = *unsafe { self.string_records.get_live(record_id) };
        if !record.is_flat() {
            return false;
        }
        // SAFETY: as above.
        let same = unsafe { self.record_units(record_id) }.cmp(&text.units());
        same == std::cmp::Ordering::Equal
    }
}
