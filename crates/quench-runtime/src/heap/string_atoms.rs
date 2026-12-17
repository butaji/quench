//! Which atom each string record spells, and which string record spells each atom: one
//! registration per record, read both ways from flat arrays (by record id, and by atom).
//!
//! The VM registers a record when it makes a string from an atom, or when a keyed access
//! first finds the atom a string's units name. A record's text never changes, so both
//! entries hold until the record is swept (`StringAtoms::forget`) or the VM reassigns its
//! atoms (`Heap::clear_string_atoms`). An atom's string is weak unless kept: a kept one
//! (`KEPT` in its entry's high bit) is a collection root, as a program atom's or a compiled
//! function's name is. Each record's text hash is kept beside its atom (`hashes`).

use std::cell::RefCell;
use crate::bytecode::Atom;

mod hashes;

use super::{Heap, HeapReference, Value};

/// No atom recorded for a record, or no record for an atom.
const UNKNOWN: u32 = u32::MAX;
const NO_ATOM: Atom = Atom::from_raw(UNKNOWN);
/// The high bit of an atom's record entry: its string is a root.
const KEPT: u32 = 1 << (u32::BITS - 1);

#[derive(Default)]
pub(super) struct StringAtoms {
    /// Indexed by string record id: the atom the record spells.
    atoms: RefCell<Vec<Atom>>,
    /// Indexed by atom: the record id spelling it, with `KEPT` in the high bit.
    records: RefCell<Vec<u32>>,
    /// The atoms whose kept string may still be young: a minor collection roots only these,
    /// as an old string outlives it anyway.
    young_kept: RefCell<Vec<Atom>>,
    /// Indexed by string record id: the record's text hash, once made.
    hashes: hashes::StringHashes,
}

/// Writes `entry` at `index` of a table indexed by record id, filling new rows with `vacant`.
pub(super) fn set<T: Copy>(table: &mut Vec<T>, index: u32, entry: T, vacant: T) {
    let index = index as usize;
    if index >= table.len() {
        table.resize(index + 1, vacant);
    }
    table[index] = entry;
}

impl StringAtoms {
    #[inline]
    pub(super) fn forget(&mut self, record_id: u32) {
        self.hashes.forget(record_id);
        let Some(atom) = self
            .atoms
            .get_mut()
            .get_mut(record_id as usize)
            .map(|atom| std::mem::replace(atom, NO_ATOM))
        else {
            return;
        };
        if let Some(record) = self.records.get_mut().get_mut(atom.index())
            && *record & !KEPT == record_id
        {
            *record = UNKNOWN;
        }
    }
}

