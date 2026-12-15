//! The facts cached proofs rely on, and the events that retire them (R2b, TOD-1248).
//!
//! A *subject* is one watched prototype: its layout (shape, prototype link, integrity
//! bits, recorded descriptors) and, for an array, its elements. A *proof* is a fact a
//! cache holds about one or more subjects. Proving one records it on every subject it
//! read; a change to a subject retires each proof that read it by clearing the proof.
//! So a use reads a held proof with no epoch compare and no walk, and the work of a
//! change is proportional to the proofs that read the changed subject.
//!
//! The table lives in its own allocation, which the heap owns and each watched
//! prototype's extras point to (`Watch`): a layout change, made through the prototype's
//! own `Object` methods, retires its subject without reaching the heap.
//!
//! A cache entry rests on a chain of prototypes by holding its dependent on their layouts
//! (`Dependencies::hold_layouts`): every subject of the chain lists the holder, so a change to one
//! of them, or its death, empties the entry at that write, and a use reads no layout. So a change
//! to a prototype re-proves only what depends on it, never every prototype-dependent fact in the
//! VM. The events no subject names (a collection that may reuse a dead prototype's record, a
//! shape compaction, a restore) retire every layout holder (`Dependencies::retire_layouts`) with
//! the global `prototype_layout_epoch`.

use crate::code_dependencies::{self as deps, DependentCode, space};
use crate::value::Value;
use std::cell::UnsafeCell;
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

mod chain_cell;
#[quench_macros::test_visible]
pub(crate) use chain_cell::ChainCell;
use chain_cell::CellHold;

mod fact_store;
pub(crate) use fact_store::FactStore;

mod inherited;
pub(crate) use inherited::InternedChains;
pub use inherited::{INHERITED_FIELD_CACHE_MAX_DEPTH, InheritedFieldCache};

/// An `InheritedFieldCache::layout` no layout id reaches.
pub(crate) const NO_INHERITED_LAYOUT: quench_edge::LayoutId = quench_edge::LayoutId::from_raw(u32::MAX);

/// The proof or fact a table reader clears when a subject changes.
#[derive(Clone, Copy)]
enum Holds {
    Proof(ProofKind),
    Fact(u32),
}

/// A reader the table holds for the subjects it read, resting on each subject's layout in the readers memo. Its
/// retirement clears what it holds in the table, so it runs once no borrow of the table is held (`Retired`).
struct TableReader {
    table: NonNull<UnsafeCell<Table>>,
    holds: Holds,
}

impl DependentCode for TableReader {
    fn is_published(&self) -> bool {
        true
    }

    fn retire(&self) {
        // SAFETY: the table owns every reader it made and clears them before its own drop (`Drop for Table`); a
        // reader is retired only where no borrow of the table is held (`Retired`, `Watch::retire`).
        unsafe { (*self.table.as_ref().get()).retire_holds(self.holds) };
    }
}

/// A reader of `table` for `holds`, which the table keeps: the readers memo holds it weakly.
fn table_reader(table: &UnsafeCell<Table>, holds: Holds) -> Rc<dyn DependentCode> {
    Rc::new(TableReader {
        table: NonNull::from(table),
        holds,
    })
}

/// The reader at `index` of `readers`, made by `make` the first time it is asked for.
fn reader_at(
    readers: &mut Vec<Option<Rc<dyn DependentCode>>>,
    index: usize,
    make: impl FnOnce() -> Rc<dyn DependentCode>,
) -> Rc<dyn DependentCode> {
    if readers.len() <= index {
        readers.resize(index + 1, None);
    }
    readers[index].get_or_insert_with(make).clone()
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum InheritedFieldAnswer {
    /// The last recorded prototype holds the data property at this slot.
    Slot {
        slot: u16,
        holder: Value,
        shape: quench_edge::ShapeId,
        value: Value,
    },
    /// No recorded shape has the name and the last prototype's prototype is null: the load
    /// is `undefined`.
    Absent,
}

impl InheritedFieldAnswer {
    /// A present property holding undefined still depends on its holder's values.
    pub(crate) fn holder_shape(self) -> Option<quench_edge::ShapeId> {
        match self {
            Self::Slot { shape, .. } => Some(shape),
            Self::Absent => None,
        }
    }

    pub(crate) fn value(self) -> Value {
        match self {
            Self::Slot { value, .. } => value,
            Self::Absent => Value::UNDEFINED,
        }
    }
}

#[cfg(test)]
mod inherited_answer_tests {
    use super::{InheritedFieldAnswer, Value};
    use quench_edge::ShapeId;

    #[test]
    fn undefined_slot_and_absence_differ_in_what_can_invalidate_them() {
        let shape = ShapeId::from_raw(7);
        let present = InheritedFieldAnswer::Slot {
            slot: 0,
            shape,
            holder: Value::NULL,
            value: Value::UNDEFINED,
        };
        let missing = InheritedFieldAnswer::Absent;
        assert_eq!(missing.value().to_bits(), present.value().to_bits());
        assert_eq!(missing.holder_shape(), None);
        assert_eq!(present.holder_shape(), Some(shape));
    }
}

/// A kind of cached proof. The table holds one reader per kind (`Holds::Proof`), which each subject it read names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum ProofKind {
    /// No prototype on the chain a recorded link names holds an array index.
    IndexFreeChain,
}

