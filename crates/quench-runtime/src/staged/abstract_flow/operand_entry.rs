//! Restrict the open operand fixpoint to the region that can supply proofs.
//! Guest execution still runs every setup row, including all call effects.
use super::{Blocks, Body, Demand};
use crate::bytecode::Op;
use crate::compile::liveness::RegisterSet;
use crate::staged::meaning_facts::reads_operator_operands;

/// A single entry into the demanded region, with no known input required.
#[derive(Clone, Copy)]
pub(super) struct Entry(u32);

impl Entry {
    pub(super) fn pc(self) -> u32 {
        self.0
    }

    fn discover(body: &Body<'_>) -> Option<Self> {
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
        single_entry(&body.blocks, pc).then_some(Self(u32::try_from(pc).ok()?))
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

impl Body<'_> {
    pub(in crate::staged) fn select_operand_entry(&mut self) {
        self.operand_entry = Entry::discover(self);
    }
}
