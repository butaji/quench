//! The fact-elimination rewrites of `Operation`: each takes an operation and a fact the tier proved,
//! and answers the operation that fact makes plain.

use super::*;

impl<W, P> Operation<W, P> {
    /// The `super(...)` construction this operation is, where it passes its arguments as a window of registers: the
    /// call of the frame's `this` the flow and the closed step realize (`Effect::SuperCall`, `Stepped::Call`).
    pub fn super_invocation(&self) -> Option<crate::staged::Invocation> {
        let Self::SuperCall {
            destination,
            callee,
            arguments,
            passing: crate::staged::spread::Passing::Values,
        } = self
        else {
            return None;
        };
        Some(crate::staged::Invocation {
            callee: crate::staged::Callee::Register(*callee),
            receiver: crate::staged::Receiver::This { path: None },
            arguments: *arguments,
            result: *destination,
            returns: false,
            forwards: false,
        })
    }

    /// Substitute an applied register window before specializing the call
    /// itself. The callee, receiver and destination belong to the original row.
    #[cfg(not(stencil_build))]
    pub fn projected(self, before: Option<&crate::staged::proofs::RowFacts>) -> Self {
        let Some(before) = before else { return self };
        let operation = match (before.arguments(), self.gathered_call()) {
            (Some(arguments), Some((call, destination))) => {
                let Some((mut site, _)) = call.applied(destination) else { return self };
                site.arguments = arguments;
                Self::Call(CallOperation::Site(site))
            }
            _ => self,
        };
        operation.specialized(before.effect())
    }

    /// Reuse the ordinary constant and control rows for effects that the
    /// abstract projection decided completely.
    #[cfg(not(stencil_build))]
    pub fn specialized(self, effect: Option<crate::staged::abstract_frame::Effect>) -> Self {
        use crate::staged::abstract_frame::Effect;
        match (self, effect) {
            (_, Some(Effect::Virtual | Effect::LocalBytes { .. })) => Self::Nop,
            (Self::Call(CallOperation::Site(_)), Some(Effect::Pack(Some(_)))) => Self::Nop,
            (Self::Call(CallOperation::Site(site)), Some(Effect::Literal(index))) => Self::LoadConst {
                destination: site.result,
                constant: Constant::text(index),
            },
            (Self::Call(CallOperation::Site(site)), Some(Effect::Constant(value))) => Self::LoadConst {
                destination: site.result,
                constant: Constant::untyped(value),
            },
            (Self::Call(CallOperation::Site(site)), Some(Effect::Alias(source))) => Self::Move {
                destination: site.result,
                source,
            },
            (Self::JumpIf { .. } | Self::CompareJump { .. }, Some(Effect::Branch(true))) => Self::Jump,
            (Self::JumpIf { .. } | Self::CompareJump { .. }, Some(Effect::Branch(false))) => Self::Nop,
            (other, _) => other,
        }
    }

    /// The operation under the edge fact `initialized` (`bytecode::Initialized`): a checked local row on its slot
    /// is the plain row (rule 1, fact elimination), so no tier re-tests the deleted marker the fact rules out.
    #[cfg(not(stencil_build))]
    pub fn initialized(self, initialized: Option<crate::bytecode::InitializedSlot>) -> Self {
        let holds = |slot: u16| initialized.is_some_and(|fact| fact.index() == slot);
        match self {
            Self::LoadLocalChecked {
                destination, slot, ..
            } if holds(slot) => Self::LoadLocalPlain { destination, slot },
            Self::StoreLocalChecked {
                source,
                slot,
                result,
                ..
            } if holds(slot) => Self::StoreLocalPlain {
                source,
                slot,
                result,
            },
            other => other,
        }
    }

