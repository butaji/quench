//! Projections: the tiers. A tier's only input is a combinator over rows and the facts it may assume; its output is
//! its residual (the interpreter's installed lane records, the b-jit's stitched stencils, the u-jit's and AOT's
//! Cranelift functions). Implementations are sealed by `quench_stack::projection!` (`Concrete`, `StencilStage`,
//! `Emit`): a tier that is not a projection of the staged rows does not type.

use crate::Combinator;
use crate::region::{Point, Program, Region};
use quench_stack::projection::Sealed;

/// The four tiers. `UJit` and `Aot` are one projection (`Emit`) over an open and a closed world.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    Interp,
    BJit,
    UJit,
    Aot,
}

impl Tier {
    /// The projection of the staged rows the tier is.
    pub const fn projection(self) -> quench_stack::projection::Projection {
        use quench_stack::projection::Projection as P;
        match self {
            Tier::Interp => P::Concrete,
            Tier::BJit => P::StencilStage,
            Tier::UJit | Tier::Aot => P::Emit,
        }
    }
}

/// Immutable snapshots. A fact lookup cannot invoke a callback into a running VM.
#[derive(Clone, Copy, Default)]
pub struct Facts<'a> {
    pub global: &'a [u32],
    pub local: &'a [(Point, u32)],
}

impl Facts<'_> {
    pub fn holds(&self, fact: u32) -> bool {
        self.global.contains(&fact)
    }

    pub fn holds_at(&self, fact: u32, point: Point) -> bool {
        self.holds(fact) || self.local.contains(&(point, fact))
    }
}

mod sealed {
    pub trait Input {}
}

impl sealed::Input for Combinator {}
impl sealed::Input for Region {}
impl sealed::Input for Program {}

/// A whole program in its source representation. The projection fixes the exact
/// source type, so an emitter can borrow it without materializing a second CFG.
pub struct ProgramRef<'a, Source>(pub &'a Source);

impl<Source> sealed::Input for ProgramRef<'_, Source> {}

/// Each projection chooses its input shape once. A whole-program emitter cannot be
/// asked to project a lone row. Installation is outside this read-only interface.
pub trait Projection: Sealed {
    const TIER: Tier;
    type Input: sealed::Input;
    type Residual;
    type Refusal;

    fn project(&self, input: &Self::Input, facts: Facts<'_>) -> Result<Self::Residual, Self::Refusal>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BlockId, FunctionId};

    #[test]
    fn local_facts_never_escape_their_point() {
        let here = Point { function: FunctionId(0), block: BlockId(0) };
        let next = Point { block: BlockId(1), ..here };
        let facts = Facts { global: &[1], local: &[(here, 2)] };
        assert!(facts.holds_at(1, next));
        assert!(facts.holds_at(2, here));
        assert!(!facts.holds_at(2, next));
        assert!(!facts.holds(2));
    }
}
