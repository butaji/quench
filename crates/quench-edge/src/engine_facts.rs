//! Pure facts of the engine: each subject is plain data the engine computed from its rows and records, and each `Holds`
//! is the whole test. A fact reads nothing else, so its prover is a function of its subject alone.

use crate::proof::{Fact, Holds, Proven, check, proven, sealed::Sealed};

/// A `LoadConst` fused into the `Return` after it: the subject is the two records' shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConstantReturn;
/// The shape of a load and the return after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReturnShape {
    pub loads: bool,
    pub returns: bool,
    pub same_register: bool,
    pub returns_value: bool,
}

impl Sealed for ConstantReturn {}
impl Fact for ConstantReturn {
    type Subject = ReturnShape;
}
impl Holds for ConstantReturn {
    fn holds(&self, shape: &ReturnShape) -> bool {
        shape.loads && shape.returns && shape.same_register && shape.returns_value
    }
}

/// A proved element row whose array's proof slot no other base of its loop takes: the subject counts the other bases
/// that share the slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnsharedArrayProof;
impl Sealed for UnsharedArrayProof {}
impl Fact for UnsharedArrayProof {
    type Subject = usize;
}
impl Holds for UnsharedArrayProof {
    fn holds(&self, sharers: &usize) -> bool {
        *sharers == 0
    }
}

/// An allocation record in its placed form: the subject is whether its kind is the first form's kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlacedAllocation;
impl Sealed for PlacedAllocation {}
impl Fact for PlacedAllocation {
    type Subject = bool;
}
impl Holds for PlacedAllocation {
    fn holds(&self, first_kind: &bool) -> bool {
        *first_kind
    }
}

/// The linked callee's entry is the environment entry: the subject is that comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EnvironmentEntry;
impl Sealed for EnvironmentEntry {}
impl Fact for EnvironmentEntry {
    type Subject = bool;
}
impl Holds for EnvironmentEntry {
    fn holds(&self, is_environment: &bool) -> bool {
        *is_environment
    }
}

/// The linked callee's entry forwards its receiver: the subject is the target's `forwards`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ForwardingTarget;
impl Sealed for ForwardingTarget {}
impl Fact for ForwardingTarget {
    type Subject = bool;
}
impl Holds for ForwardingTarget {
    fn holds(&self, forwards: &bool) -> bool {
        *forwards
    }
}

/// A by-name read whose name lands on the global object: the subject is that landing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NameLands;
impl Sealed for NameLands {}
impl Fact for NameLands {
    type Subject = bool;
}
impl Holds for NameLands {
    fn holds(&self, lands: &bool) -> bool {
        *lands
    }
}

/// An immediate's flag: the row it selects is the `set` row exactly where the immediate is non-zero. The fact carries
/// which row it selected, and its subject is the immediate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImmediateFlag {
    pub set: bool,
}
impl Sealed for ImmediateFlag {}
impl Fact for ImmediateFlag {
    type Subject = u32;
}
impl Holds for ImmediateFlag {
    fn holds(&self, imm: &u32) -> bool {
        self.set == (*imm != 0)
    }
}

/// The shape of a one-argument Math call: its argument is the `Move` into its window, its callee the field read of
/// the callee register, and the two registers differ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArgumentShape {
    pub one_argument: bool,
    pub copies: bool,
    pub reads_callee: bool,
    pub distinct: bool,
}

/// A one-argument Math call whose argument and callee are the shape its field read takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OneArgumentField;
impl Sealed for OneArgumentField {}
impl Fact for OneArgumentField {
    type Subject = ArgumentShape;
}
impl Holds for OneArgumentField {
    fn holds(&self, shape: &ArgumentShape) -> bool {
        shape.one_argument && shape.copies && shape.reads_callee && shape.distinct
    }
}

pub fn prove_constant_return(shape: ReturnShape) -> Option<Proven<ConstantReturn>> {
    check(ConstantReturn, shape)
}

pub fn prove_unshared_array(sharers: usize) -> Option<Proven<UnsharedArrayProof>> {
    check(UnsharedArrayProof, sharers)
}

pub fn prove_placed_allocation(first_kind: bool) -> Option<Proven<PlacedAllocation>> {
    check(PlacedAllocation, first_kind)
}

pub fn prove_environment_entry(is_environment: bool) -> Option<Proven<EnvironmentEntry>> {
    check(EnvironmentEntry, is_environment)
}

pub fn prove_forwarding_target(forwards: bool) -> Option<Proven<ForwardingTarget>> {
    check(ForwardingTarget, forwards)
}

pub fn prove_name_lands(lands: bool) -> Option<Proven<NameLands>> {
    check(NameLands, lands)
}

/// The flag the immediate selects: the proof is of the row it chose, so the choice and the proof cannot disagree.
pub fn prove_immediate_flag(imm: u32) -> Proven<ImmediateFlag> {
    let set = imm != 0;
    proven(ImmediateFlag { set }, imm)
}

pub fn prove_one_argument_field(shape: ArgumentShape) -> Option<Proven<OneArgumentField>> {
    check(OneArgumentField, shape)
}
