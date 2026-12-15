//! The basic blocks of a function's control flow, which the definite-initialization sweep walks.

use super::super::{ControlEdge, Function, WideInstruction};

/// The basic blocks of a function's decoded code. A block starts at the entry, at every
/// successor other than an instruction's own sole fall-through, and after every instruction
/// that does not only fall through, so control enters a block only at its start and the
/// states inside it are the forward walk from there.
pub(crate) struct BasicBlocks {
    /// The first pc of each block, ascending; the entry is block 0. The function's end, a join point
    /// no instruction follows, is the last block, with no instruction to walk.
    pub(super) starts: Vec<usize>,
    /// The block starting at each pc, with one entry past the end for the function's end.
    block_at: Vec<Option<u32>>,
    /// Every pc's successors, listed once for all the passes over the blocks.
    pub(super) successors: super::super::Successors,
}

impl BasicBlocks {
    pub(super) fn of(function: &Function, decoded: &[WideInstruction]) -> Self {
        let successors = super::super::Successors::of(function, decoded);
        let end = decoded.len();
        let leader = successors.leaders(end);
        let mut starts = Vec::new();
        let mut block_at = vec![None; end + 1];
        for pc in leader.iter() {
            block_at[pc] = Some(starts.len() as u32);
            starts.push(pc);
        }
        Self {
            starts,
            block_at,
            successors,
        }
    }

    pub(super) fn at(&self, pc: usize) -> Option<usize> {
        self.block_at
            .get(pc)
            .copied()
            .flatten()
            .map(|block| block as usize)
    }

    /// Whether a handler can interrupt the instruction at `pc`: only then are the states it
    /// passes through (`abrupt`) read, so only then are they gathered.
    pub(super) fn interruptible(&self, pc: usize) -> bool {
        self.successors
            .at(pc)
            .any(|(_, edge)| edge == ControlEdge::Handler)
    }

    /// Whether control from `pc` to `successor` stays inside `pc`'s block.
    pub(super) fn continues(&self, pc: usize, successor: usize, edge: ControlEdge) -> bool {
        successor == pc + 1 && edge == ControlEdge::Normal && self.at(successor).is_none()
    }
}
