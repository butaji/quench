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
        self.project_with(before.arguments(), before.effect())
    }

    /// Only a transfer of a held value disappears. A static return value
    /// cannot discharge a call, a checked access or an observable write.
    #[cfg(not(stencil_build))]
    pub fn transferred(self, proof: Option<&crate::staged::proofs::StaticResult>) -> Self {
        if proof.is_none() {
            return self;
        }
        match self {
            Self::LoadName { .. }
            | Self::LoadEnvLocal { .. }
            | Self::StoreEnvLocal { .. }
            | Self::LoadCapture { .. }
            | Self::StoreCapture { .. }
            | Self::LoadLocalPlain { .. }
            | Self::StoreLocalPlain { .. }
            | Self::Allocate { allocation: Allocation::Closure { .. }, .. } => Self::Nop,
            other => other,
        }
    }

    /// Replay and sealed row projection substitute the same argument window
    /// before applying the effect, retaining the original receiver and result.
    #[cfg(not(stencil_build))]
    pub(in crate::staged) fn project_with(
        self,
        arguments: Option<crate::staged::Arguments>,
        effect: Option<crate::staged::abstract_frame::Effect>,
    ) -> Self {
        let operation = match (arguments, self.gathered_call()) {
            (Some(arguments), None) if let Self::Call(CallOperation::Site(mut site)) = self => {
                site.arguments = arguments;
                Self::Call(CallOperation::Site(site))
            }
            (Some(arguments), Some((call, destination))) => {
                let Some((mut site, _)) = call.applied(destination) else { return self };
                site.arguments = arguments;
                Self::Call(CallOperation::Site(site))
            }
            _ => self,
        };
        operation.specialized(effect)
    }

    /// Reuse the ordinary constant and control rows for effects that the
    /// abstract projection decided completely.
    #[cfg(not(stencil_build))]
    pub fn specialized(self, effect: Option<crate::staged::abstract_frame::Effect>) -> Self {
        use crate::staged::abstract_frame::Effect;
        match (self, effect) {
            // Retain the branch polarity and operands. Only the equality
            // hook disappears, so both forms reuse strict equality.
            (Self::CompareJump { comparison: Comparison::ValueEquality { negated }, left, right, negate },
             Some(Effect::TableIdentity)) => Self::CompareJump {
                comparison: Comparison::Equality { strict: true, negated }, left, right, negate,
            },
            (op @ Self::Binary { destination, left, right, operator }, Some(Effect::TableIdentity)) => {
                let Comparison::ValueEquality { negated } = Comparison::of_operator(operator) else {
                    return op;
                };
                Self::Equality { destination, left, right, strict: true, negated }
            }
            (Self::LoadLocalPlain { destination, slot }, Some(Effect::Environment { write: false, .. })) => {
                Self::LoadEnvLocal { destination, slot }
            }
            (Self::Move { destination, source }, Some(Effect::Environment { slot, write: true, .. })) => {
                Self::StoreEnvLocal { source, slot, result: Some(destination), initialize: false }
            }
            (load @ Self::LoadConst { .. }, Some(Effect::LocalBytes { .. })) => load,
            (_, Some(Effect::Virtual | Effect::LocalBytes { .. })) => Self::Nop,
            (Self::Call(CallOperation::Site(_)), Some(Effect::Pack(Some(_)))) => Self::Nop,
            (Self::Call(CallOperation::Site(site)), Some(Effect::Literal(index))) => Self::LoadConst {
                destination: site.result,
                constant: Constant::text(index),
            },
            (op, effect) => op.constant_effect(effect),
        }
    }

    #[cfg(not(stencil_build))]
    fn constant_effect(self, effect: Option<crate::staged::abstract_frame::Effect>) -> Self {
        use crate::staged::numeric::{ArithmeticOperation, NumberOperation};
        use crate::staged::Invocation;
        use crate::staged::abstract_frame::Effect;
        match (self, effect) {
            (Self::LoadConst { destination, .. }, Some(Effect::Input(crate::staged::abstract_host::Input::FixedArgument(index)))) => {
                Self::LoadConst { destination, constant: Constant::argument(index) }
            }
            (
                Self::LoadConst { destination, .. }
                | Self::LoadCapture { destination, .. }
                | Self::LoadEnvLocal { destination, .. }
                | Self::Number(NumberOperation::Arithmetic(ArithmeticOperation { destination, .. }))
                | Self::Call(CallOperation::Site(Invocation { result: destination, .. })),
                Some(Effect::Constant(value)),
            ) => Self::LoadConst { destination, constant: Constant::untyped(value) },
            (op, effect) => op.value_effect(effect),
        }
    }

    #[cfg(not(stencil_build))]
    fn value_effect(self, effect: Option<crate::staged::abstract_frame::Effect>) -> Self {
        use crate::staged::numeric::{ArithmeticOperation, NumberOperation};
        use crate::staged::Invocation;
        use crate::staged::abstract_frame::Effect;
        match (self, effect) {
            (
                Self::Number(NumberOperation::Arithmetic(ArithmeticOperation { destination, .. }))
                | Self::Call(CallOperation::Site(Invocation { result: destination, .. }))
                | Self::Allocate { destination, .. } | Self::GetField { destination, .. }
                | Self::ElementRead { destination, .. }
                | Self::LoadEnvLocal { destination, .. } | Self::LoadLocalPlain { destination, .. },
                Some(Effect::Alias(source)),
            ) => Self::Move { destination, source },
            (Self::Call(CallOperation::Site(Invocation { result: destination, .. }))
                | Self::Number(NumberOperation::Arithmetic(ArithmeticOperation { destination, .. }))
                | Self::ElementRead { destination, .. }, Some(Effect::Sum(sum))) => Self::Number(sum.operation(destination)),
            (op, effect) => op.control_effect(effect),
        }
    }

    #[cfg(not(stencil_build))]
    fn control_effect(self, effect: Option<crate::staged::abstract_frame::Effect>) -> Self {
        use crate::staged::abstract_frame::Effect;
        match (self, effect) {
            (Self::LoadConst { destination, .. } | Self::Move { destination, .. }, Some(Effect::Align(start))) => {
                Self::Number(start.operation(destination))
            }
            (Self::CountedLoop(mut edge), Some(Effect::Trips(count))) => {
                edge.trips = Some(count);
                Self::CountedLoop(edge)
            }
            (Self::JumpIf { register, taken, .. }, Some(Effect::Predicate(dst))) if register == dst => {
                Self::JumpIf { register, taken, truth: TruthRule::Coercive }
            }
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
            _ => None,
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
