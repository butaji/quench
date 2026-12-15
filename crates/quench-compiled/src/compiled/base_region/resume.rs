//! Resume stubs: where a run that left the region's PC (a Cranelift body's guard, say) re-enters
//! its stencil code. A stub is the entry rows for the webs live at its PC (each pinned register
//! loaded and checked from its frame slot, as at the header) and a jump to the first row of the PC's
//! instruction (of a stitched program, `Layout::origins`);
//! the table names each stub's code offset, and the resume thunk (`entry_resume`) calls it
//! through the shared entry ABI, so a register that holds no Number there leaves with
//! `LaneExit::Entry` and the interpreter resumes at the PC.

use super::link::Target;
use super::arg_facts::ArgFacts;
use super::*;
#[allow(unused_imports)]
use crate::compiled_ext_traits::*;
use crate::compiled::Refusal;
use quench_bjit::HOLES;

pub use quench_runtime::vm::engine_types::ResumeTable;

/// A code offset as the table keeps it.
fn offset_word(offset: usize) -> Result<u32, Refusal> {
    u32::try_from(offset).map_err(|_| Refusal::Layout)
}

#[quench_macros::ext(ResumeTableOps1)]
impl ResumeTable {
    /// The table of `stubs`, whose first rows `jumps` name, over the code `offsets` of the rows.
    pub fn of(
        thunk: usize,
        stubs: &[Stub],
        jumps: &[Jump],
        offsets: &[usize],
    ) -> Result<Self, Refusal> {
        let entries = stubs
            .iter()
            .zip(jumps)
            .map(|(stub, jump)| Ok((stub.pc, offset_word(offsets[jump.first])?)));
        let (pcs, offsets): (Vec<u32>, Vec<u32>) = entries
            .collect::<Result<Vec<_>, Refusal>>()?
            .into_iter()
            .unzip();
        debug_assert!(
            pcs.windows(2).all(|pair| pair[0] < pair[1]),
            "stubs are in PC order"
        );
        Ok(Self {
            thunk: offset_word(thunk)?,
            pcs: pcs.into(),
            offsets: offsets.into(),
        })
    }

    /// The table of a region with no stubs (Cranelift code).
    pub fn empty() -> Self {
        Self {
            thunk: 0,
            pcs: Box::default(),
            offsets: Box::default(),
        }
    }

    /// The code offset of the resume thunk.
    pub fn thunk(&self) -> usize {
        self.thunk as usize
    }

    /// The code offset of the stub that re-enters at `pc`.
    pub fn stub(&self, pc: u32) -> Option<usize> {
        self.pcs
            .binary_search(&pc)
            .ok()
            .map(|at| self.offsets[at] as usize)
    }

    /// The PCs a stub re-enters at, ascending.
    #[cfg(all(feature = "test-support", target_arch = "x86_64"))]
    pub fn pcs(&self) -> &[u32] {
        &self.pcs
    }
}

/// The entry rows of one PC's resume stub.
pub struct Stub {
    pub pc: u32,
    rows: Vec<EntryRow>,
    /// The row the stub's jump lands on: the PC's first row.
    target: usize,
}

impl Stub {
    /// The hole values of the stub's rows, its jump last.
    pub fn holes(&self) -> impl Iterator<Item = [u64; HOLES]> + '_ {
        self.rows.iter().map(|row| row.holes).chain([[0; HOLES]])
    }

    /// The exits of the stub's rows, then none for its jump, where a declared test's miss goes to `failed`.
    pub fn exits(&self, failed: usize) -> impl Iterator<Item = Vec<Target>> + '_ {
        self.rows
            .iter()
            .map(move |row| row.exits(failed))
            .chain([Vec::new()])
    }
}

/// A stub's rows in the chain: its first row, its jump and the row the jump lands on.
pub struct Jump {
    pub first: usize,
    pub row: usize,
    pub target: usize,
}

/// A stub for each caller PC of a loop region that has a row of its own, ascending: not one a tile
/// covers (its first row's instruction is run with it, so the interpreter takes the PC), nor one
/// control never reaches. `first` is the index of the body's first row and `starts` the index of
/// each row's first part among the body's.
pub fn resume_stubs(
    layout: &Layout,
    planned: &[Planned],
    (first, starts): (usize, &[usize]),
) -> Result<Vec<Stub>, Refusal> {
    layout
        .entries
        .iter()
        .filter(|&&(_, row)| {
            !planned[row as usize].stencil.code.is_empty() || !planned[row as usize].pre.is_empty()
        })
        // A row a body-established receiver proof reaches stands on the access that proved it, which a resume skips.
        // An entry-seeded proof is re-established by `entry_rows`, which runs every declared guard (`layout.guards`).
        .filter(|&&(_, row)| !layout.relies.contains(row as usize))
        .map(|&(pc, row)| {
            let rows = entry_rows(
                layout,
                &layout.webs.live_at(&layout.span, row),
                row as usize,
                ArgFacts::UNKNOWN,
            )?;
            Ok(Stub {
                pc,
                rows,
                target: first + starts[row as usize],
            })
        })
        .collect()
}

/// Appends the rows of `stubs` to `rows`, each failed guard taking row `failed` (the failed
/// entry's leave) and each stub ending in `jump`; the rows' holes are `holes` from the first
/// row appended.
pub fn place_stubs<'a>(
    rows: &mut Vec<Placed<'a>>,
    stubs: &'a [Stub],
    jump: &'a Stencil,
    holes: &'a [[u64; HOLES]],
    failed: usize,
) -> Vec<Jump> {
    let mut hole = rows.len();
    let mut jumps = Vec::with_capacity(stubs.len());
    for stub in stubs {
        let first = rows.len();
        for row in &stub.rows {
            rows.push(Placed {
                stencil: row.stencil,
                hole: &holes[hole],
                taken: row.taken(failed),
                cold: false,
            });
            hole += 1;
        }
        rows.push(Placed {
            stencil: jump,
            hole: &holes[hole],
            taken: None,
            cold: false,
        });
        hole += 1;
        jumps.push(Jump {
            first,
            row: rows.len() - 1,
            target: stub.target,
        });
    }
    jumps
}

