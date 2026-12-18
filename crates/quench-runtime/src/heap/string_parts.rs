//! Strings of parts (`JsString::from_parts`), strings of pieces (`string_pieces`) and ropes: traced
//! while they hold records of their own, and written out or flattened to flat text on first read,
//! except a pieces string, which a read leaves as it is. The parts and pieces of a string are kept
//! in the table `Heap::string_parts` as a `Held`, keyed by the slot in
//! `StringRecordHead::held_slot()`, so the record itself stays 24 bytes. The texts they make are
//! copied into the string arenas (`string_arena`), and the record takes them in place.
use super::slab::Slab;
use super::string_pieces::Pieces;
use super::string_record::StringRecord;
use super::*;
use crate::vm::wtf16::{Part, Parts, Units};

/// What a string of parts or of pieces holds out of its record, in the table `Heap::string_parts`.
pub(crate) enum Held {
    Parts(Parts),
    Pieces(Pieces),
}

/// The record ids a record holds: its parts' text ids, its pieces' records, or a rope's halves.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn for_each_held(table: &Slab<Held>, record: &StringRecord, each: impl FnMut(u32)) {
    if let Some(slot) = record.held_slot() {
        match table.get(slot) {
            Some(Held::Parts(parts)) => parts.for_each_text(each),
            Some(Held::Pieces(pieces)) => pieces.records().for_each(each),
            None => {}
        }
    } else if let Some(owner) = record.view_owner() {
        let mut each = each;
        each(owner);
    } else if let Some((left, right)) = record.rope_halves() {
        let mut each = each;
        each(left);
        each(right);
    }
}

impl Heap {
    /// The flat units of the string `record_id` names, written out or flattened first if it
    /// holds parts or a rope; a pieces string answers a copy its record does not keep
    /// (`pieces_units`). A small string answers its own text (`small_string_text`).
    ///
    /// # Safety
    /// `record_id` names a live string, retained by a reachable Value.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) unsafe fn record_units(&self, record_id: u32) -> Units<'_> {
        if let Some(local) = super::small_strings::small_string_local(record_id) {
            // SAFETY: the caller's contract.
            return unsafe { self.small_string_text(local) }.units();
        }
        // SAFETY: the caller's contract.
        let record = *unsafe { self.string_records.get_live(record_id) };
        if record.is_pieces() {
            // SAFETY: as above.
            return unsafe { self.pieces_units(record_id) };
        }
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

