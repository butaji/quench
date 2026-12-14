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
    /// Each block's successor blocks.
    pub(crate) targets: Vec<Vec<usize>>,
    /// How control reaches each of `targets`.
    pub(crate) kinds: Vec<Vec<ControlEdge>>,
}

impl Blocks {
    /// The blocks of a function of `len` instructions with control flow `successors`, split at
    /// the shared leaders (`Successors::leaders`).
    pub(crate) fn of(successors: &Successors, len: usize) -> Self {
        let leader = successors.leaders(len);
        let starts: Vec<usize> = leader.iter().filter(|&pc| pc < len).collect();
        let ranges: Vec<Range<usize>> = starts
            .iter()
            .enumerate()
            .map(|(block, &start)| start..starts.get(block + 1).copied().unwrap_or(len))
            .collect();
        let mut block_of = vec![0; len + 1];
        for (block, range) in ranges.iter().enumerate() {
            block_of[range.clone()].fill(block);
        }
        let edges_of = |range: &Range<usize>| -> (Vec<usize>, Vec<ControlEdge>) {
            successors
                .at(range.end - 1)
                .filter(|&(target, _)| target < len)
                .map(|(target, edge)| (block_of[target], edge))
                .unzip()
        };
        let (targets, kinds): (Vec<Vec<usize>>, Vec<Vec<ControlEdge>>) =
            ranges.iter().map(edges_of).unzip();
        Self {
            leaders: leader,
            block_of,
            ranges,
            targets,
            kinds,
        }
    }
}
