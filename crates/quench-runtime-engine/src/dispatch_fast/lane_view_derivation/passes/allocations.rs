//! Select a placed row once, while the view is still a draft. Only unconditional
//! proofs reach this pass, so the finished view needs no alternate allocation rows.
use super::*;
use crate::dispatch_fast::lane_frame::{FLAG_ACTIVATION_FRAME, FLAG_STATIC_DATA};
use crate::dispatch_fast::rewrite;
use quench_runtime::staged::lifetime::Placement;

fn allocation_row(op: quench_runtime::bytecode::Op, placement: Placement) -> Option<LaneRow> {
    use quench_runtime::bytecode::{OBJECT_LITERAL_ROW, OBJECT_PAIR, OBJECT_ROW};
    macro_rules! row {
        ($op:expr) => {
            match placement {
                Placement::Collector => lane_row!(generated_row; $op as u16, ACC_NONE, FLAG_UNREAD),
                Placement::ActivationFrame => lane_row!(generated_row; $op as u16, ACC_NONE, FLAG_ACTIVATION_FRAME),
                Placement::StaticData => lane_row!(generated_row; $op as u16, ACC_NONE, FLAG_STATIC_DATA),
            }
        };
    }
    if op == OBJECT_ROW {
        Some(row!(OBJECT_ROW))
    } else if op == OBJECT_PAIR {
        Some(row!(OBJECT_PAIR))
    } else if op == OBJECT_LITERAL_ROW {
        Some(row!(OBJECT_LITERAL_ROW))
    } else {
        None
    }
}

impl Lane<'_, '_> {
    pub(in crate::dispatch_fast::lane_view_derivation) fn specialize_allocations(
        &mut self,
        sites: impl Iterator<Item = (usize, Placement)>,
    ) {
        for (pc, placement) in sites {
            let instruction = self.facts.decoded[pc];
            if instruction.result_flags() != 0 || instruction.writes_current_this() {
                continue;
            }
            let op = instruction.op();
            let record = &mut self.scanned.records[pc];
            if let Some(generic) = allocation_row(op, Placement::Collector)
                && record.kind() == generic.kind()
                && let Some(row) = allocation_row(op, placement)
            {
                rewrite::draft(record, row, rewrite::Rule::Quicken);
            }
        }
    }
}
