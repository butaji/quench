//! Pure facts of the engine: each subject is plain data the engine computed from its rows and records, and each `Holds`
//! is the whole test. A fact reads nothing else, so its prover is a function of its subject alone.

use crate::proof::{Fact, Holds, Proven, proven, pure_fact, sealed::Sealed};

/// The shape of a load and the return after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReturnShape {
    pub loads: bool,
    pub returns: bool,
    pub same_register: bool,
    pub returns_value: bool,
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

pure_fact!(
    /// A `LoadConst` fused into the `Return` after it: the subject is the two records' shape.
    ConstantReturn, ReturnShape,
    |shape| shape.loads && shape.returns && shape.same_register && shape.returns_value,
    prove_constant_return
);

pure_fact!(
    /// A proved element row whose base register no instruction of its innermost loop defines, so the loop proves
    /// the array once: the subject is that finding.
    LoopInvariantArrayBase, bool,
    |invariant| *invariant,
    prove_loop_invariant_array_base
);

pure_fact!(
    /// The linked callee's entry is the environment entry: the subject is that comparison.
    EnvironmentEntry, bool,
    |is_environment| *is_environment,
    prove_environment_entry
);

pure_fact!(
    /// The linked callee's entry forwards its receiver: the subject is the target's `forwards`.
    ForwardingTarget, bool,
    |forwards| *forwards,
    prove_forwarding_target
);

pure_fact!(
    /// A by-name read whose name lands on the global object: the subject is that landing.
    NameLands, bool,
    |lands| *lands,
    prove_name_lands
);

pure_fact!(
    /// A one-argument Math call whose argument and callee are the shape its field read takes.
    OneArgumentField, ArgumentShape,
    |shape| shape.one_argument && shape.copies && shape.reads_callee && shape.distinct,
    prove_one_argument_field
);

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

/// The flag the immediate selects: the proof is of the row it chose, so the choice and the proof cannot disagree.
pub fn prove_immediate_flag(imm: u32) -> Proven<ImmediateFlag> {
    let set = imm != 0;
    proven(ImmediateFlag { set }, imm)
}
