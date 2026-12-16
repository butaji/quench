//! A term's type is its fact signature (spec decision 11): input facts with their binding
//! times, output facts, effects and cost. Composition type-checks by fact entailment.

use quench_lifetime::lifetime::Regions;

use crate::Facts;

/// A binding time: 0 is run time, n + 1 is the stage that generates stage n. A generator's
/// type takes a term at stage n + 1 to a term at stage n.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Stage(pub u8);

/// What evaluating a term may do (a set: union composes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Effects(pub u8);

impl Effects {
    pub const PURE: Self = Self(0);
    pub const READ: Self = Self(1);
    pub const WRITE: Self = Self(1 << 1);
    pub const ALLOCATE: Self = Self(1 << 2);
    pub const CALL: Self = Self(1 << 3);
    pub const RAISE: Self = Self(1 << 4);
    /// Captures or resumes a delimited continuation.
    pub const CONTROL: Self = Self(1 << 5);

    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub const fn within(self, other: Self) -> bool {
        self.0 & !other.0 == 0
    }
}

/// One input: the facts it needs and when it is known.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Input {
    pub facts: Facts,
    pub stage: Stage,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Signature {
    pub inputs: Box<[Input]>,
    pub output: Facts,
    pub effects: Effects,
    /// Estimated instructions per evaluation, a fact the cost rule reads.
    pub cost: u32,
}

impl Signature {
    /// Knows nothing: any output, any effect. Every term starts here and its facts rise.
    pub fn any() -> Self {
        Self {
            inputs: Box::new([]),
            output: Facts::any(),
            effects: Effects(u8::MAX),
            cost: 0,
        }
    }

    /// A term with no inputs whose value has `output`.
    pub fn value(output: Facts) -> Self {
        Self {
            inputs: Box::new([]),
            output,
            effects: Effects::PURE,
            cost: 0,
        }
    }

    /// `self` then `next`, its output feeding `next`'s first input; `None` when the output
    /// does not entail what `next` needs.
    pub fn then(&self, next: &Self, regions: &Regions) -> Option<Self> {
        let (first, rest) = next.inputs.split_first()?;
        self.output.entails(&first.facts, regions).then(|| Self {
            inputs: self.inputs.iter().chain(rest).cloned().collect(),
            output: next.output.clone(),
            effects: self.effects.with(next.effects),
            cost: self.cost.saturating_add(next.cost),
        })
    }
}

/// An interned signature.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SigId(pub u32);

impl SigId {
    /// `Signature::any()`, interned first in every term store.
    pub const ANY: Self = Self(0);
}
