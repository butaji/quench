//! Frame answers for properties, globals, calls and environments.
use super::super::{CallFrame, EnvironmentFrame, GlobalFrame, Invocation, NoPlans, PropertyFrame};
use super::*;

impl PropertyFrame<Abstract> for AbstractFrame {
    type Plans = NoPlans;
    fn plans(&self) -> NoPlans {
        NoPlans
    }
}

impl GlobalFrame<Abstract> for AbstractFrame {}
/// A call is the driver's to realize (`abstract_program`): the row's decoded site is recorded and
/// its result defined there.
impl CallFrame<Abstract> for AbstractFrame {
    const CALL_FORMS: crate::staged::plan::CallForms = crate::staged::plan::CallForms::Helper;

    fn call_helper(
        &mut self,
        _stage: &mut Abstract,
        site: &Invocation,
        _direct: Option<AbstractValue>,
    ) -> Option<AbstractValue> {
        self.effect = Some(Effect::Call(*site, None));
        Some(AbstractValue::TOP)
    }
}
impl EnvironmentFrame<Abstract> for AbstractFrame {}
