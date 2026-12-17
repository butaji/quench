//! Restrict the open operand fixpoint to the region that can supply proofs.
//! Guest execution still runs every row, including setup and output effects.
use super::{Blocks, Body, Demand};
use crate::bytecode::Op;
use crate::compile::liveness::RegisterSet;
use crate::staged::meaning_facts::reads_operator_operands;

/// The first required PC and exclusive block limit. Keep original block
/// numbers so the worklist, masks and induction all address the same facts.
#[derive(Clone, Copy)]
pub(super) struct Region {
    pub(super) start_pc: u32,
    pub(super) end_block: usize,
}

impl Region {
    fn discover(body: &Body<'_>) -> Option<Self> {
        let last = body.code.iter().copied().rposition(reads_operator_operands)?;
        let first_unused = body.blocks.block_of[last] + 1;
        Some(Self {
            start_pc: Self::entry(body).unwrap_or(0),
            end_block: closed_prefix(&body.blocks, first_unused),
        })
    }

    fn entry(body: &Body<'_>) -> Option<u32> {
        let Demand::ReactiveOperands(masks) = body.demand else {
            return None;
        };
        let first = body
            .code
            .iter()
            .copied()
            .position(reads_operator_operands)?;
        // An open solve has no callee summaries. A call's result is
        // already unknown. Keep any other producer whose output may
        // reach the region, including writes on just one incoming arm.
        let pc = body.code[..first]
            .iter()
            .rposition(|row| row.op() == Op::Call)?
            + 1;
        let live = masks.get(pc)?;
        for row in &body.code[..pc] {
            if row.op() != Op::Call
                && row.written_registers().any(|reg| {
                    reg.index() >= RegisterSet::BITS as usize || live.contains(reg.index())
                })
            {
                return None;
            }
        }
        single_entry(&body.blocks, pc).then_some(u32::try_from(pc).ok()?)
    }
}

/// Every setup path must flow forward to the entry block. A jump
/// bypassing the cut or a loop re-entering its block would require
/// the original transfer. Keep original PCs for proofs and induction.
fn single_entry(blocks: &Blocks, pc: usize) -> bool {
    let entry = blocks.block_of[pc];
    let (prefix, region) = blocks.targets.split_at(entry);
    prefix
        .iter()
        .enumerate()
        .all(|(from, edges)| !edges.is_empty() && edges.iter().all(|&to| from < to && to <= entry))
        && region.iter().flatten().all(|&to| to > entry)
}

/// A suffix with no operand readers may still supply the next iteration.
/// At each cut, the least target of *all* suffix edges must stay on its
/// side of the cut. This also admits loops entirely inside the suffix.
fn closed_prefix(blocks: &Blocks, first_unused: usize) -> usize {
    let mut end = blocks.targets.len();
    let mut least = end;
    for from in (first_unused..end).rev() {
        for &to in &blocks.targets[from] {
            least = least.min(to);
        }
        if least >= from {
            end = from;
        }
    }
    end
}

impl Body<'_> {
    pub(in crate::staged) fn select_operand_region(&mut self) {
        self.operand_region = Region::discover(self);
    }
}