    /// The units of record `record_id` where they are already flat; `None` for a rope, parts or
    /// pieces record, which a reader that only measures (`Heap::memory_composition`) must not write out.
    ///
    /// # Safety
    /// As `record_units`.
    pub(crate) unsafe fn existing_record_units(&self, record_id: u32) -> Option<Units<'_>> {
        if let Some(local) = super::small_strings::small_string_local(record_id) {
            // SAFETY: the caller's contract.
            return Some(unsafe { self.small_string_text(local) }.units());
        }
        // SAFETY: the caller's contract.
        let record = unsafe { self.string_records.get_live(record_id) };
        (!record.is_parts() && !record.is_rope_or_pieces())
            .then(|| self.string_arenas.text(record.text()))
    }

    /// `alloc_string` of the string of `parts` (`Vm::parts_string`): its record, which holds
    /// the parts until a read writes them out.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn alloc_parts_string(&mut self, parts: Parts) -> Value {
        self.allocated += 1;
        let slot = self
            .string_parts
            .get_mut()
            .insert(Held::Parts(parts))
            .expect("string parts slab exhausted");
        match self.string_records.try_insert(StringRecord::parts(slot)) {
            Ok(record_id) => Value::direct_string(record_id),
            Err(_) => {
                self.string_parts.get_mut().remove(slot);
                panic!("string record space exhausted");
            }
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

    /// Writes the text of the parts or pieces record `record_id` into the string arenas, and
    /// forgets what it held out of the record.
    ///
    /// # Safety
    /// As `record_units`.
    #[cold]
    #[inline(never)]
    pub(super) unsafe fn write_out_string(&self, record_id: u32) {
        // SAFETY: the caller holds a live record that holds parts or pieces.
        let slot = unsafe { self.string_records.get_live(record_id) }
            .held_slot()
            .expect("the caller found parts or pieces");
        // The table borrow ends with this statement: `parts_text` may write out other strings.
        let parts = match self.string_parts.borrow().get(slot) {
            Some(Held::Parts(parts)) => Some(*parts),
            _ => None,
        };
        let text = match parts {
            Some(parts) => self.parts_text(&parts),
            // SAFETY: as above.
            None => unsafe { self.pieces_string(record_id) },
        };
        let stored = self.string_arenas.store(text.units());
        let ascii = matches!(text.units(), Units::Ascii(_));
        self.string_parts.borrow_mut().remove(slot);
        // SAFETY: the record is live; its parts are forgotten, and nothing owns them.
        unsafe { self.set_record(record_id, StringRecord::flat(stored, ascii)) };
    }

    /// Materialize only the requested root. A concatenation chain otherwise stores
    /// every prefix, even when no caller ever asks for an intermediate string.
    ///
    /// # Safety
    /// As `record_units`.
    #[cold]
    #[inline(never)]
    unsafe fn flatten_rope(&self, record_id: u32) {
        // SAFETY: the caller retains the root and therefore every reachable half.
        let root = *unsafe { self.string_records.get_live(record_id) };
        let mut pending = smallvec::SmallVec::<[u32; 8]>::new();
        pending.push(record_id);
        let leaves = std::iter::from_fn(move || {
            while let Some(id) = pending.pop() {
                // SAFETY: only the root and the live halves of its ropes enter the stack.
                let record = unsafe { self.string_records.get_live(id) };
                if let Some((left, right)) = record.rope_halves() {
                    pending.push(right);
                    pending.push(left);
                } else {
                    return Some(record.text());
                }
            }
            None
        });
        let flat = self.string_arenas.flatten(root, leaves);
        // SAFETY: the traversal is over, the root is live and owns no flat run.
        unsafe { self.set_record(record_id, StringRecord::flat(flat, root.ascii())) };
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

    /// Writes out every string of parts and pieces, for a snapshot, which holds text and ropes only.
    pub(crate) fn write_out_all_strings(&self) {
        self.release_pieces_flat();
        let mut held = Vec::new();
        self.string_records.for_each_live(|record_id, record| {
            if record.held_slot().is_some() {
                held.push(record_id);
            }
        });
        for record_id in held {
            // SAFETY: the id was live a moment ago and nothing was freed since.
            unsafe { self.write_out_string(record_id) };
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

    /// The string's UTF-16 length without flattening heap ropes; `None` if `value` is no string.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn string_len_without_flatten(&self, value: Value) -> Option<usize> {
        let record_id = value.direct_string_index()?;
        if let Some(local) = super::small_strings::small_string_local(record_id) {
            // SAFETY: a string Value's small record is live while the Value is reachable.
            return Some(unsafe { self.small_string_text(local) }.len());
        }
        // SAFETY: a string Value's record is live while the Value is reachable.
        let record = *unsafe { self.string_records.get_live(record_id) };
        if record.is_parts() {
            // SAFETY: as above.
            return Some(unsafe { self.record_units(record_id) }.len());
        }
        Some(record.len())
    }

    /// Reads the UTF-16 code unit at `index` in `value` without flattening heap ropes
    /// shallower than `ROPE_UNIT_WALK_MAX_DEPTH`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn string_unit_at(&self, value: Value, index: usize) -> Option<u16> {
        let record_id = value.direct_string_index()?;
        if let Some(local) = super::small_strings::small_string_local(record_id) {
            // SAFETY: a string Value's small record is live while the Value is reachable.
            return unsafe { self.small_string_text(local) }.unit_at(index);
        }
        // SAFETY: a string Value's record is live while the Value is reachable.
        let record = *unsafe { self.string_records.get_live(record_id) };
        if record.is_rope() {
            // SAFETY: `record_id` names a live rope record.
            return unsafe { self.walk_rope_unit(record_id, index) };
        }
        if record.is_parts() {
            // SAFETY: `record_id` names a live parts record.
            return unsafe { self.record_units(record_id) }.get(index);
        }
        if record.is_pieces() {
            // SAFETY: `record_id` names a live pieces record.
            return unsafe { self.pieces_unit_at(record_id, index) };
        }
        self.string_arenas.text(record.text()).get(index)
    }

    /// Walks down binary rope halves without flattening unless depth exceeds
    /// `ROPE_UNIT_WALK_MAX_DEPTH`.
    ///
    /// # Safety
    /// `record_id` must name a live rope record in `self.string_records`.
    #[cold]
    #[inline(never)]
    unsafe fn walk_rope_unit(&self, mut record_id: u32, mut index: usize) -> Option<u16> {
        // SAFETY: caller holds the root live.
        if index >= unsafe { self.string_records.get_live(record_id) }.len() {
            return None;
        }
        for _ in 0..ROPE_UNIT_WALK_MAX_DEPTH {
            // SAFETY: every half reached from a live rope record is live.
            let record = *unsafe { self.string_records.get_live(record_id) };
            let Some((left_id, right_id)) = record.rope_halves() else {
                break;
            };
            // SAFETY: left half is live; `ensure_rope_child_id` materializes parts children.
            let left_len = unsafe { self.string_records.get_live(left_id) }.len();
            if index < left_len {
                record_id = left_id;
            } else {
                index -= left_len;
                record_id = right_id;
            }
        }
        // SAFETY: reached node is live.
        unsafe { self.record_units(record_id) }.get(index)
    }

    /// Builds an unflattened ASCII `JsString` rope over `value`'s leaves without flattening
    /// heap rope records, sharing large flat leaves (`>= ROPE_SHARED_LEAF_MIN_BYTES`).
    pub(crate) fn unflattened_ascii_rope_js_string(&self, value: Value) -> Option<JsString> {
        let record_id = value.direct_string_index()?;
        if super::small_strings::small_string_local(record_id).is_some() {
            return None;
        }
        // SAFETY: a string Value's record is live while the Value is reachable.
        let record = *unsafe { self.string_records.get_live(record_id) };
        if !record.is_rope() || !record.ascii() {
            return None;
        }
        let mut steps = smallvec::SmallVec::<[RopeBuildStep; ROPE_BUILD_INLINE_STACK]>::new();
        let mut built = smallvec::SmallVec::<[JsString; ROPE_BUILD_INLINE_STACK]>::new();
        steps.push(RopeBuildStep::Visit(record_id));
        let mut visited = 0usize;
        while let Some(step) = steps.pop() {
            visited += usize::from(matches!(step, RopeBuildStep::Visit(_)));
            if visited > MAX_EVAL_ROPE_NODES
                || !self.step_eval_rope_build(step, &mut steps, &mut built)
            {
                return None;
            }
        }
        (built.len() == 1).then(|| built.pop()).flatten()
    }

    fn step_eval_rope_build(
        &self,
        step: RopeBuildStep,
        steps: &mut smallvec::SmallVec<[RopeBuildStep; ROPE_BUILD_INLINE_STACK]>,
        built: &mut smallvec::SmallVec<[JsString; ROPE_BUILD_INLINE_STACK]>,
    ) -> bool {
        match step {
            RopeBuildStep::Visit(id) => {
                // SAFETY: only the live root and its live children enter `steps`.
                let record = *unsafe { self.string_records.get_live(id) };
                if let Some((left, right)) = record.rope_halves() {
                    steps.push(RopeBuildStep::Join);
                    steps.push(RopeBuildStep::Visit(right));
                    steps.push(RopeBuildStep::Visit(left));
                    true
                } else if let Some(leaf) = self.flat_ascii_leaf_js_string(record) {
                    built.push(leaf);
                    true
                } else {
                    false
                }
            }
            RopeBuildStep::Join => {
                let (Some(right), Some(left)) = (built.pop(), built.pop()) else {
                    return false;
                };
                built.push(JsString::from_rope_halves(&left, &right));
                true
            }
        }
    }

    fn flat_ascii_leaf_js_string(&self, record: StringRecord) -> Option<JsString> {
        if !record.is_flat() || !record.ascii() {
            return None;
        }
        let text = record.text();
        if (text.len as usize) >= super::string_arena::ROPE_SHARED_LEAF_MIN_BYTES {
            let shared = self.string_arenas.ascii_leaf(text);
            return Some(JsString::from_shared_text(&shared));
        }
        let Units::Ascii(bytes) = self.string_arenas.text(text) else {
            return None;
        };
        Some(JsString::from_ascii_bytes(bytes))
    }
}

/// Maximum binary-rope depth traversed without flattening when indexing a single unit.
const ROPE_UNIT_WALK_MAX_DEPTH: usize = 64;
/// Maximum nodes visited when constructing a temporary unflattened `JsString` rope for `eval`.
const MAX_EVAL_ROPE_NODES: usize = 64;
/// Inline traversal stack capacity when converting a heap rope record to a temporary `JsString`.
const ROPE_BUILD_INLINE_STACK: usize = 16;

enum RopeBuildStep {
    Visit(u32),
    Join,
}
