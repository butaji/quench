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
//! A proof held outside the table, in a cache of plain words, keeps the validity cell of the
//! chain it read (`ChainCell`), which every subject of the chain lists: a change to one of
//! them, or its death, retires the cell, and a use is one load and one compare. So a change to
//! a prototype re-proves only what depends on it, never every prototype-dependent fact in the
//! VM. The events no subject names (a collection that may reuse a dead prototype's record, a
//! shape compaction, a restore) retire every cell (`Dependencies::retire_cells`) with the
//! global `prototype_layout_epoch`. A dependency object, or compiled code that took a fact read
//! through a chain, may hold the same subjects (`Dependencies::hold_layouts`).

use crate::fact_stats::{self, FactKind};
use crate::value::Value;
use std::cell::UnsafeCell;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU64, Ordering};

mod chain_cell;
#[quench_macros::test_visible]
pub(crate) use chain_cell::ChainCell;

/// The length past which a subject's cell list drops the cells already retired, at each power
/// of two, amortized over the pushes that grew it (`Dependencies::chain_cell`).
const CELL_READERS_PRUNE: usize = 8;

mod inherited;
pub(crate) use inherited::InternedChains;
pub use inherited::{INHERITED_FIELD_CACHE_MAX_DEPTH, InheritedFieldCache};

/// An `InheritedFieldCache::proved_layout` no layout id reaches.
pub(crate) const NO_PROVED_LAYOUT: u32 = u32::MAX;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum InheritedFieldAnswer {
    /// The last recorded prototype holds the data property at this slot.
    Slot(u16),
    /// No recorded shape has the name and the last prototype's prototype is null: the load
    /// is `undefined`.
    Absent,
}

/// A kind of cached proof, by its bit in a subject's `readers`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum ProofKind {
    /// No prototype from `IndexFreeChainProof::first` on holds an array index.
    IndexFreeChain,
}

/// That no prototype on the chain from `first` holds an array index property: no indexed
/// descriptor or index key, no element (an array holder's dense or sparse), and none of
/// them exotic. Held while every prototype it read keeps its layout and elements.
#[derive(Clone, Copy, Debug)]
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
    pub(crate) index_free_chain: Option<IndexFreeChainProof>,
}

