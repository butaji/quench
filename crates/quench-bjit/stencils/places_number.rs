//! Operand proofs and completion for Number rows over plain places.

use crate::places::{LEFT, Places, RIGHT, by_place, on_place, tagged_place};
use crate::stage::bound_stage;
use crate::staged::op_kind::KindGroup;
use crate::staged::{Int32, NumberOperation, Step, numeric};
use crate::words::{HOLE_A, HOLE_B};
use std::marker::PhantomData;

/// The staged Number operation over the row's places: its word, `None` where it left.
#[inline(always)]
pub(crate) fn number_step<KIND: KindGroup, V: crate::places::StepView>(
    frame: &mut Places<V>,
    operation: NumberOperation,
    _: PhantomData<KIND>,
) -> Option<u64> {
    match numeric::step_of::<KIND, _, _>(&mut bound_stage(&frame.s, 0), frame, operation) {
        Step::Value(word) => Some(word),
        _ => None,
    }
}

impl Places {
    /// The pair guard on both operands' tagged words (`Int32::guard_pair`): whether both are int
    /// words, keeping their int32s for the row's operands so no second test runs.
    #[inline(always)]
    pub(crate) fn prove_ints(&mut self) -> bool {
        self.ints = Int32::guard_pair(
            by_place!(self, LEFT, tagged_place(&self.s)),
            by_place!(self, RIGHT, tagged_place(&self.s)),
            &crate::staged::FactEdge::at(crate::staged::EdgeEvent::Miss),
        );
        self.ints.is_some()
    }
}
