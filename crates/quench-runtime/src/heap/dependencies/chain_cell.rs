//! The validity cells of prototype chains: a proof made about a chain keeps the chain's cell,
//! which holds until a prototype of the chain changes (`Dependencies::chain_cell`).
use super::*;
use crate::code_dependencies::{self as deps, space};

/// A chain cell with the reader that retires it. The reader rests on each subject of the chain in the readers memo
/// (`space::CHAIN_CELL`), which holds it weakly, so the table keeps it alive here.
pub(super) struct CellHold {
    pub(super) cell: ChainCell,
    pub(super) reader: Rc<dyn DependentCode>,
}

impl CellHold {
    /// A cell that holds while none of `subjects` changes or dies. A cell the readers memo cannot hold (its reader
    /// table is full) retires at once, so no proof relies on it.
    pub(super) fn new(subjects: &[u32]) -> Self {
        let cell = ChainCell::new();
        let reader: Rc<dyn DependentCode> = Rc::new(CellReader(cell));
        if !subjects
            .iter()
            .all(|subject| deps::subscribe(space::CHAIN_CELL, *subject, &reader))
        {
            cell.retire();
        }
        Self { cell, reader }
    }
}

/// Retires its cell: a change to a subject of the cell's chain, or an event no subject names.
struct CellReader(ChainCell);

impl DependentCode for CellReader {
    fn is_published(&self) -> bool {
        self.0.holds()
    }

    fn retire(&self) {
        self.0.retire();
    }
}

/// A prototype chain's validity cell (as V8's prototype validity cells): it holds while every
/// prototype of one chain keeps the layout it had when the cell was made
/// (`Dependencies::chain_cell`), and retires for good at the first change to one of them, to
/// any one's death, or at an event no subject names (`Dependencies::retire_cells`). A proof
/// made about a chain keeps the chain's cell, so a change to a prototype retires only the
/// proofs whose chain holds it: a prototype built elsewhere leaves them standing.
///
/// A copy of plain words, so a proof held in a direct-mapped table keeps it as it kept an
/// epoch, and a use is one load and one compare: the cell's word still holds `id`. Words live
/// in a thread's slab (`CELL_SLAB`) that never frees them, so a cell outlives any table; a
/// retired word is reused under a new id, which no earlier cell names.
#[quench_macros::test_visible]
#[derive(Clone, Copy)]
pub(crate) struct ChainCell {
    word: &'static AtomicU64,
    id: u64,
}

impl ChainCell {
    /// Whether every prototype of the cell's chain keeps the layout it was made under.
    #[quench_macros::test_visible]
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn holds(self) -> bool {
        self.word.load(Ordering::Relaxed) == self.id
    }

    /// A new cell, holding until retired.
    pub(super) fn new() -> Self {
        let word = CELL_SLAB.try_with(|slab| {
            let mut free = slab.borrow_mut();
            if free.is_empty() {
                let chunk: &'static [AtomicU64] = (0..CELL_CHUNK)
                    .map(|_| AtomicU64::new(0))
                    .collect::<Vec<_>>()
                    .leak();
                free.extend(chunk.iter());
            }
            free.pop()
        });
        // A slab that cannot be reached (a thread exiting) gives a word of its own.
        let word: &'static AtomicU64 = match word {
            Ok(Some(word)) => word,
            _ => Box::leak(Box::new(AtomicU64::new(0))),
        };
        let id = NEXT_CELL_ID.fetch_add(1, Ordering::Relaxed);
        word.store(id, Ordering::Relaxed);
        Self { word, id }
    }

    /// Retires the cell, whose word then serves another; a retired cell stays retired. Whether
    /// it held.
    pub(super) fn retire(self) -> bool {
        let held = self.holds();
        if held {
            self.word.store(0, Ordering::Relaxed);
            // A slab gone with its thread only loses the word.
            let _ = CELL_SLAB.try_with(|slab| slab.borrow_mut().push(self.word));
        }
        held
    }
}

/// Cells are equal when they are one cell: ids are never reused.
impl PartialEq for ChainCell {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for ChainCell {}

impl std::fmt::Debug for ChainCell {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_tuple("ChainCell")
            .field(&self.id)
            .field(&self.holds())
            .finish()
    }
}

/// Words a slab allocates at once (`ChainCell::new`).
const CELL_CHUNK: usize = 256;

/// The next cell id: process-wide, so no cell of any table or thread repeats another's id.
static NEXT_CELL_ID: AtomicU64 = AtomicU64::new(1);

thread_local! {
    /// The words no holding cell names, for new cells (`ChainCell`).
    static CELL_SLAB: std::cell::RefCell<Vec<&'static AtomicU64>> = const { std::cell::RefCell::new(Vec::new()) };
}
