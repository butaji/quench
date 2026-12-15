//! Strings of parts (`JsString::from_parts`) and ropes: traced while they hold records of their
//! own, and written out or flattened to flat text on first read. The parts of a string of parts
//! are kept in `StringParts`, keyed by its slab slot in `StringRecordHead::parts_slot()`, so the
//! record itself stays 24 bytes. The texts they make are copied into the string arenas
//! (`string_arena`), and the record takes them in place.
use super::string_record::StringRecord;
use super::*;
use crate::vm::wtf16::{Part, Parts, Units};

/// The parts of unwritten strings of parts, stored in a compact free-list slab indexed by
/// `StringRecord::parts_slot()`.
#[derive(Default)]
pub(crate) struct StringParts {
    slots: Vec<Option<Parts>>,
    free: Vec<u32>,
}

impl StringParts {
    /// The parts at slab index `slot`, if still unwritten.
    pub(crate) fn get(&self, slot: u32) -> Option<Parts> {
        self.slots.get(slot as usize).copied().flatten()
    }

    /// Allocates a slab slot for `parts` and returns its dense index.
    pub(crate) fn alloc(&mut self, parts: Parts) -> u32 {
        if let Some(slot) = self.free.pop() {
            self.slots[slot as usize] = Some(parts);
            return slot;
        }
        let slot = u32::try_from(self.slots.len()).expect("string parts slab exhausted");
        self.slots.push(Some(parts));
        slot
    }

    /// Forgets the parts at slab index `slot` (on write-out or sweep) and recycles the slot.
    pub(crate) fn forget(&mut self, slot: u32) {
        if self.slots.get_mut(slot as usize).and_then(Option::take).is_some() {
            self.free.push(slot);
        }
    }

    /// Forgets every string's parts (a restore replaces the records they index).
    pub(crate) fn clear(&mut self) {
        self.slots.clear();
        self.free.clear();
    }
}

/// The record ids a record holds: its parts' text ids, or a rope's halves.
#[inline(always)]
pub(super) fn for_each_held(
    parts: &StringParts,
    record: &StringRecord,
    each: impl FnMut(u32),
) {
    if let Some(slot) = record.parts_slot() {
        if let Some(held) = parts.get(slot) {
            held.for_each_text(each);
        }
    } else if let Some((left, right)) = record.rope_halves() {
        let mut each = each;
        each(left);
        each(right);
    }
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
        let slot = self.string_parts.get_mut().alloc(parts);
        match self.string_records.try_insert(StringRecord::parts(slot)) {
            Ok(record_id) => Value::direct_string(record_id),
            Err(_) => {
                self.string_parts.get_mut().forget(slot);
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

    /// Writes the text of the parts record `record_id` into the string arenas, and forgets its
    /// parts.
    ///
    /// # Safety
    /// As `record_units`.
    #[cold]
    #[inline(never)]
    unsafe fn write_out_string(&self, record_id: u32) {
        // SAFETY: the caller holds a live string-of-parts record.
        let slot = unsafe { self.string_records.get_live(record_id) }
            .parts_slot()
            .expect("the caller found parts");
        // The table borrow ends with this statement: `parts_text` may write out other strings.
        let parts = self
            .string_parts
            .borrow()
            .get(slot)
            .expect("the caller found parts");
        let text = self.parts_text(&parts);
        let stored = self.string_arenas.store(text.units());
        let ascii = matches!(text.units(), Units::Ascii(_));
        self.string_parts.borrow_mut().forget(slot);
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
