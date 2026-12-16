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
    /// Every pc's successors, listed once for all the passes over the blocks.
    pub(super) successors: super::super::Successors,
}

impl BasicBlocks {
    pub(super) fn of(function: &Function, decoded: &[WideInstruction]) -> Self {
        let successors = super::super::Successors::of(function, decoded);
        let starts = successors.leaders(decoded.len()).iter().collect();
        Self { starts, successors }
    }

    /// The block starting at `pc`, if one does.
    pub(super) fn at(&self, pc: usize) -> Option<usize> {
        self.starts.binary_search(&pc).ok()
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