/// That no prototype on the chain from `first` holds an array index property: no indexed
/// descriptor or index key, no element (an array holder's dense or sparse), and none of
/// them exotic. Held while every prototype it read keeps its layout and elements.
#[derive(Debug)]
pub(crate) struct IndexFreeChainProof {
    pub(crate) first: Value,
    /// `first`'s prototype, whose chain the proof covers as well: a watched `first` keeps it.
    pub(crate) next: Value,
    /// `first` and `next` as prototype links (`ProtoLink::bits`), which a holder's header
    /// matches without decoding its link.
    pub(crate) links: [u32; 2],
}

impl IndexFreeChainProof {
    pub(crate) fn new(first: Value, next: Value) -> Self {
        let links = [first, next].map(|proto| super::cell::ProtoLink::of(proto).bits());
        Self { first, next, links }
    }
}

/// The proofs the table holds, each cleared when a subject it read changes.
#[derive(Default)]
pub(crate) struct Proofs {
    /// The encoded links (`ProtoLink::bits`) whose chain holds no index, each recorded by
    /// `ProofKind::IndexFreeChain`: a link's own key, so a push tests it with one lookup.
    pub(crate) index_free_chains: rustc_hash::FxHashSet<u32>,
}

impl Proofs {
    fn retire(&mut self, kind: ProofKind) {
        match kind {
            ProofKind::IndexFreeChain => {
                self.index_free_chains.clear();
                super::set_index_free_chain_link(super::NO_INDEX_FREE_CHAIN_LINK);
            }
        }
    }
}

/// The proof kinds by bit, each kind's bit its discriminant.
const PROOF_KINDS: [ProofKind; 1] = [ProofKind::IndexFreeChain];

#[derive(Default)]
struct Table {
    proofs: Proofs,
    /// The reader each proof kind holds, by kind, made at its first proof (`Dependencies::prove`).
    proof_readers: Vec<Option<Rc<dyn DependentCode>>>,
    /// The fact table whose entries a retirement clears, and the reader of each entry (`Holds::Fact`).
    fact_store: Option<FactStore>,
    fact_readers: Vec<Option<Rc<dyn DependentCode>>>,
    /// Subjects a dead prototype released, for reuse.
    free: Vec<u32>,
    /// How many subjects have been given out; a subject is an owner of `space::LAYOUT`.
    subject_count: u32,
    /// The intrinsic-builtin fuses, which watched prototypes hold.
    fuses: crate::code_dependencies::Fuses,
    /// The cell last made for each chain, by its first subject and length: every proof about
    /// one chain shares it while it holds. A chain is its first prototype's links, so while no
    /// subject of the cell changed, the chain of that length from its first subject is the one
    /// the cell was made for.
    chain_cells: rustc_hash::FxHashMap<(u32, usize), CellHold>,
}

impl Drop for Table {
    /// Releases the readers the table made, so no retirement reaches the table being dropped, then retires
    /// every cell the table made, whose words return to the slab, and what held a layout.
    fn drop(&mut self) {
        self.proof_readers.clear();
        self.fact_readers.clear();
        self.retire_cells().retire();
    }
}

/// The dependencies a retirement took out of the table (the layout readers, `Dependencies::hold_layouts`: data
/// dependencies and compiled code), to retire once
/// the table is no longer borrowed.
#[must_use]
struct Retired(Vec<Rc<dyn DependentCode>>);

