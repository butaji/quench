//! The values a realm's global scope offers by name, held as constants by the code that read
//! them: a Stable fact (`typed_ir::BindingTime::Stable`) per global cell, retired when that
//! cell is written.
//!
//! A global object that code read a constant from keeps a table (`Object::global_values_table`)
//! whose cells are its own slots and the global lexical bindings of its realm, by their index.
//! Each cell's constancy only rises (`Constancy`): code folds a cell's value while it is not
//! `Mutable`, so a binding written in a loop stops being folded after its second write rather
//! than retiring code at every write. Every change of a slot's value is a slot write
//! (`Object::note_value_write`): an assignment, a redefinition, a delete (which writes the
//! hole). A layout change keeps each remaining property in its slot (an add appends, a delete
//! leaves a hole or drops the last slot, a dictionary keeps the indices), so it retires
//! nothing; a lexical declaration that may shadow a property retires every slot's holders
//! (`note_global_shadowed`), and a lexical binding's assignment its own (`Vm::bind_global_lexical`).
//! The code holding a cell therefore checks nothing per read. Guest heaps and their native
//! publications are thread-confined, as `prototype_values` is.
//!
//! Code that stores to a slot, or reads its `typeof`, holds the global object's layout instead
//! (`GlobalLayoutFact`): the slot stays a data property at its index until the object's shape,
//! integrity or prototype use changes (`Object::note_global_layout_change`) or a lexical
//! declaration shadows the name (`note_global_shadowed`), either of which retires it.

use crate::heap::ExtrasRead;
use crate::code_dependencies::{self as deps, space};
use quench_rows::{Dep, Stamp};
use crate::heap::element_arena::ElementArena;
use crate::heap::extras_arena::ExtrasArena;

/// How often a global cell was written since it was created: written at most once, its value
/// is folded under a dependency; written again, it is read at run time from then on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Constancy {
    #[default]
    Unwritten,
    WrittenOnce,
    Mutable,
}

impl Constancy {
    fn rise(self) -> Self {
        match self {
            Self::Unwritten => Self::WrittenOnce,
            _ => Self::Mutable,
        }
    }
}

/// A cell of a global table: an own slot of the global object, or the index of a global
/// lexical binding of its realm (never removed while the realm is active).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum GlobalCell {
    Slot(u32),
    Binding(u32),
}

/// The Stable fact code took by folding a global cell's value: the cell of `table`, as it
/// stood when the code read it (its constancy and the table's shadowing epoch), which its
/// publication revalidates before it subscribes (`record_global_value`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct GlobalFact {
    pub(crate) table: u32,
    pub(crate) cell: GlobalCell,
    constancy: Constancy,
    epoch: u32,
}

/// The Stable fact code took by holding the layout of the global object of `table`: every
/// own property where its slot was when the code was compiled. Its publication revalidates it
/// before it subscribes (`record_global_layout`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct GlobalLayoutFact {
    pub(crate) table: u32,
    epoch: u32,
}

/// One kind of cell of a table: who holds each, and how often each was written.
#[derive(Default)]
struct Cells {
    constancy: Vec<Constancy>,
}

impl Cells {
    fn constancy(&self, index: u32) -> Constancy {
        self.constancy
            .get(index as usize)
            .copied()
            .unwrap_or_default()
    }

    /// Whether the write retired code that held the cell, of `space` (`cell_space`).
    fn note_write(&mut self, index: u32, space: quench_rows::Space) -> bool {
        let index_usize = index as usize;
        if self.constancy.len() <= index_usize {
            self.constancy.resize(index_usize + 1, Constancy::Unwritten);
        }
        self.constancy[index_usize] = self.constancy[index_usize].rise();
        deps::retire(space, index)
    }
}

#[derive(Default)]
struct Table {
    slots: Cells,
    bindings: Cells,
    /// Advanced by each lexical declaration that may shadow a slot's property.
    epoch: u32,
    /// The code that holds the global object's layout, and how often that layout changed or
    /// was shadowed.
    layout_epoch: u32,
}

/// The reader space of `cell`'s value: its index is the owner.
fn cell_space(cell: GlobalCell) -> quench_rows::Space {
    match cell {
        GlobalCell::Slot(_) => space::GLOBAL_SLOT,
        GlobalCell::Binding(_) => space::GLOBAL_BINDING,
    }
}

