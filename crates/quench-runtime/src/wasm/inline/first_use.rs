//! A body's first writes to its declared locals, and the structured nesting the operators
//! leave: a write at function-body nesting is the first use its straight-line code reaches.

use super::*;

/// How `operator` changes the structured nesting it leaves for the operators after it.
pub(super) fn nesting_after(nesting: usize, operator: &Operator<'_>) -> usize {
    match operator {
        Operator::Block { .. }
        | Operator::Loop { .. }
        | Operator::If { .. }
        | Operator::Try { .. }
        | Operator::TryTable { .. } => nesting + 1,
        Operator::End | Operator::Delegate { .. } => nesting.saturating_sub(1),
        _ => nesting,
    }
}

/// Declared locals whose first textual use is a `local.set`/`local.tee` at
/// function-body nesting: straight-line body code runs in order, so every read
/// of such a local follows that write. Observes a body's operators in order.
pub(super) struct FirstUse {
    params: u16,
    assigned: Vec<bool>,
    seen: Vec<bool>,
    nesting: usize,
}

impl FirstUse {
    pub(super) fn new(params: u16, declared: usize) -> Self {
        Self {
            params,
            assigned: vec![false; declared],
            seen: vec![false; declared],
            nesting: 0,
        }
    }

    pub(super) fn observe(&mut self, operator: &Operator<'_>) {
        if let Operator::LocalGet { local_index }
        | Operator::LocalSet { local_index }
        | Operator::LocalTee { local_index } = operator
            && let Some(index) = (*local_index as usize).checked_sub(usize::from(self.params))
            && index < self.seen.len()
            && !self.seen[index]
        {
            self.seen[index] = true;
            self.assigned[index] =
                self.nesting == 0 && !matches!(operator, Operator::LocalGet { .. });
        }
        self.nesting = nesting_after(self.nesting, operator);
    }

    pub(super) fn finish(self) -> Vec<bool> {
        self.assigned
    }
}