impl Retired {
    fn retire(self) {
        self.0
            .into_iter()
            .for_each(|dependency| dependency.retire());
        deps::retire_fuses(self.1);
    }
}

impl Table {
    /// Retires what read `subject`: its layout's readers and its chain cells; what they hold is given back to
    /// retire (`Retired`).
    fn retire(&mut self, subject: u32) -> Retired {
        let held = deps::readers(|table| {
            let mut held = table.take(space::LAYOUT, subject);
            held.extend(table.take(space::CHAIN_CELL, subject));
            held
        });
        self.fuses.note_layout_change(subject);
        Retired(held)
    }

    /// Retires every chain cell and gives every layout holder to retire: an event no subject names
    /// (a collection that may reuse a dead prototype's record, a shape compaction, a restore).
    fn retire_cells(&mut self) -> Retired {
        let mut held = deps::readers(|table| {
            let mut held = table.take_all(space::CHAIN_CELL);
            held.extend(table.take_all(space::LAYOUT));
            held
        });
        held.extend(self.chain_cells.drain().map(|(_, hold)| hold.reader));
        Retired(held)
    }

    /// Clears what `holds` names in the table.
    fn retire_holds(&mut self, holds: Holds) {
        match holds {
            Holds::Proof(kind) => self.retire_kind(kind),
            Holds::Fact(entry) => {
                if let Some(store) = self.fact_store {
                    store.clear(entry);
                }
            }
        }
    }

    /// Clears every proof of `kind`.
    fn retire_kind(&mut self, kind: ProofKind) {
        self.proofs.retire(kind);
    }
}

/// The heap's dependency table.
#[quench_macros::test_visible]
pub(crate) struct Dependencies(Box<UnsafeCell<Table>>);

impl Default for Dependencies {
    fn default() -> Self {
        Self(Box::new(UnsafeCell::new(Table::default())))
    }
}

impl Drop for Dependencies {
    /// Retires the held proofs: the thread's link word mirrors them, and outlives this heap.
    fn drop(&mut self) {
        self.table_mut().retire_kind(ProofKind::IndexFreeChain);
        crate::code_dependencies::retire_integrity();
    }
}

impl std::fmt::Debug for Dependencies {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Dependencies")
            .finish_non_exhaustive()
    }
}

impl Dependencies {
    #[inline(always)]
    fn table(&self) -> &Table {
        // SAFETY: the table is reached only through this owner and the `Watch`es it hands
        // out, all on the heap's thread; no reference outlives the call that made it: accessors
        // return copies or a borrow the caller reads before any table mutation.
        unsafe { &*self.0.get() }
    }

    #[inline(always)]
    fn table_mut(&mut self) -> &mut Table {
        self.0.get_mut()
    }

    /// The held index-free chain proof, if any (`ProofKind::IndexFreeChain`), borrowed for the
    /// caller's read; no mutation of the table happens while it is held.
    #[inline(always)]
    pub(crate) fn index_free_chain(&self) -> Option<&IndexFreeChainProof> {
        self.table().proofs.index_free_chain.as_ref()
    }

    /// A subject for a newly watched prototype, and the watch its extras keep.
    pub(crate) fn watch(&mut self) -> Watch {
        let table = self.table_mut();
        let subject = match table.free.pop() {
            Some(subject) => subject,
            None => {
                table.subject_count += 1;
                table.subject_count - 1
            }
        };
        Watch(Some((NonNull::from(&*self.0).cast(), subject)))
    }

    /// Records `proof` of `kind` as read from each of `subjects`, and holds it. A proof is
    /// made while the code that reads it holds no reference into the table, as a layout
    /// change's retirement does (`Watch::retire`).
    pub(crate) fn prove(&self, kind: ProofKind, subjects: &[u32], proof: impl FnOnce(&mut Proofs)) {
        // SAFETY: as `table`: no reference to the table is live across this call.
        let table = unsafe { &mut *self.0.get() };
        let reader = reader_at(&mut table.proof_readers, kind as usize, || {
            table_reader(&self.0, Holds::Proof(kind))
        });
        if subjects
            .iter()
            .all(|subject| deps::subscribe(space::LAYOUT, *subject, &reader))
        {
            proof(&mut table.proofs);
        }
    }

