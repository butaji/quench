//! Ershov's division of each staged operation, as data: which operands the bytecode fixes
//! (Static, Location), which a code dependency may fix (Stable), which feedback sites fix
//! (Site) and which only run time knows (Dynamic). A specializer asks the division
//! (`OperandTimes::folded`) instead of deciding per row: Emit folds the operands it answers
//! to constants (Stable ones under a code dependency), and the stencil stage makes them holes.
//! `Operation::operand_times` matches every variant, so a new operation without a division
//! does not compile.

use smallvec::SmallVec;

use super::numeric::{
    ArithmeticOperation, BitwiseNotOperation, BitwiseOperation, ExtremeOperation, ImulOperation,
    IncDecOperation, IntCaseOperation, MathOperation, RelationOperation, RelationValueOperation,
    RemainderOperation, ToNumericOperation, UnaryOperation,
};
use super::{GlobalBinding, NumberOperation, Operation};
use crate::bytecode::Operand;
use crate::typed_ir::{BindingTime, Division};

/// The most operands one staged operation names.
const MAX_OPERANDS: usize = 8;

/// One operand's name (the field it is) and binding time.
pub(crate) type OperandTime = (&'static str, BindingTime);

/// An operation's operands in field order, each with its binding time.
pub(crate) type OperandTimes = SmallVec<[OperandTime; MAX_OPERANDS]>;

/// Which operands of `times` a specializer under `division` may fold.
#[cfg_attr(not(test), allow(dead_code))] // the stencil build and Emit's row decisions ask this
pub(crate) fn folded(
    times: &[OperandTime],
    division: Division,
) -> impl Iterator<Item = &'static str> + '_ {
    times
        .iter()
        .filter(move |(_, time)| division.folds(*time))
        .map(|(name, _)| *name)
}

/// The time of the field a heap read takes from its proof: the shape's layout and the
/// slot's type are Stable, since a change to either retires the code.
pub(crate) const FIELD_LAYOUT: BindingTime = BindingTime::Stable;

/// The time of a prototype's field value a read inherits: a code dependency holds it.
pub const INHERITED_FIELD: BindingTime = BindingTime::Stable;

/// The time of a whole-program field value: the closed program fixes it at specialization,
/// and the read checks it once.
pub const FROZEN_FIELD: BindingTime = BindingTime::Static;

impl GlobalBinding {
    /// What this binding leaves known: an immutable global's value and a closed program's
    /// value are fixed at specialization, as is a name no binding holds, a held value or a lexical binding's address
    /// rests on a dependency, and a dynamic binding is the lane's own read.
    pub const fn time(&self) -> BindingTime {
        match self {
            Self::Constant(_) | Self::Frozen { .. } | Self::Unbound => BindingTime::Static,
            Self::Held { .. } | Self::Typed { .. } | Self::Lexical { .. } => BindingTime::Stable,
            Self::Dynamic => BindingTime::Dynamic,
        }
    }
}

/// A numeric operand's time: a register's address, or a constant the bytecode holds.
fn operand(operand: Operand) -> BindingTime {
    match operand.register_index() {
        Some(_) => BindingTime::Location,
        None => BindingTime::Static,
    }
}

const REGISTER: BindingTime = BindingTime::Location;
const BYTECODE: BindingTime = BindingTime::Static;
const VALUE: BindingTime = BindingTime::Dynamic;
const PROOF: BindingTime = BindingTime::Stable;
const SITE: BindingTime = BindingTime::Site;

fn number(operation: &NumberOperation) -> OperandTimes {
    use NumberOperation::*;
    match operation {
        Arithmetic(ArithmeticOperation { left, right, .. }) => SmallVec::from_slice(&[
            ("destination", REGISTER),
            ("left", operand(*left)),
            ("right", operand(*right)),
            ("operation", BYTECODE),
            ("domain", BYTECODE),
            ("overflow", BYTECODE),
        ]),
        Relation(RelationOperation { left, right, .. }) => SmallVec::from_slice(&[
            ("left", operand(*left)),
            ("right", operand(*right)),
            ("relation", BYTECODE),
            ("domain", BYTECODE),
        ]),
        Remainder(RemainderOperation { left, right, .. }) => SmallVec::from_slice(&[
            ("destination", REGISTER),
            ("left", operand(*left)),
            ("right", operand(*right)),
            ("domain", BYTECODE),
        ]),
        _ => number_unary(operation),
    }
}

/// `number`'s operands for the integer-case, increment, unary and ToNumeric operations.
fn number_unary(operation: &NumberOperation) -> OperandTimes {
    use NumberOperation::*;
    match operation {
        IntCase(IntCaseOperation { source, .. }) => SmallVec::from_slice(&[
            ("destination", REGISTER),
            ("source", operand(*source)),
            ("minimum", BYTECODE),
            ("maximum", BYTECODE),
            ("count", BYTECODE),
        ]),
        IncDec(IncDecOperation { .. }) => SmallVec::from_slice(&[
            ("destination", REGISTER),
            ("source", REGISTER),
            ("decrement", BYTECODE),
            ("overflow", BYTECODE),
        ]),
        Unary(UnaryOperation { source, .. }) => SmallVec::from_slice(&[
            ("destination", REGISTER),
            ("source", operand(*source)),
            ("operation", BYTECODE),
            ("domain", BYTECODE),
        ]),
        BitwiseNot(BitwiseNotOperation { source, .. }) => {
            SmallVec::from_slice(&[("destination", REGISTER), ("source", operand(*source))])
        }
        ToNumeric(ToNumericOperation { .. }) => {
            SmallVec::from_slice(&[("destination", REGISTER), ("source", REGISTER)])
        }
        _ => number_rest(operation),
    }
}

/// `number`'s operands for the Number operations that relate values or compute bitwise and math results.
fn number_rest(operation: &NumberOperation) -> OperandTimes {
    use NumberOperation::*;
    match operation {
        RelationValue(RelationValueOperation { left, right, .. }) => SmallVec::from_slice(&[
            ("destination", REGISTER),
            ("left", operand(*left)),
            ("right", operand(*right)),
            ("relation", BYTECODE),
            ("domain", BYTECODE),
        ]),
        Bitwise(BitwiseOperation { left, right, .. }) => SmallVec::from_slice(&[
            ("destination", REGISTER),
            ("left", operand(*left)),
            ("right", operand(*right)),
            ("operation", BYTECODE),
        ]),
        Math(MathOperation { source, .. }) => SmallVec::from_slice(&[
            ("destination", REGISTER),
            ("source", operand(*source)),
            ("operation", BYTECODE),
        ]),
        Extreme(ExtremeOperation { left, right, .. }) => SmallVec::from_slice(&[
            ("destination", REGISTER),
            ("left", operand(*left)),
            ("right", operand(*right)),
            ("maximum", BYTECODE),
        ]),
        Imul(ImulOperation { left, right, .. }) => SmallVec::from_slice(&[
            ("destination", REGISTER),
            ("left", operand(*left)),
            ("right", operand(*right)),
        ]),
        _ => unreachable!("`number` takes the other Number operations"),
    }
}

impl<W, P> Operation<W, P> {
    /// This operation's operands with their binding times: register indices and local slots
    /// are locations, constants, atoms, jump targets and flags are fixed by the bytecode,
    /// cache sites are feedback, a proof's facts are Stable, and a stage word is Dynamic.
    pub(crate) fn operand_times(&self) -> OperandTimes {
        match self {
            Self::Move { .. } | Self::LogicalNot { .. } => {
                SmallVec::from_slice(&[("destination", REGISTER), ("source", REGISTER)])
            }
            Self::LoadConst { .. } => {
                SmallVec::from_slice(&[("destination", REGISTER), ("constant", BYTECODE)])
            }
            Self::Unary { .. } => SmallVec::from_slice(&[
                ("destination", REGISTER),
                ("source", REGISTER),
                ("operator", BYTECODE),
            ]),
            Self::LoadLocalPlain { .. } => {
                SmallVec::from_slice(&[("destination", REGISTER), ("slot", REGISTER)])
            }
            Self::StoreLocalPlain { .. } => SmallVec::from_slice(&[
                ("source", REGISTER),
                ("slot", REGISTER),
                ("result", REGISTER),
            ]),
            Self::LoadLocalChecked { .. } => {
                SmallVec::from_slice(&[("destination", REGISTER), ("slot", REGISTER)])
            }
            Self::StoreLocalChecked { .. } => SmallVec::from_slice(&[
                ("source", REGISTER),
                ("slot", REGISTER),
                ("result", REGISTER),
            ]),
            Self::InitializeLocal { .. } => SmallVec::from_slice(&[("slot", REGISTER)]),
            Self::Number(operation) => number(operation),
            _ => self.control_operand_times(),
        }
    }

    /// The control and value operations' operands (`operand_times`).
    fn control_operand_times(&self) -> OperandTimes {
        match self {
            Self::Jump => SmallVec::from_slice(&[("target", BYTECODE)]),
            Self::JumpIf { .. } => SmallVec::from_slice(&[
                ("register", REGISTER),
                ("taken", BYTECODE),
                ("target", BYTECODE),
            ]),
            Self::LoadThis { .. } | Self::LoadCallee { .. } => {
                SmallVec::from_slice(&[("destination", REGISTER)])
            }
            Self::RequireObjectCoercible { .. } | Self::RequireIteratorResult { .. } => {
                SmallVec::from_slice(&[("register", REGISTER)])
            }
            Self::IteratorCleanupPush { .. } => {
                SmallVec::from_slice(&[("iterator", REGISTER), ("done", REGISTER)])
            }
            Self::IteratorCleanupPop | Self::Nop => SmallVec::from_slice(&[]),
            _ => self.value_operand_times(),
        }
    }

    /// The string, typeof and name operations' operands (`control_operand_times`'s rest).
    fn value_operand_times(&self) -> OperandTimes {
        match self {
            Self::StringCaseIndex { .. } => SmallVec::from_slice(&[
                ("destination", REGISTER),
                ("source", REGISTER),
                ("start", BYTECODE),
                ("count", BYTECODE),
            ]),
            Self::Suspend { .. } => SmallVec::from_slice(&[
                ("kind", BYTECODE),
                ("destination", REGISTER),
                ("value", REGISTER),
            ]),
            Self::TypeofIndex { .. } | Self::TypeofString { .. } => {
                SmallVec::from_slice(&[("destination", REGISTER), ("source", REGISTER)])
            }
            Self::SetFunctionName { .. } => {
                SmallVec::from_slice(&[("function", REGISTER), ("name", BYTECODE), ("site", SITE)])
            }
            Self::TypeofTest { .. } => SmallVec::from_slice(&[
                ("destination", REGISTER),
                ("source", REGISTER),
                ("index", BYTECODE),
                ("negated", BYTECODE),
            ]),
            _ => self.heap_operand_times(),
        }
    }

    /// The heap operations' operands (`operand_times`).
    fn heap_operand_times(&self) -> OperandTimes {
        match self {
            Self::GetField { .. } => SmallVec::from_slice(&[("base", REGISTER), ("lookup", SITE)]),
            Self::SetField { .. } => SmallVec::from_slice(&[
                ("value", REGISTER),
                ("base", REGISTER),
                ("atom", BYTECODE),
                ("site", SITE),
            ]),
            Self::StoreField { .. } => SmallVec::from_slice(&[
                ("base", REGISTER),
                ("value", VALUE),
                ("fact", FIELD_LAYOUT),
                ("atom", BYTECODE),
                ("site", SITE),
            ]),
            Self::FieldGetHost { .. } => {
                SmallVec::from_slice(&[("object", VALUE), ("atom", BYTECODE), ("site", SITE)])
            }
            Self::FieldAdd { .. } => SmallVec::from_slice(&[
                ("object", VALUE),
                ("atom", BYTECODE),
                ("site", SITE),
                ("value", VALUE),
            ]),
            Self::FieldStoreMiss { .. } => SmallVec::from_slice(&[
                ("object", VALUE),
                ("atom", BYTECODE),
                ("site", SITE),
                ("value", VALUE),
                ("proof", PROOF),
            ]),
            _ => self.binding_operand_times(),
        }
    }

    /// The name and global binding operations' operands (`heap_operand_times`).
    fn binding_operand_times(&self) -> OperandTimes {
        match self {
            Self::GlobalLexicalLoad { .. } => SmallVec::from_slice(&[
                ("destination", REGISTER),
                ("declaration", BYTECODE),
                ("site", SITE),
            ]),
            Self::GlobalLexicalStore { .. } => SmallVec::from_slice(&[
                ("source", REGISTER),
                ("declaration", BYTECODE),
                ("site", SITE),
                ("initialize", BYTECODE),
            ]),
            Self::LoadName { .. } => SmallVec::from_slice(&[
                ("destination", REGISTER),
                ("atom", BYTECODE),
                ("site", SITE),
                ("receiver", REGISTER),
                ("proof", PROOF),
            ]),
            _ => self.keyed_operand_times(),
        }
    }

    /// The keyed operations' operands (`heap_operand_times`): a delete and the element accesses.
    fn keyed_operand_times(&self) -> OperandTimes {
        match self {
            Self::Delete { .. } => SmallVec::from_slice(&[
                ("destination", REGISTER),
                ("base", REGISTER),
                ("key", REGISTER),
                ("strict", BYTECODE),
            ]),
            Self::IndexGetHost { .. } => SmallVec::from_slice(&[("base", VALUE), ("key", VALUE)]),
            Self::ElementRead { .. } => {
                SmallVec::from_slice(&[("base", REGISTER), ("key", REGISTER)])
            }
            Self::ElementWrite { .. } => {
                SmallVec::from_slice(&[("value", REGISTER), ("base", REGISTER), ("key", REGISTER)])
            }
            Self::IndexWrite { .. } => {
                SmallVec::from_slice(&[("index", VALUE), ("value", VALUE), ("proof", PROOF)])
            }
            Self::IndexSetHelper { .. } => SmallVec::from_slice(&[
                ("base", VALUE),
                ("key", VALUE),
                ("value", VALUE),
                ("proof", PROOF),
            ]),
            _ => self.make_operand_times(),
        }
    }

    /// The allocation and safepoint operations' operands (`keyed_operand_times`).
    fn make_operand_times(&self) -> OperandTimes {
        match self {
            Self::Allocate { .. } => SmallVec::from_slice(&[
                ("destination", REGISTER),
                ("allocation", BYTECODE),
                ("proof", PROOF),
            ]),
            Self::Safepoint { .. } => SmallVec::from_slice(&[("proof", PROOF)]),
            Self::DefineElement { .. } => SmallVec::from_slice(&[
                ("array", REGISTER),
                ("index", BYTECODE),
                ("value", REGISTER),
            ]),
            Self::CloneEnv { .. } => SmallVec::from_slice(&[("plan", BYTECODE)]),
            _ => unreachable!("`operand_times` answers every other operation"),
        }
    }
}

#[cfg(test)]
mod tests;
