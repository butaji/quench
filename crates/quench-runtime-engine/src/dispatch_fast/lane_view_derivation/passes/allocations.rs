//! The placed forms of object allocation records. Each allocating record of a view takes the form its site's placement
//! names, read once here at derivation; the view keeps the forms, so `Vm::retire_placements` re-forms the record from them.
use super::*;
use crate::dispatch_fast::rewrite;
use quench_runtime::staged::lifetime::Placed;
use quench_runtime::vm::allocation_forms::AllocationForms;
use crate::dispatch_fast::lane_frame::FLAG_PLACED;

/// The forms of opcode `$op`'s row (its object allocation): the collector's generic row, then the placed row. The placed
/// row is selected by form only; its placement's action is the record's proof (`LaneView::placed_at`).
macro_rules! forms_of {
    ($op:expr) => {
        AllocationForms {
            collector: lane_row!(generated_row; $op as u16, ACC_NONE, FLAG_UNREAD, false),
            placed: lane_row!(generated_row; $op as u16, ACC_NONE, FLAG_PLACED, false),
        }
    };
}

/// The forms of the object allocation opcode `op` (`MakeObject`, `MakeObject2`, `MakeObjectLiteral`), `None` for any other.
fn allocation_forms_of(op: quench_runtime::bytecode::Op) -> Option<AllocationForms> {
    use quench_runtime::bytecode::{OBJECT_LITERAL_ROW, OBJECT_PAIR, OBJECT_ROW};
    if op == OBJECT_ROW {
        Some(forms_of!(OBJECT_ROW))
    } else if op == OBJECT_PAIR {
        Some(forms_of!(OBJECT_PAIR))
    } else if op == OBJECT_LITERAL_ROW {
        Some(forms_of!(OBJECT_LITERAL_ROW))
    } else {
        None
    }
}

impl<'a, 'live> Lane<'a, 'live> {
    /// Gives each allocating record the form its placement names, and keeps the forms for retirement. `placement`
    /// is read once per record here, the edge at which the form is chosen. A record that is no generic row of its
    /// opcode (fused, or flagged) keeps its row and is not placed.
    pub(in crate::dispatch_fast::lane_view_derivation) fn specialize_allocations<'p>(
        &mut self,
        placed: &dyn Fn(u32) -> Option<&'p Placed>,
    ) {
        for pc in 0..self.facts.decoded.len() {
            let instruction = self.facts.decoded[pc];
            if instruction.result_flags() != 0 || instruction.writes_current_this() {
                continue;
            }
            let Some(forms) = allocation_forms_of(instruction.op()) else {
                continue;
            };
            let record = &mut self.scanned.records[pc];
            if record.kind() != forms.collector.kind() {
                continue;
            }
            let pc = pc as u32;
            let (row, entry) = forms.select(pc, placed(pc));
            rewrite::draft::<rewrite::Quicken>(record, row, rewrite::UNCONDITIONAL);
            self.spec.allocations.push((pc, forms));
            if let Some(entry) = entry {
                self.spec.placements.push(entry);
            }
        }
    }
}