impl Table {
    fn cells(&mut self, cell: GlobalCell) -> (&mut Cells, u32) {
        match cell {
            GlobalCell::Slot(slot) => (&mut self.slots, slot),
            GlobalCell::Binding(index) => (&mut self.bindings, index),
        }
    }
}

thread_local! {
    /// Every global table of this thread, by its id less one (`Object::global_values_table`).
    static TABLES: std::cell::RefCell<Vec<Table>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn with_table<T>(table: u32, work: impl FnOnce(&mut Table) -> T) -> Option<T> {
    // Retiring drops code, which never writes a global cell, so the tables are not reentered.
    TABLES.with(|tables| {
        tables
            .borrow_mut()
            .get_mut(table.checked_sub(1)? as usize)
            .map(work)
    })
}

/// A new table's id, never zero.
#[quench_macros::test_visible]
pub(crate) fn new_table() -> u32 {
    TABLES.with(|tables| {
        let mut tables = tables.borrow_mut();
        tables.push(Table::default());
        u32::try_from(tables.len()).expect("global tables fit u32")
    })
}

/// The fact code takes by folding `cell` of `table` now; `None` once the cell is `Mutable`.
pub fn global_value_fact(table: u32, cell: GlobalCell) -> Option<GlobalFact> {
    with_table(table, |held| {
        let epoch = held.epoch;
        let (cells, index) = held.cells(cell);
        let constancy = cells.constancy(index);
        (constancy != Constancy::Mutable).then_some(GlobalFact {
            table,
            cell,
            constancy,
            epoch,
        })
    })
    .flatten()
}

/// The stamp that retires the code holding `fact`'s cell when the cell is written or a declaration shadows its slot;
/// `None` where the cell changed since the fact was taken.
pub fn record_global_value(fact: GlobalFact) -> Option<Stamp> {
    with_table(fact.table, |held| {
        let epoch = held.epoch;
        let (cells, index) = held.cells(fact.cell);
        (epoch == fact.epoch && cells.constancy(index) == fact.constancy)
            .then(|| deps::current_stamp(Dep::owner(cell_space(fact.cell), index)))
    })
    .flatten()
}

/// `cell` of `table` was written: its constancy rises and the code holding it retires.
pub fn note_global_write(table: u32, cell: GlobalCell) {
    with_table(table, |held| {
        let (cells, index) = held.cells(cell);
        cells.note_write(index, cell_space(cell));
    });
}

/// A global lexical declaration may shadow a property of the global object of `table`: every
/// slot's holders retire.
pub fn note_global_shadowed(table: u32) {
    with_table(table, |held| {
        held.epoch = held.epoch.wrapping_add(1);
        deps::reset(space::GLOBAL_SLOT);
        held.layout_epoch = held.layout_epoch.wrapping_add(1);
        deps::retire(space::GLOBAL_LAYOUT, table);
    });
}

/// The global object of `table` is discarded, or its realm's global lexical state is: every cell and the layout
/// retire, as a shadowing declaration retires the slots and the layout (`note_global_shadowed`), and the bindings too.
pub fn note_global_reset(table: u32) {
    with_table(table, |held| {
        held.epoch = held.epoch.wrapping_add(1);
        held.layout_epoch = held.layout_epoch.wrapping_add(1);
        deps::reset(space::GLOBAL_SLOT);
        deps::reset(space::GLOBAL_BINDING);
        deps::retire(space::GLOBAL_LAYOUT, table);
    });
}

/// The fact code takes by holding the layout of `table`'s global object now.
pub fn global_layout_fact(table: u32) -> Option<GlobalLayoutFact> {
    with_table(table, |held| GlobalLayoutFact {
        table,
        epoch: held.layout_epoch,
    })
}

/// The stamp that retires the code holding the layout `fact` names when it changes or a declaration shadows a name;
/// `None` where it changed since the fact was taken.
pub fn record_global_layout(fact: GlobalLayoutFact) -> Option<Stamp> {
    with_table(fact.table, |held| {
        (held.layout_epoch == fact.epoch)
            .then(|| deps::current_stamp(Dep::owner(space::GLOBAL_LAYOUT, fact.table)))
    })
    .flatten()
}

/// The layout of the global object of `table` changed: its holders retire.
fn note_global_layout(table: u32) {
    with_table(table, |held| {
        held.layout_epoch = held.layout_epoch.wrapping_add(1);
        deps::retire(space::GLOBAL_LAYOUT, table);
    });
}

/// What a global object's extras keep of its table: its id, and the slots and lexical bindings
/// known `Mutable`, which hold no fact, so their writes notify nothing (a cell's constancy never falls).
#[derive(Clone, Debug, Default)]
pub(super) struct GlobalValues {
    table: u32,
    mutable: Vec<u64>,
    mutable_bindings: Vec<u64>,
}

impl GlobalValues {
    fn new() -> Box<Self> {
        Box::new(Self {
            table: new_table(),
            ..Self::default()
        })
    }

    /// Notes a write to slot `slot`, skipped for a slot known `Mutable`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn note_slot_write(&mut self, slot: usize) {
        if !known_mutable(&self.mutable, slot) {
            note_new_write(self.table, GlobalCell::Slot(slot as u32), &mut self.mutable);
        }
    }

    /// Notes a write to the lexical binding at `index`, skipped for a binding known `Mutable`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn note_binding_write(&mut self, index: u32) {
        if !known_mutable(&self.mutable_bindings, index as usize) {
            note_new_write(
                self.table,
                GlobalCell::Binding(index),
                &mut self.mutable_bindings,
            );
        }
    }
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn known_mutable(bits: &[u64], index: usize) -> bool {
    let (word, bit) = (
        index / u64::BITS as usize,
        1 << (index % u64::BITS as usize),
    );
    bits.get(word).is_some_and(|bits| bits & bit != 0)
}

