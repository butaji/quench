//! The exits one solved function takes (`Solved::exits`): where it returns normally, and where it throws out of itself.
//! These are the solve's own facts; the JIT's `Exit` types (`quench-compiled`) place rows or leave to deopt, not this.
use super::abstract_frame::Slot;
use quench_facts::thrown::Caught;
use crate::typed_ir::Type;

/// How a function leaves: the join of the values it returns on its normal exit, and of the values it throws out of
/// itself on its abrupt exit, with the kinds those values carry (`kinds`). An exit no path reaches, which the solve
/// proves, is `None`, and its kinds are `Caught::NONE`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Exits {
    pub normal: Option<Slot>,
    pub abrupt: Option<Slot>,
    pub kinds: Caught,
}

impl Exits {
    /// The exits of a solve that joined `returned` and `thrown` (of kinds `kinds`), each `Slot::UNSET` where no path
    /// reached it.
    pub fn of(returned: Slot, thrown: Slot, kinds: Caught) -> Self {
        Self {
            normal: reached(returned),
            abrupt: reached(thrown),
            kinds,
        }
    }
}

/// `slot` unless no path joined into it: the join of no value is `Slot::UNSET`, whose type is `Type::NEVER`.
fn reached(slot: Slot) -> Option<Slot> {
    (slot.ty != Type::NEVER).then_some(slot)
}
