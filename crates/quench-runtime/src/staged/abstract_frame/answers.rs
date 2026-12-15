//! Frame answers for properties, globals, calls and environments.
use crate::staged::abstract_half::AbstractHalf;
use crate::staged::ArenaStage;
use crate::staged::abstract_stage::AbstractValue;
use crate::staged::abstract_word::AbstractCond;
use super::super::{CallFrame, EnvironmentFrame, GlobalFrame, Invocation, NoPlans, PropertyFrame};
use super::*;

impl<T: AbstractHalf<Word = AbstractValue, Cond = AbstractCond, Miss = ()> + ArenaStage> PropertyFrame<T> for AbstractFrame {
    type Plans = NoPlans;
    fn plans(&self) -> NoPlans {
        NoPlans
    }
}

impl<T: AbstractHalf<Word = AbstractValue, Cond = AbstractCond, Miss = ()>> GlobalFrame<T> for AbstractFrame {}
/// A call is the driver's to realize (`abstract_program`): the row's decoded site is recorded and
/// its result defined there.
impl<T: AbstractHalf<Word = AbstractValue, Cond = AbstractCond, Miss = ()>> CallFrame<T> for AbstractFrame {
    const CALL_FORMS: crate::staged::plan::CallForms = crate::staged::plan::CallForms::Helper;

    fn call_helper(
        &mut self,
        _stage: &mut T,
        site: &Invocation,
        _direct: Option<AbstractValue>,
    ) -> Option<AbstractValue> {
        self.effect = Some(Effect::Call(*site, None));
        Some(AbstractValue::TOP)
    }
}
impl<T: AbstractHalf<Word = AbstractValue, Cond = AbstractCond, Miss = ()>> EnvironmentFrame<T> for AbstractFrame {}