    /// The checked local access this operation makes where a tier's fast row over the slot can make it
    /// (`CheckedLocal`): a read into a register that is no numeric local target, a store that defines no
    /// register beside the slot, or the opening of a dead zone. `None` for any other operation.
    pub fn checked_local(&self) -> Option<CheckedLocal> {
        match self {
            Self::LoadLocalChecked { numeric: false, .. } => Some(CheckedLocal::Read),
            Self::StoreLocalChecked {
                result: None,
                initializing,
                ..
            } => Some(CheckedLocal::Write {
                initializing: *initializing,
            }),
            Self::InitializeLocal { .. } => Some(CheckedLocal::Open),
            Operation::Move { .. } | Operation::LoadConst { .. } |
            Operation::LoadLocalPlain { .. } | Operation::StoreLocalPlain { .. } |
            Operation::LoadLocalChecked { .. } | Operation::StoreLocalChecked { .. } |
            Operation::InitializeLocal { .. } | Operation::Jump { .. } | Operation::CountedLoop { .. } |
            Operation::JumpIf { .. } | Operation::LoadThis { .. } | Operation::LoadCallee { .. } |
            Operation::Number { .. } | Operation::RequireObjectCoercible { .. } |
            Operation::RequireIteratorResult { .. } | Operation::LogicalNot { .. } |
            Operation::TypeofIndex { .. } | Operation::TypeofTest { .. } |
            Operation::TypeofString { .. } | Operation::IndexWrite { .. } |
            Operation::AddSite { .. } | Operation::NamingSite { .. } |
            Operation::InstanceOf { .. } | Operation::DirectArray { .. } |
            Operation::ArrayLength { .. } | Operation::TypedLength { .. } |
            Operation::ArrayAppend { .. } | Operation::Allocate { .. } |
            Operation::SuperConstArrayObject2 { .. } | Operation::DefineElement { .. } |
            Operation::Safepoint { .. } | Operation::GuardIdentity { .. } |
            Operation::GuardRealm { .. } | Operation::GuardDeclared { .. } |
            Operation::GuardPrototype { .. } | Operation::GuardShape { .. } |
            Operation::GuardStores { .. } | Operation::BackEdge { .. } |
            Operation::IndexSetHelper { .. } | Operation::LoadName { .. } |
            Operation::Void { .. } | Operation::Unary { .. } | Operation::PropertyKey { .. } |
            Operation::Equality { .. } | Operation::Binary { .. } |
            Operation::LoadEnvLocal { .. } | Operation::StoreEnvLocal { .. } |
            Operation::ArgumentsLength { .. } | Operation::ArgumentGet { .. } |
            Operation::CloneEnv { .. } | Operation::GlobalTypeof { .. } |
            Operation::SetFunctionName { .. } | Operation::GlobalWrite { .. } |
            Operation::GlobalLexicalLoad { .. } | Operation::GlobalLexicalStore { .. } |
            Operation::Protocol { .. } | Operation::ForInNext { .. } |
            Operation::EnumeratedGet { .. } | Operation::FieldStoreMiss { .. } |
            Operation::IteratorCleanupPush { .. } | Operation::IteratorCleanupPop { .. } |
            Operation::StringCaseIndex { .. } | Operation::Suspend { .. } |
            Operation::Nop { .. } | Operation::GetField { .. } | Operation::SetField { .. } |
            Operation::StoreField { .. } | Operation::FieldGetHost { .. } |
            Operation::FieldAdd { .. } | Operation::Delete { .. } |
            Operation::IndexGetHost { .. } | Operation::Call { .. } |
            Operation::SpreadCall { .. } | Operation::SuperCall { .. } |
            Operation::Return { .. } | Operation::Throw { .. } | Operation::ElementRead { .. } |
            Operation::ElementReadOperand { .. } | Operation::IncDecLocal { .. } |
            Operation::ElementWrite { .. } | Operation::LoadCapture { .. } |
            Operation::StoreCapture { .. } | Operation::CompareJump { .. } |
            Operation::WasmFloat { .. } | Operation::WasmInt { .. } | Operation::WasmJump { .. } |
            Operation::BranchTable { .. } | Operation::WasmState { .. } |
            Operation::WasmAccess { .. } | Operation::WasmVector { .. } |
            Operation::Prologue { .. } | Operation::BodyEntry { .. } => None,
        }
    }

    /// The operation under the Static truthiness `truth` of its branch register under the branch's own rule (rule 1,
    /// fact elimination): a conditional jump the fact decides is the jump, or the fall-through (`Nop`), so no tier
    /// tests the register.
    #[cfg(not(stencil_build))]
    pub fn decided(self, truth: Option<bool>) -> Self {
        match (self, truth) {
            (Self::JumpIf { taken, .. }, Some(truth)) if truth == taken => Self::Jump,
            (Self::JumpIf { .. }, Some(_)) => Self::Nop,
            (other, _) => other,
        }
    }

    /// The operation under the layout fact `plans` (rule 1, fact elimination): a field definition (`DefineField`)
    /// whose site has a store plan is that store (`SetField`), since the plan proves the field an own data slot
    /// of the object's layout, where defining it and storing it write the same word.
    #[cfg(not(stencil_build))]
    pub fn defined(self, plans: &impl property::PlanSource) -> Self {
        match self {
            Self::Protocol {
                step: Protocol::Class(protocol_classes::ClassStep::DefineField { atom, site }),
                operands: [Some(value), Some(object)],
                ..
            } if plans.store_plan(site).is_some() => Self::SetField {
                value,
                base: Some(object),
                atom,
                site,
                strict: true,
            },
            other => other,
        }
    }

    /// The operation under the frame's proof `resumes` that an `await` resumes at once with the value it awaits
    /// (rule 1, fact elimination): a value already settled, with no other job or source pending to run first, so
    /// the suspension is the move of that value into the register the activation resumes into.
    #[cfg(not(stencil_build))]
    pub fn resumed(self, resumes: bool) -> Self {
        match self {
            Self::Suspend {
                kind: super::Suspension::Await,
                destination,
                value,
            } if resumes => Self::Move {
                destination,
                source: value,
            },
            other => other,
        }
    }

    /// The operation as a root read where it is a `LoadCapture` (`root`), else unchanged: a row whose
    /// record a walk settled on a root binding decodes its read so (`FLAG_ROOT`).
    pub fn rooted(self) -> Self {
        match self {
            Self::LoadCapture {
                destination,
                depth,
                slot,
                ..
            } => Self::LoadCapture {
                destination,
                depth,
                slot,
                root: true,
            },
            other => other,
        }
    }
}
