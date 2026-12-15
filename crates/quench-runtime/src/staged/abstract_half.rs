//! The abstract half of a stage: the `Abstract` an abstract frame's impls run their operations on. The abstract
//! stage is its own half; a summary stage (`Summarized`) lends the abstract stage it runs under.

use super::ArenaStage;
use super::abstract_stage::{Abstract, AbstractValue};
use super::abstract_word::AbstractCond;
use super::sem_fold::{Summarized, Summary};

/// A stage with an abstract stage to run an abstract frame's operations on.
pub trait AbstractHalf:
    ArenaStage<Word = AbstractValue, Cond = AbstractCond, Imm = u64, Miss = (), Proof = ()>
    + super::NumericStage
{
    fn abstract_half(&mut self) -> &mut Abstract;
}

impl AbstractHalf for Abstract {
    fn abstract_half(&mut self) -> &mut Abstract {
        self
    }
}

impl<S: Summary> AbstractHalf for Summarized<S> {
    fn abstract_half(&mut self) -> &mut Abstract {
        self.inner_mut()
    }
}