/// Notes a write to `cell` of `table`, marking it in `mutable` once it holds no fact.
#[inline(never)]
fn note_new_write(table: u32, cell: GlobalCell, mutable: &mut Vec<u64>) {
    note_global_write(table, cell);
    if global_value_fact(table, cell).is_none() {
        let (GlobalCell::Slot(index) | GlobalCell::Binding(index)) = cell;
        let index = index as usize;
        let word = index / u64::BITS as usize;
        mutable.resize(mutable.len().max(word + 1), 0);
        mutable[word] |= 1 << (index % u64::BITS as usize);
    }
}

impl super::Object {
    /// This global object's table (`global_values`), made on first use.
    pub(crate) fn global_values_table(&mut self, extras: &mut ExtrasArena, elements: &mut ElementArena) -> u32 {
        self.mark_element_fact(extras, elements, super::ElementFacts::OBSERVED_VALUES);
        self.rare_mut(extras, elements)
            .global_values
            .get_or_insert_with(GlobalValues::new)
            .table
    }

    /// A write to the global lexical binding at `index` of the realm whose global object this is.
    /// The first write makes the table, so a binding's constancy counts every write from its
    /// declaration whenever code first reads it (`global_value_fact`); a binding known `Mutable`
    /// notes nothing.
    #[inline]
    pub(crate) fn note_global_binding_write(&mut self, extras: &mut ExtrasArena, elements: &mut ElementArena, index: u32) {
        self.mark_element_fact(extras, elements, super::ElementFacts::OBSERVED_VALUES);
        self.rare_mut(extras, elements)
            .global_values
            .get_or_insert_with(GlobalValues::new)
            .note_binding_write(index);
    }

    /// The table code that read this global object's values made, if any.
    #[inline]
    pub(crate) fn global_values(&self, extras: &impl ExtrasRead) -> Option<u32> {
        self.rare(extras)?
            .global_values
            .as_ref()
            .map(|values| values.table)
    }

