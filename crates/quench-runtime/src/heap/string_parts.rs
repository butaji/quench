//! Strings of parts (`JsString::from_parts`) and ropes: traced while they hold records of their
//! own, and written out or flattened to flat text on first read. The texts they make are copied
//! into the string arenas (`string_arena`), and the record takes them in place.
use super::records::{ParallelRecordMarks, StringRecordSpace};
use super::string_record::StringRecord;
use super::string_arena::{StringArenas, StringText};
use super::*;
use crate::vm::wtf16::{Part, Parts, Units};

/// The strings the just-marked string `record_id` is made of, pushed onto `work`.
pub(super) fn trace_parts(
    records: &mut StringRecordSpace,
    record_id: RecordId,
    work: &mut Vec<Value>,
) {
    // SAFETY: the caller just marked the record, so it is occupied.
    let record = *unsafe { records.get_live(record_id) };
    record.for_each_held(|part| {
        if !mark_leaf_part(|id| mark_flat(records, id), part) {
            work.push(Value::direct_string(part))
        }
    });
}

/// `trace_parts` through a parallel view.
pub(super) fn trace_parts_if_new(
    records: &ParallelRecordMarks<'_, StringRecord>,
    record_id: RecordId,
    work: &mut Vec<Value>,
) {
    // SAFETY: the caller's view just marked the occupied record.
    let record = *unsafe { records.get(record_id) };
    record.for_each_held(|part| {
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
    small: &ParallelRecordMarks<'_, super::SmallParts>,
    record_id: RecordId,
    work: &mut Vec<Value>,
) -> bool {
    if let Some(local) = super::small_strings::small_string_local(record_id) {
        return super::small_strings::mark_leaf_small_if_new(small, records, local, work);
    }
    if records.mark_if_new(record_id) {
        trace_parts_if_new(records, record_id, work);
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
        if record.parts_held().is_some() {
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
        match self.string_records.try_insert(StringRecord::parts(parts)) {
            Ok(record_id) => Value::direct_string(record_id),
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

    /// Writes the text of the parts record `record_id` into the string arenas, over its parts.
    ///
    /// # Safety
    /// As `record_units`.
    #[cold]
    #[inline(never)]
    unsafe fn write_out_string(&self, record_id: u32) {
        // SAFETY: the caller's contract.
        let parts = *unsafe { self.string_records.get_live(record_id) }
            .parts_held()
            .expect("the caller found parts");
        let text = self.parts_text(&parts);
        // SAFETY: the text is a fresh string, borrowed from no arena run.
        let stored = unsafe { self.store_shared(text.units()) };
        let ascii = matches!(text.units(), Units::Ascii(_));
        // SAFETY: the record is live; a parts record owns nothing to drop.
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
        let flat = self.with_arenas_mut(|arenas| arenas.flatten(rope.text(), left, right));
        // SAFETY: the record is live and holds no parts.
        unsafe { self.set_record(rope_id, StringRecord::flat(flat, rope.ascii())) };
    }

    /// Stores `units` in the string arenas from a shared borrow of the heap.
    ///
    /// # Safety
    /// No `Units` borrowed from an arena run is read across the store's writes to the arena
    /// (`store` writes a fresh run only); the arenas' ranges do not move.
    unsafe fn store_shared(&self, units: Units<'_>) -> StringText {
        self.with_arenas_mut(|arenas| arenas.store(units))
    }

    /// Runs `write` on the string arenas, through a shared borrow of the heap (the ranges of the
    /// arenas are reserved, so their runs do not move). See `store_shared`.
    fn with_arenas_mut<R>(&self, write: impl FnOnce(&mut StringArenas) -> R) -> R {
        let arenas = (&raw const self.string_arenas).cast_mut();
        // SAFETY: the writes are fresh runs and flattening's reads are copies of texts, as the
        // callers' contracts state; no reference into a run is held across them.
        write(unsafe { &mut *arenas })
    }

    /// Overwrites the record `record_id` with `record`, which needs no drop.
    ///
    /// # Safety
    /// `record_id` names a live record; no reference to it is held across this.
    unsafe fn set_record(&self, record_id: u32, record: StringRecord) {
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
            if record.parts_held().is_some() {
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