    #[quench_macros::test_visible]
    /// The subject of a prototype that died: its proofs retire, and the subject is free.
    pub(crate) fn release(&mut self, subject: u32) {
        let table = self.table_mut();
        let held = table.retire(subject);
        let dropped = table.fuses.forget(subject);
        table.free.push(subject);
        held.retire();
        deps::retire_fuses(dropped);
    }

    /// Retires every proof, for changes no subject names (a restored heap's prototypes).
    pub(crate) fn retire_all(&mut self) {
        let table = self.table_mut();
        for kind in PROOF_KINDS {
            table.retire_kind(kind);
        }
        table.fuses.forget_all();
        table.retire_cells().retire();
    }

    #[quench_macros::test_visible]
    /// Retires every layout holder (`Table::retire_layouts`), for an event no subject names: a
    /// collection that may let a dead prototype's record be reused, or a shape compaction,
    /// which renumbers the shapes proofs name.
    pub(crate) fn retire_layouts(&mut self) {
        self.table_mut().retire_layouts().retire();
    }

    /// Holds fact-table entry `entry` of `store` as read from `subjects`: a change to any of
    /// them clears it (`Table::retire`). A list past twice the store's entries is
    /// deduplicated.
    pub(crate) fn prove_fact(&self, store: FactStore, entry: u32, subjects: &[u32]) {
        // SAFETY: as `table`: no reference to the table is live across this call.
        let table = unsafe { &mut *self.0.get() };
        let key = (
            subjects.first().copied().unwrap_or(u32::MAX),
            subjects.len(),
        );
        if let Some(hold) = table
            .chain_cells
            .get(&key)
            .filter(|hold| hold.cell.holds())
        {
            return hold.cell;
        }
        let hold = CellHold::new(subjects);
        let cell = hold.cell;
        table.chain_cells.insert(key, hold);
        cell
    }

    /// Makes `dependency` retire when one of `subjects` changes its layout or dies, or at an
    /// event no subject names (`retire_layouts`); `false` where the reader table is full. A data
    /// dependency (`code_dependencies::new_dependency`) or compiled code (`code_dependencies::PrototypeChain`): it
    /// retires after the table is released (`Retired`).
    pub(crate) fn hold_layouts(
        &self,
        subjects: &[u32],
        dependency: &std::rc::Rc<dyn crate::code_dependencies::DependentCode>,
    ) -> bool {
        subjects
            .iter()
            .all(|subject| deps::subscribe(space::LAYOUT, *subject, dependency))
    }

    /// The intrinsic-builtin fuses (`code_dependencies::Fuses`).
    #[inline(always)]
    pub(crate) fn fuses(&self) -> &crate::code_dependencies::Fuses {
        &self.table().fuses
    }

    pub(crate) fn fuses_mut(&mut self) -> &mut crate::code_dependencies::Fuses {
        &mut self.table_mut().fuses
    }
}

/// A watched prototype's subject in its heap's table (`Dependencies::watch`), kept in the
/// prototype's extras. A copy of the object is no watched prototype: it watches nothing.
#[derive(Default)]
pub(crate) struct Watch(Option<(NonNull<UnsafeCell<Table>>, u32)>);

impl Clone for Watch {
    fn clone(&self) -> Self {
        Self(None)
    }
}

impl std::fmt::Debug for Watch {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_tuple("Watch")
            .field(&self.subject())
            .finish()
    }
}

impl Watch {
    pub(crate) fn subject(&self) -> Option<u32> {
        self.0.map(|(_, subject)| subject)
    }

    /// Retires the proofs that read this subject: its layout or elements change.
    pub(crate) fn retire(&self) {
        if let Some((table, subject)) = self.0 {
            // SAFETY: the table outlives every object of its heap, which owns it, and no
            // reference to it is live while an object's layout changes (`Dependencies`).
            let held = unsafe { (*table.as_ref().get()).retire(subject) };
            held.retire();
        }
    }

    /// Pops the fuses this subject holds at `slot`: a write stores another value there, and the code
    /// that rests on each popped fuse retires.
    #[inline(always)]
    pub(crate) fn note_slot_write(&self, slot: usize) {
        if let Some((table, subject)) = self.0 {
            // SAFETY: as `retire`.
            let popped = unsafe { (*table.as_ref().get()).fuses.note_slot_write(subject, slot) };
            deps::retire_fuses(popped);
        }
    }
}

#[cfg(test)]
mod tests;