impl Proofs {
    fn retire(&mut self, kind: ProofKind) {
        match kind {
            ProofKind::IndexFreeChain => {
                self.index_free_chain = None;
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
    /// Per subject, the kinds of the proofs that read it, as bits.
    readers: Vec<u32>,
    /// Per subject, the inherited field cache entries whose chain proof read it.
    inherited_readers: Vec<Vec<u32>>,
    /// The inherited field cache's entries (`Vm::inherited_field_indices`), each of whose
    /// chain proofs the table retires.
    inherited: Vec<InheritedFieldCache>,
    /// The prototype-shape chains inherited entries name (`InheritedFieldCache::chain`).
    inherited_chains: InternedChains,
    /// Per subject, the fact-table entries (`FactStore`) whose answer read it.
    fact_readers: Vec<Vec<u32>>,
    /// The fact table whose entries a retirement clears.
    fact_store: Option<FactStore>,
    /// Subjects a dead prototype released, for reuse.
    free: Vec<u32>,
    /// The intrinsic-builtin fuses, which watched prototypes hold.
    fuses: crate::code_dependencies::Fuses,
    /// Per subject, the chain cells whose chain holds it (`ChainCell`).
    cell_readers: Vec<Vec<ChainCell>>,
    /// Per subject, the dependencies held on its layout (`Dependencies::hold_layouts`): data
    /// dependencies and compiled code. A retirement takes them out (`Retired`) and retires
    /// them once it holds the table no longer, so code dropped then never finds it borrowed.
    layout_readers: crate::code_dependencies::CodeReaders,
    /// The cell last made for each chain, by its first subject and length: every proof about
    /// one chain shares it while it holds. A chain is its first prototype's links, so while no
    /// subject of the cell changed, the chain of that length from its first subject is the one
    /// the cell was made for.
    chain_cells: rustc_hash::FxHashMap<(u32, usize), ChainCell>,
}

impl Drop for Table {
    /// Retires every cell the table made, whose words return to the slab, and what held a layout.
    fn drop(&mut self) {
        self.retire_cells().retire();
    }
}

/// The dependencies a retirement took out of the table (`Table::layout_readers`), to retire once
/// the table is no longer borrowed.
#[must_use]
struct Retired(Vec<std::rc::Rc<dyn crate::code_dependencies::DependentCode>>);

impl Retired {
    fn retire(self) {
        self.0
            .into_iter()
            .for_each(|dependency| dependency.retire());
    }
}

impl Table {
    /// Retires what read `subject`; what held its layout is given back to retire (`Retired`).
    fn retire(&mut self, subject: u32) -> Retired {
        let held = Retired(self.layout_readers.take(subject));
        if !held.0.is_empty() {
            fact_stats::retired(FactKind::Layout, u64::from(subject));
        }
        self.retire_proofs(subject);
        held
    }

    fn retire_proofs(&mut self, subject: u32) {
        self.fuses.note_layout_change(subject);
        if let Some(cells) = self.cell_readers.get_mut(subject as usize) {
            let held = std::mem::take(cells)
                .into_iter()
                .fold(false, |any, cell| cell.retire() | any);
            if held {
                fact_stats::retired(FactKind::Chain, u64::from(subject));
            }
        }
        if let (Some(store), Some(entries)) =
            (self.fact_store, self.fact_readers.get_mut(subject as usize))
        {
            for entry in std::mem::take(entries) {
                store.clear(entry);
            }
        }
        self.retire_inherited_readers(subject);
        let Some(readers) = self.readers.get_mut(subject as usize) else {
            return;
        };
        let kinds = std::mem::take(readers);
        if kinds == 0 {
            return;
        }
        for kind in PROOF_KINDS {
            if kinds & 1 << kind as u32 != 0 {
                self.retire_kind(kind);
            }
        }
    }

    /// Drops the inherited proofs that read `subject`: each reader's proof is no longer proved.
    fn retire_inherited_readers(&mut self, subject: u32) {
        if let Some(entries) = self.inherited_readers.get_mut(subject as usize) {
            for entry in std::mem::take(entries) {
                if let Some(cache) = self.inherited.get_mut(entry as usize) {
                    cache.proved = false;
                }
            }
        }
    }

    /// Lists `cell` as reading `subject`, first dropping the list's retired cells where it
    /// reaches a power of two past `CELL_READERS_PRUNE`, amortized over the pushes that grew it.
    fn push_cell_reader(&mut self, subject: u32, cell: ChainCell) {
        let cells = &mut self.cell_readers[subject as usize];
        if cells.len() >= CELL_READERS_PRUNE && cells.len().is_power_of_two() {
            cells.retain(|cell| cell.holds());
        }
        cells.push(cell);
    }

    /// Retires every chain cell and gives every layout holder to retire: an event no subject
    /// names (a collection that may reuse a dead prototype's record, a shape compaction, a restore).
    fn retire_cells(&mut self) -> Retired {
        self.chain_cells.drain().for_each(|(_, cell)| {
            cell.retire();
        });
        self.cell_readers
            .iter_mut()
            .flat_map(std::mem::take)
            .for_each(|cell| {
                cell.retire();
            });
        Retired(self.layout_readers.take_all())
    }

    /// Clears every proof of `kind`; the subjects that recorded a reader of it keep the
    /// bit, which a later retirement clears with nothing left to clear.
    fn retire_kind(&mut self, kind: ProofKind) {
        self.proofs.retire(kind);
    }
}

/// How many times its entries a subject's inherited reader list may hold before it is
/// deduplicated (`Dependencies::prove_inherited`).
const INHERITED_READERS_SLACK: usize = 2;

/// The fact table's entries as a retirement sees them: 16-byte entries whose first word is
/// the tag, zero for an empty one (`vm::symbol_load_proof`). A retirement zeroes the tag of
/// each entry a subject's reader list names, so a later probe misses on its tag compare and
/// pays nothing for the retirement; an entry since reused for another fact is cleared as
/// well, which only costs that fact a walk.
#[derive(Clone, Copy)]
pub(crate) struct FactStore {
    entries: NonNull<[std::cell::Cell<u64>; 2]>,
    count: u32,
}

impl FactStore {
    /// The store whose `count` entries start at `entries`, which stay mapped for as long as
    /// the heap does.
    pub(crate) fn new(entries: NonNull<[std::cell::Cell<u64>; 2]>, count: u32) -> Self {
        Self { entries, count }
    }

    fn clear(self, entry: u32) {
        if entry < self.count {
            // SAFETY: `entry` is below the mapping's entry count (`new`).
            unsafe { (*self.entries.as_ptr().add(entry as usize))[0].set(0) };
        }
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
        // out, all on the heap's thread; neither keeps a reference across a call, as every
        // accessor here returns copies.
        unsafe { &*self.0.get() }
    }

    #[inline(always)]
    fn table_mut(&mut self) -> &mut Table {
        self.0.get_mut()
    }

    /// The held index-free chain proof, if any (`ProofKind::IndexFreeChain`).
    #[inline(always)]
    pub(crate) fn index_free_chain(&self) -> Option<IndexFreeChainProof> {
        self.table().proofs.index_free_chain
    }

    /// A subject for a newly watched prototype, and the watch its extras keep.
    pub(crate) fn watch(&mut self) -> Watch {
        let table = self.table_mut();
        let subject = match table.free.pop() {
            Some(subject) => subject,
            None => {
                table.readers.push(0);
                table.inherited_readers.push(Vec::new());
                table.fact_readers.push(Vec::new());
                table.cell_readers.push(Vec::new());
                (table.readers.len() - 1) as u32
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
        for subject in subjects {
            table.readers[*subject as usize] |= 1 << kind as u32;
        }
        proof(&mut table.proofs);
    }

    #[quench_macros::test_visible]
    /// The subject of a prototype that died: its proofs retire, and the subject is free.
    pub(crate) fn release(&mut self, subject: u32) {
        let table = self.table_mut();
        let held = table.retire(subject);
        table.fuses.forget(subject);
        table.free.push(subject);
        held.retire();
    }

    /// The bytes of the layouts code holds on this heap's subjects (`hold_layouts`).
    pub(crate) fn layout_hold_bytes(&self) -> usize {
        self.table().layout_readers.memory_bytes()
    }

    /// Retires every proof, for changes no subject names (a restored heap's prototypes).
    pub(crate) fn retire_all(&mut self) {
        let table = self.table_mut();
        for kind in PROOF_KINDS {
            table.retire_kind(kind);
        }
        table.readers.iter_mut().for_each(|readers| *readers = 0);
        table.inherited_readers.iter_mut().for_each(Vec::clear);
        table
            .inherited
            .iter_mut()
            .for_each(|cache| cache.proved = false);
        if let Some(store) = table.fact_store {
            table
                .fact_readers
                .iter_mut()
                .flat_map(std::mem::take)
                .for_each(|entry| store.clear(entry));
        }
        table.fuses.forget_all();
        table.retire_cells().retire();
    }

    #[quench_macros::test_visible]
    /// Retires every chain cell (`Table::retire_cells`), for an event no subject names: a
    /// collection that may let a dead prototype's record be reused, or a shape compaction,
    /// which renumbers the shapes proofs name.
    pub(crate) fn retire_cells(&mut self) {
        self.table_mut().retire_cells().retire();
    }

    /// The cell of the chain whose prototypes' subjects are `subjects`, nearest first: one
    /// that holds while none of them changes or dies (`ChainCell`). Every proof about one chain
    /// shares its cell; a cell for no prototype holds until an event no subject names.
    pub(crate) fn chain_cell(&self, subjects: &[u32]) -> ChainCell {
        // SAFETY: as `table`: no reference to the table is live across this call.
        let table = unsafe { &mut *self.0.get() };
        let key = (
            subjects.first().copied().unwrap_or(u32::MAX),
            subjects.len(),
        );
        if let Some(cell) = table
            .chain_cells
            .get(&key)
            .copied()
            .filter(|cell| cell.holds())
        {
            return cell;
        }
        let cell = ChainCell::new();
        for subject in subjects {
            table.push_cell_reader(*subject, cell);
        }
        table.chain_cells.insert(key, cell);
        cell
    }

    /// Makes `dependency` retire when one of `subjects` changes its layout or dies, or at an
    /// event no subject names (`retire_cells`); `false` where the reader table is full. A data
    /// dependency (`code_dependencies::new_dependency`) or compiled code (`code_dependencies::PrototypeChain`): it
    /// retires after the table is released (`Retired`).
    pub(crate) fn hold_layouts(
        &self,
        subjects: &[u32],
        dependency: &std::rc::Rc<dyn crate::code_dependencies::DependentCode>,
    ) -> bool {
        // SAFETY: as `table`: no reference to the table is live across this call.
        let table = unsafe { &mut *self.0.get() };
        subjects
            .iter()
            .all(|subject| table.layout_readers.subscribe(*subject, dependency))
    }

    /// A cell of its own that holds while none of `subjects`, prototypes of any relation,
    /// changes or dies: for a proof that read several objects' layouts, not one chain. With no
    /// subject, the shared cell of no chain (`chain_cell`), which an event no subject names
    /// retires.
    pub(crate) fn subjects_cell(&self, subjects: &[u32]) -> ChainCell {
        if subjects.is_empty() {
            return self.chain_cell(subjects);
        }
        // SAFETY: as `table`: no reference to the table is live across this call.
        let table = unsafe { &mut *self.0.get() };
        let cell = ChainCell::new();
        for subject in subjects {
            table.push_cell_reader(*subject, cell);
        }
        cell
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

    /// Pops the fuses this subject holds at `slot`: a write stores another value there.
    #[inline(always)]
    pub(crate) fn note_slot_write(&self, slot: usize) {
        if let Some((table, subject)) = self.0 {
            // SAFETY: as `retire`.
            unsafe { (*table.as_ref().get()).fuses.note_slot_write(subject, slot) };
        }
    }
}

#[cfg(test)]
mod tests;
