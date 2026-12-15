//! Projections: the tiers. A tier is a specializer (`spec`): its input is code and the snapshot's facts it may assume;
//! its output is its residual (the interpreter's installed lane records, the b-jit's stitched stencils, the u-jit's and
//! AOT's Cranelift functions) with those facts. Implementations are sealed by `quench_stack::projection!` (`Concrete`,
//! `StencilStage`, `Emit`): a tier that is not a projection of the staged rows does not type.

use crate::snapshot::{ProvenFact, Snapshot};
use crate::spec::Spec;
use quench_stack::projection::Sealed;

/// The tiers. `UJit` and `Aot` are one projection (`Emit`) over an open and a closed world.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    /// The default mode: routes each function by predicted cost among the others, so it is no single projection.
    Default,
    Interp,
    BJit,
    UJit,
    Aot,
}

impl Tier {
    /// The depth the tier specializes at; `None` for `Default`, a policy that chooses a depth per function.
    pub const fn depth(self) -> Option<crate::depth::Depth> {
        use crate::depth::Depth;
        match self {
            Tier::Default => None,
            Tier::Interp => Some(Depth::Zero),
            Tier::BJit => Some(Depth::Stencil),
            Tier::UJit => Some(Depth::Full),
            Tier::Aot => Some(Depth::Closed),
        }
    }

    /// The projection of the staged rows the tier is; `None` for `Default`, which routes among the others.
    pub const fn projection(self) -> Option<quench_stack::projection::Projection> {
        use quench_stack::projection::Projection as P;
        match self {
            Tier::Default => None,
            Tier::Interp => Some(P::Concrete),
            Tier::BJit => Some(P::StencilStage),
            Tier::UJit | Tier::Aot => Some(P::Emit),
        }
    }
}

/// The facts a projection may assume: proven at edges, never checked again in the residual.
pub trait Facts {
    fn holds(&self, fact: ProvenFact) -> bool;
    /// Whether `fact` holds at a program point (a closed program's per-point facts); by default, wherever it holds.
    fn holds_at(&self, fact: ProvenFact, point: crate::region::Point) -> bool {
        let _ = point;
        self.holds(fact)
    }
}

/// A tier: a specializer of code `C` on the snapshot's facts. Its code is the residual (`Spec::Code`), and its facts are
/// the snapshot passed through. The one entry each tier has; raw emitters are private to its implementation.
pub trait Projection<C>: Sealed + for<'s> Spec<C, &'s Snapshot, Facts = &'s Snapshot> {
    const TIER: Tier;
}
