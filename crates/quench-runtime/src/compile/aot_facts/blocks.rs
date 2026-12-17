//! The basic blocks of a function: the runs of PCs its register dataflow visits as units.

use crate::bytecode::{ControlEdge, Successors};
use std::ops::Range;

/// A function's basic blocks, each a run of PCs entered at its first and left after its last.
pub(crate) struct Blocks {
    /// Block boundaries, including the end sentinel when the last instruction ends a block.
    pub(crate) leaders: crate::bitset::BitSet,
    /// The block containing each pc, with an unused slot for the end of code.
    pub(crate) block_of: Vec<usize>,
    /// The PCs of each block.
    pub(crate) ranges: Vec<Range<usize>>,
    rows: Vec<Row>,
    targets: Vec<usize>,
    catches: usize,
}

/// Successors emits ordinary edges before handler edges. The boundary
/// represents every edge kind, including parallel edges to the same block.
/// Only rows with a handler suffix own a slot in the solver's catch store.
#[derive(Default)]
struct Row {
    start: usize,
    ordinary_end: usize,
    catch: Option<std::num::NonZeroUsize>,
}

impl Blocks {
    /// The blocks of a function of `len` instructions with control flow `successors`, split at
    /// the shared leaders (`Successors::leaders`).
    pub(crate) fn of(successors: &Successors, len: usize) -> Self {
        let leader = successors.leaders(len);
        let mut ranges = Vec::new();
        let mut block_of = vec![0; len + 1];
        let mut start = 0;
        for end in leader.iter().skip(1).filter(|&pc| pc < len).chain([len]) {
            if start < end {
                block_of[start..end].fill(ranges.len());
                ranges.push(start..end);
            }
            start = end;
        }
        let mut blocks = Self {
            leaders: leader,
            block_of,
            rows: Vec::with_capacity(ranges.len() + 1),
            targets: Vec::with_capacity(ranges.len()),
            ranges,
            catches: 0,
        };
        for block in 0..blocks.ranges.len() {
            let pc = blocks.ranges[block].end - 1;
            blocks.push(successors.at(pc).filter(|&(target, _)| target < len));
        }
        blocks.rows.push(Row {
            start: blocks.targets.len(),
            ..Row::default()
        });
        blocks
    }

    fn push(&mut self, edges: impl Iterator<Item = (usize, ControlEdge)>) {
        let start = self.targets.len();
        let mut ordinary_end = start;
        for (pc, kind) in edges {
            match kind {
                ControlEdge::Normal => {
                    debug_assert_eq!(ordinary_end, self.targets.len());
                    ordinary_end += 1;
                }
                ControlEdge::Handler => {}
            }
            self.targets.push(self.block_of[pc]);
        }
        let catch = (ordinary_end < self.targets.len()).then(|| {
            self.catches += 1;
            std::num::NonZeroUsize::new(self.catches).unwrap()
        });
        self.rows.push(Row {
            start,
            ordinary_end,
            catch,
        });
    }

    pub(crate) fn targets(&self, block: usize) -> &[usize] {
        &self.targets[self.rows[block].start..self.rows[block + 1].start]
    }

    pub(crate) fn successors(&self) -> impl Iterator<Item = &[usize]> {
        self.rows
            .windows(2)
            .map(|pair| &self.targets[pair[0].start..pair[1].start])
    }

    pub(crate) fn normal(&self, block: usize) -> &[usize] {
        let row = &self.rows[block];
        &self.targets[row.start..row.ordinary_end]
    }

    pub(crate) fn handlers(&self, block: usize) -> &[usize] {
        &self.targets[self.rows[block].ordinary_end..self.rows[block + 1].start]
    }

    pub(crate) fn catch_count(&self) -> usize {
        self.catches
    }

    pub(crate) fn catch_index(&self, block: usize) -> Option<usize> {
        self.rows[block].catch.map(|id| id.get() - 1)
    }

    pub(crate) fn kind(&self, block: usize, index: usize) -> ControlEdge {
        let row = &self.rows[block];
        if index < row.ordinary_end - row.start {
            ControlEdge::Normal
        } else {
            ControlEdge::Handler
        }
    }

    pub(crate) fn edges(&self, block: usize) -> impl Iterator<Item = (usize, ControlEdge)> {
        self.normal(block)
            .iter()
            .map(|&to| (to, ControlEdge::Normal))
            .chain(
                self.handlers(block)
                    .iter()
                    .map(|&to| (to, ControlEdge::Handler)),
            )
    }
}
