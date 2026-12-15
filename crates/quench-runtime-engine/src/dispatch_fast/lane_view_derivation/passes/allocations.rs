//! The placed forms of object allocation records. Each allocating record of a view takes the form its site's placement
//! names, read once here at derivation; the view keeps the forms, so `Vm::retire_placements` re-forms the record from them.
use super::*;
use crate::dispatch_fast::rewrite;
use quench_runtime::staged::lifetime::Placed;
use quench_runtime::vm::allocation_forms::{ALLOCATION_FORMS, form_index, placement_entry};
use crate::dispatch_fast::lane_frame::{FLAG_PLACED_REGION, FLAG_PLACED_STATIC};

/// The forms of opcode `$op`'s row (its object allocation): the collector's generic row, then the placed rows. The
/// placed rows are selected by form only; their placement's action is the record's proof (`LaneView::placed_at`).
macro_rules! forms_of {
    ($op:expr) => {
        [
            lane_row!(generated_row; $op as u16, ACC_NONE, FLAG_UNREAD),
            lane_row!(generated_row; $op as u16, ACC_NONE, FLAG_PLACED_REGION),
            lane_row!(generated_row; $op as u16, ACC_NONE, FLAG_PLACED_STATIC),
        ]
    };
}

/// The forms of the object allocation opcode `op` (`MakeObject`, `MakeObject2`, `MakeObjectLiteral`), `None` for any other.
fn allocation_forms_of(op: quench_runtime::bytecode::Op) -> Option<[LaneRow; ALLOCATION_FORMS]> {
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
            if record.kind() != forms[0].kind() {
                continue;
            }
            rewrite::draft(record, forms[form_index(placed(pc as u32))], rewrite::Rule::Quicken);
            self.spec.allocations.push((pc as u32, forms));
            if let Some(entry) = placement_entry(pc as u32, placed) {
                self.spec.placements.push(entry);
            }
        }
    }
}