impl Heap {
    /// The atom recorded for the string record `string`; `None` for any other value.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn string_atom(&self, string: Value) -> Option<Atom> {
        let Some(HeapReference::StringRecord(record_id)) = string.heap_reference() else {
            return None;
        };
        let atom = *self.string_atoms.atoms.borrow().get(record_id as usize)?;
        (atom != NO_ATOM).then_some(atom)
    }

    /// The live string recorded as spelling `atom`, if any; a root from now on when `keep`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn atom_string(&self, atom: Atom, keep: bool) -> Option<Value> {
        let mut records = self.string_atoms.records.borrow_mut();
        let record = records
            .get_mut(atom.index())
            .filter(|record| **record != UNKNOWN)?;
        if keep && *record & KEPT == 0 {
            *record |= KEPT;
            self.string_atoms.young_kept.borrow_mut().push(atom);
        }
        let string = Value::direct_string(*record & !KEPT);
        Some(string)
    }

    /// Records that the string `string`, a record or not, names `atom`; it becomes the atom's
    /// string when the atom has none.
    pub(crate) fn record_string_atom(&self, string: Value, atom: Atom) {
        self.register_string_atom(string, atom, false);
    }

    /// Records that the string record `string` spells `atom`, and makes it the atom's string:
    /// a root when `kept`, which a later weak registration does not undo.
    pub(crate) fn register_string_atom(&self, string: Value, atom: Atom, kept: bool) {
        let Some(HeapReference::StringRecord(record_id)) = string.heap_reference() else {
            return;
        };
        debug_assert!(
            record_id & KEPT == 0,
            "string record ids leave the kept bit free"
        );
        // A small string keeps no atom: its id would size these tables past the string records.
        if super::is_small_string(record_id) {
            return;
        }
        set(
            &mut self.string_atoms.atoms.borrow_mut(),
            record_id,
            atom,
            NO_ATOM,
        );
        let mut records = self.string_atoms.records.borrow_mut();
        let current = records.get(atom.index()).copied().unwrap_or(UNKNOWN);
        if current == UNKNOWN || (kept && current & KEPT == 0) {
            set(
                &mut records,
                atom.raw(),
                record_id | if kept { KEPT } else { 0 },
                UNKNOWN,
            );
            if kept {
                self.string_atoms.young_kept.borrow_mut().push(atom);
            }
        }
    }

    /// The kept atoms and their strings: collection roots, and what a snapshot restores.
    pub(crate) fn kept_atom_strings(&self) -> impl Iterator<Item = (Atom, Value)> + '_ {
        let records = self.string_atoms.records.borrow();
        (0..records.len() as u32).filter_map(move |atom| {
            let record = records[atom as usize];
            (record != UNKNOWN && record & KEPT != 0)
                .then(|| (Atom::from_raw(atom), Value::direct_string(record & !KEPT)))
        })
    }

    /// The kept strings a collection roots: all of them for a full one; for a minor one, only
    /// those not yet old, whose atoms `young_kept` lists.
    pub(crate) fn kept_atom_roots(&self, full: bool) -> Vec<Value> {
        let mut young = self.string_atoms.young_kept.borrow_mut();
        if full {
            young.clear();
            return self.kept_atom_strings().map(|(_, string)| string).collect();
        }
        let records = self.string_atoms.records.borrow();
        let kept = |atom: &Atom| {
            let record = records.get(atom.index()).copied().unwrap_or(UNKNOWN);
            (record != UNKNOWN && record & KEPT != 0).then(|| Value::direct_string(record & !KEPT))
        };
        young.retain(|atom| kept(atom).is_some_and(|string| !self.is_old(string)));
        young.iter().filter_map(kept).collect()
    }

    /// Forgets every recorded atom, as when the VM reassigns its atoms.
    pub(crate) fn clear_string_atoms(&self) {
        self.string_atoms.atoms.borrow_mut().clear();
        self.string_atoms.records.borrow_mut().clear();
        self.string_atoms.young_kept.borrow_mut().clear();
        self.string_atoms.hashes.clear();
    }
}

impl StringAtoms {
    pub(super) fn trim(&mut self) -> usize {
        let atoms = self.atoms.get_mut();
        while atoms.last().is_some_and(|&atom| atom == NO_ATOM) {
            atoms.pop();
        }
        crate::heap::slab::shrink_excess_vec(atoms, crate::heap::slab::TRIM_MIN_CAPACITY)
            + self.hashes.trim()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::wtf16::JsString;

    #[test]
    fn forgetting_a_weak_spelling_preserves_its_kept_replacement() {
        let mut heap = Heap::new();
        let atom = Atom::from_raw(31);
        let weak = heap.alloc_string(JsString::from_text("shared name"));
        let kept = heap.alloc_string(JsString::from_text("shared name"));
        heap.record_string_atom(weak, atom);
        assert_eq!(heap.atom_string(atom, false), Some(weak));
        heap.register_string_atom(kept, atom, true);
        heap.record_string_atom(weak, atom);
        heap.string_atoms.forget(weak.direct_string_index().unwrap());
        assert_eq!(heap.string_atom(weak), None);
        assert_eq!(heap.string_atom(kept), Some(atom));
        assert_eq!(heap.atom_string(atom, false), Some(kept));
        assert_eq!(heap.kept_atom_strings().collect::<Vec<_>>(), [(atom, kept)]);
    }

    #[test]
    fn promotion_is_idempotent_and_reset_clears_both_directions() {
        let mut heap = Heap::new();
        let atom = Atom::from_raw(0);
        let value = heap.alloc_string(JsString::from_text("first name"));
        heap.record_string_atom(value, atom);
        assert!(heap.kept_atom_strings().next().is_none());
        for _ in 0..2 {
            assert_eq!(heap.atom_string(atom, true), Some(value));
        }
        assert_eq!(heap.string_atoms.young_kept.borrow().as_slice(), &[atom]);
        heap.clear_string_atoms();
        assert!(heap.string_atoms.young_kept.borrow().is_empty());
        assert_eq!(heap.string_atom(value), None);
        assert_eq!(heap.atom_string(atom, false), None);
    }
}