    /// A change of this object's shape, integrity or prototype use: where it is a global object
    /// by name, the code that holds its layout retires.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn note_global_layout_change(&self, extras: &impl ExtrasRead) {
        if let Some(table) = self.global_values(extras) {
            note_global_layout(table);
        }
    }

    /// Whether code holds what this object's slots hold, so a raw store that skips
    /// `note_value_write` must not write them: a prototype's or a read global object's.
    pub(crate) fn observes_value_writes(&self, extras: &impl ExtrasRead) -> bool {
        self.holds_constant_mark()
            || self.element_facts(extras).has(super::ElementFacts::OBSERVED_VALUES)
    }

    /// A write to slot `slot` of this object: what it offers its inheritors, or as a global
    /// object by name, may change.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn note_value_write(&mut self, extras: &mut ExtrasArena, slot: usize) {
        self.note_constant_write();
        if self.was_used_as_prototype(extras) {
            super::prototype_values::retire(self.exact_shape());
            if let Some(rare) = self.rare(extras) {
                rare.watch.note_slot_write(slot);
            }
        }
        if let Some(values) = self
            .rare_existing_mut(extras)
            .and_then(|rare| rare.global_values.as_mut())
        {
            values.note_slot_write(slot);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code_dependencies::{DependentCode, PublishedCode, subscribe_stamps};
    use std::rc::Rc;

    fn published() -> (Rc<PublishedCode<()>>, Rc<dyn DependentCode>) {
        let code = Rc::new(PublishedCode::new(()));
        let reader: Rc<dyn DependentCode> = code.clone();
        (code, reader)
    }

    fn subscribe_value(fact: GlobalFact, code: &Rc<dyn DependentCode>) -> bool {
        record_global_value(fact).is_some_and(|stamp| subscribe_stamps(&[stamp], code))
    }

    fn subscribe_layout(fact: GlobalLayoutFact, code: &Rc<dyn DependentCode>) -> bool {
        record_global_layout(fact).is_some_and(|stamp| subscribe_stamps(&[stamp], code))
    }

    #[test]
    fn a_cell_retires_its_holders_on_write_and_folds_until_its_second_write() {
        let table = new_table();
        let slot = GlobalCell::Slot(3);
        let fact = global_value_fact(table, slot).unwrap();
        let (code, reader) = published();
        assert!(subscribe_value(fact, &reader));
        let (other, other_reader) = published();
        assert!(subscribe_value(
            global_value_fact(table, GlobalCell::Binding(3)).unwrap(),
            &other_reader
        ));
        note_global_write(table, slot);
        assert!(!code.is_published(), "a write retires the cell's holders");
        assert!(
            other.is_published(),
            "a binding of the same index is another cell"
        );
        assert!(
            !subscribe_value(fact, &published().1),
            "a fact taken before the write is stale"
        );
        let once = global_value_fact(table, slot).expect("written once, still folded");
        note_global_write(table, slot);
        assert!(
            global_value_fact(table, slot).is_none(),
            "written twice, read at run time"
        );
        assert!(!subscribe_value(once, &published().1));
    }

    #[test]
    fn a_layout_change_or_shadowing_retires_the_layout_holders_and_stales_older_facts() {
        let table = new_table();
        let fact = global_layout_fact(table).unwrap();
        let (code, reader) = published();
        assert!(subscribe_layout(fact, &reader));
        note_global_layout(table);
        assert!(!code.is_published(), "a layout change retires its holders");
        assert!(
            !subscribe_layout(fact, &published().1),
            "a fact taken before the change is stale"
        );
        let fact = global_layout_fact(table).unwrap();
        let (shadowed, shadowed_reader) = published();
        assert!(subscribe_layout(fact, &shadowed_reader));
        note_global_shadowed(table);
        assert!(
            !shadowed.is_published(),
            "a declaration that may shadow a name retires the layout holders"
        );
        assert!(global_layout_fact(table).is_some_and(|taken| taken != fact));
    }

    #[test]
    fn shadowing_retires_every_slot_holder_but_no_binding_holder() {
        let table = new_table();
        let (slot_code, slot_reader) = published();
        let (binding_code, binding_reader) = published();
        let slot_fact = global_value_fact(table, GlobalCell::Slot(0)).unwrap();
        assert!(subscribe_value(slot_fact, &slot_reader));
        assert!(subscribe_value(
            global_value_fact(table, GlobalCell::Binding(0)).unwrap(),
            &binding_reader
        ));
        note_global_shadowed(table);
        assert!(!slot_code.is_published());
        assert!(binding_code.is_published());
        assert!(
            !subscribe_value(slot_fact, &published().1),
            "the declaration shadows what the slot holds"
        );
        assert!(
            global_value_fact(table, GlobalCell::Slot(0)).is_some(),
            "a declaration writes no slot value"
        );
    }
}
