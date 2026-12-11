//! `FlowStage` of the product. The inner stage emits the control flow; the abstract half has no
//! blocks to emit. Each word passes its inner half, and a word the inner stage returns is the
//! abstract top.

use super::{Guided, GuidedWord};
use crate::staged::Stage;
use crate::staged::abstract_stage::AbstractValue;
use crate::staged::flow::FlowStage;
use crate::staged::machine::CallTarget;

impl<S: FlowStage> FlowStage for Guided<S> {
    type Block = S::Block;
    type Signature = S::Signature;

    fn jump(&mut self, block: Self::Block, args: &[GuidedWord<S>]) {
        let args = inner_words::<S>(args);
        self.inner().jump(block, &args);
    }
    fn branch(
        &mut self,
        cond: Self::Cond,
        then: (Self::Block, &[GuidedWord<S>]),
        otherwise: (Self::Block, &[GuidedWord<S>]),
    ) {
        let then_args = inner_words::<S>(then.1);
        let otherwise_args = inner_words::<S>(otherwise.1);
        self.inner()
            .branch(cond.0, (then.0, &then_args), (otherwise.0, &otherwise_args));
    }
    fn call_entry(
        &mut self,
        signature: Self::Signature,
        entry: CallTarget<GuidedWord<S>>,
        args: &[GuidedWord<S>],
    ) -> (GuidedWord<S>, GuidedWord<S>) {
        let args = inner_words::<S>(args);
        let (status, result) = self
            .inner()
            .call_entry(signature, entry.map(|word| word.0), &args);
        ((status, AbstractValue::TOP), (result, AbstractValue::TOP))
    }
    fn ret(&mut self, values: &[GuidedWord<S>]) {
        let values = inner_words::<S>(values);
        self.inner().ret(&values);
    }
}

/// The inner halves of `words`: the compile-time path of a specializer (`#[cold]` off the per-operation path).
#[cold]
fn inner_words<S: Stage>(words: &[GuidedWord<S>]) -> Vec<S::Word> {
    words.iter().map(|word| word.0).collect()
}
