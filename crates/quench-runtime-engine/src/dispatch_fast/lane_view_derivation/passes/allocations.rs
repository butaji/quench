//! The placed forms of object allocation records. Each allocating record of a view takes the form its site's placement
//! names, read once here at derivation; the view keeps the forms, so `Vm::retire_placements` re-forms the record from them.
use super::*;
use crate::dispatch_fast::proof::{self, Why};
use crate::dispatch_fast::rewrite;
use quench_runtime::staged::lifetime::Placement;
use quench_runtime::vm::allocation_forms::ALLOCATION_FORMS;
use crate::dispatch_fast::lane_frame::{FLAG_ACTIVATION_FRAME, FLAG_STATIC_DATA};

/// The forms of opcode `$op`'s row (its object allocation): the collector's generic row, then the placed rows.
macro_rules! forms_of {
    ($op:expr) => {
        std::array::from_fn(|index| match Placement::ALL[index] {
            Placement::Collector => lane_row!(generated_row; $op as u16, ACC_NONE, FLAG_UNREAD, false),
            Placement::StaticData => lane_row!(generated_row; $op as u16, ACC_NONE, FLAG_STATIC_DATA, false),
            Placement::ActivationFrame => lane_row!(generated_row; $op as u16, ACC_NONE, FLAG_ACTIVATION_FRAME, false),
        })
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
    pub(in crate::dispatch_fast::lane_view_derivation) fn specialize_allocations(
        &mut self,
        placement: &dyn Fn(u32) -> Placement,
    ) {
        for pc in 0..self.facts.decoded.len() {
            let instruction = self.facts.decoded[pc];
            if instruction.result_flags() != 0 || instruction.writes_current_this() {
                continue;
            }
            let Some(forms) = allocation_forms_of(instruction.op()) else {
                continue;
            };
            let Some((form, proof)) = proof::derivation::placed_allocation(
                self.scanned.records[pc].kind(),
                forms,
                placement(pc as u32),
            ) else {
                continue;
            };
            rewrite::draft(&mut self.scanned.records[pc], form, Why::quicken(proof).rule());
            self.spec.allocations.push((pc as u32, forms));
        }
    }
}
