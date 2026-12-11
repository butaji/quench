//! The fact-elimination rewrites of `Operation`: each takes an operation and a fact the tier proved,
//! and answers the operation that fact makes plain.

use super::*;

impl<W, P> Operation<W, P> {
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

    /// The operation under the Static truthiness `truth` of its branch register (rule 1, fact elimination): a
    /// conditional jump the fact decides is the jump, or the fall-through (`Nop`), so no tier tests the register.
    #[cfg(not(stencil_build))]
    pub fn decided(self, truth: Option<bool>) -> Self {
        match (self, truth) {
            (
                Self::JumpIf {
                    taken,
                    truth: super::TruthRule::Coercive,
                    ..
                },
                Some(truth),
            ) if truth == taken => Self::Jump,
            (
                Self::JumpIf {
                    truth: super::TruthRule::Coercive,
                    ..
                },
                Some(_),
            ) => Self::Nop,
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
