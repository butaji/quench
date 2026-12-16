//! The memo: one entry cell per block in one contiguous table, and one slot per block with
//! what the executor knows about it. A cell holds the code callers jump through; installing a
//! deeper depth or retiring one is a store into that cell, so callers never change.
//! Dependencies are facts a built code relied on; retiring a fact points every block that
//! depended on it back at its base code.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use crate::abi::{BlockId, Code};
use crate::depth::{Built, Cost};
use crate::ledger::Ledger;

/// A fact a built code depends on (a shape, a slot representation, a callee identity...),
/// named by the fact lattice that owns it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Dep(pub u32);

/// The word callers load. `repr(C)` so native code reads it at fixed offsets.
#[repr(C)]
pub struct EntryCell {
    /// The code entered at the block's start.
    pub code: Cell<Code>,
    /// Runs of the block since it was materialized.
    pub runs: Cell<u64>,
    /// The run count at which the next entry weighs (copied from the block's ledger).
    pub weigh_at: Cell<u64>,
}

impl EntryCell {
    fn cold(materialize: Code) -> Self {
        Self { code: Cell::new(materialize), runs: Cell::new(0), weigh_at: Cell::new(u64::MAX) }
    }

    /// Counts one run; true when this run is due to be weighed.
    #[inline(always)]
    pub fn enter(&self) -> bool {
        let runs = self.runs.get() + 1;
        self.runs.set(runs);
        runs == self.weigh_at.get()
    }
}

/// What the executor keeps per block besides its cell.
struct Slot {
    /// Depth-0 code and cost, once materialized.
    base: Option<(Code, Cost)>,
    /// Depth of the code in the cell (0 = base) and its cost.
    depth: u8,
    now: Option<Cost>,
    ledger: Ledger,
}

/// The entry table and slots of one program.
pub struct Memo {
    cells: Box<[EntryCell]>,
    slots: RefCell<Vec<Slot>>,
    dependents: RefCell<HashMap<Dep, Vec<BlockId>>>,
}

impl Memo {
    /// A memo for `blocks` blocks, every cell pointing at `materialize`.
    pub fn new(blocks: u32, materialize: Code) -> Self {
        let cells = (0..blocks).map(|_| EntryCell::cold(materialize)).collect();
        let slots = (0..blocks)
            .map(|_| Slot { base: None, depth: 0, now: None, ledger: Ledger::default() })
            .collect();
        Self { cells, slots: RefCell::new(slots), dependents: RefCell::default() }
    }

    #[inline(always)]
    pub fn cell(&self, block: BlockId) -> &EntryCell {
        &self.cells[block.0 as usize]
    }

    /// The cell of `block` without a bounds check: the transition path.
    ///
    /// # Safety
    /// `block` is a block of this program (below the count the memo was made with).
    #[inline(always)]
    pub unsafe fn cell_unchecked(&self, block: BlockId) -> &EntryCell {
        debug_assert!((block.0 as usize) < self.cells.len());
        // SAFETY: per the contract.
        unsafe { self.cells.get_unchecked(block.0 as usize) }
    }

    /// The table's base address, for native code that jumps through it.
    pub fn cells(&self) -> *const EntryCell {
        self.cells.as_ptr()
    }

    /// The base code of `block`, if materialized.
    pub fn base(&self, block: BlockId) -> Option<Code> {
        self.slots.borrow()[block.0 as usize].base.map(|(code, _)| code)
    }

    /// Installs `block`'s base code and arms its first weighing.
    pub fn install_base(&self, block: BlockId, built: Built) {
        let mut slots = self.slots.borrow_mut();
        let slot = &mut slots[block.0 as usize];
        slot.base = Some((built.code, built.cost));
        slot.now = Some(built.cost);
        slot.depth = 0;
        let cell = self.cell(block);
        cell.code.set(built.code);
        cell.weigh_at.set(slot.ledger.weigh_at());
    }

    /// Installs a deeper code for `block` and records its dependencies.
    pub fn install(&self, block: BlockId, depth: u8, built: Built) {
        let mut dependents = self.dependents.borrow_mut();
        for dep in &built.deps {
            dependents.entry(*dep).or_default().push(block);
        }
        let mut slots = self.slots.borrow_mut();
        let slot = &mut slots[block.0 as usize];
        slot.depth = depth;
        slot.now = Some(built.cost);
        self.cell(block).code.set(built.code);
    }

    /// The depth and cost of the code `block` runs now.
    pub fn current(&self, block: BlockId) -> (u8, Cost) {
        let slots = self.slots.borrow();
        let slot = &slots[block.0 as usize];
        (slot.depth, slot.now.expect("a weighed block is materialized"))
    }

    /// Runs `f` on `block`'s ledger and copies its next weighing into the cell.
    pub fn with_ledger<T>(&self, block: BlockId, f: impl FnOnce(&mut Ledger) -> T) -> T {
        let mut slots = self.slots.borrow_mut();
        let ledger = &mut slots[block.0 as usize].ledger;
        let result = f(ledger);
        self.cell(block).weigh_at.set(ledger.weigh_at());
        result
    }

    /// The fact `dep` no longer holds: every block built on it runs its base code again.
    pub fn retire(&self, dep: Dep) {
        let Some(blocks) = self.dependents.borrow_mut().remove(&dep) else { return };
        for block in blocks {
            self.rebase(block);
        }
    }

    fn rebase(&self, block: BlockId) {
        let mut slots = self.slots.borrow_mut();
        let slot = &mut slots[block.0 as usize];
        let Some((code, cost)) = slot.base else { return };
        slot.depth = 0;
        slot.now = Some(cost);
        let cell = self.cell(block);
        slot.ledger.rearm(cell.runs.get());
        cell.code.set(code);
        cell.weigh_at.set(slot.ledger.weigh_at());
    }
}
