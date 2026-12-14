//! Projections: the tiers. A tier's only input is a combinator over rows and the facts it may assume; its output is
//! its residual (the interpreter's installed lane records, the b-jit's stitched stencils, the u-jit's and AOT's
//! Cranelift functions). Implementations are sealed by `quench_stack::projection!` (`Concrete`, `StencilStage`,
//! `Emit`): a tier that is not a projection of the staged rows does not type.

use crate::Combinator;
use crate::region::Region;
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

/// The facts a projection may assume: proven at edges, never checked again in the residual.
pub trait Facts {
    fn holds(&self, fact: u32) -> bool;
    /// Whether `fact` holds at a program point (a closed program's per-point facts); by default, wherever it holds.
    fn holds_at(&self, fact: u32, point: crate::region::Point) -> bool {
        let _ = point;
        self.holds(fact)
    }
}

/// A tier: specializes rows on facts. The one entry each tier has; raw emitters are private to its implementation.
pub trait Projection: Sealed {
    const TIER: Tier;
    /// The closed program in its native row representation, including operands and control flow.
    type Program;
    /// What the tier makes: a residual it can install and run.
    type Residual;
    /// Why a combinator has no residual on this tier yet (a row with no projection here): data, never a fallback path.
    type Refusal;
    fn project(
        &mut self,
        rows: &Combinator,
        facts: &impl Facts,
    ) -> Result<Self::Residual, Self::Refusal>;
    /// A region (a JIT's loop or body region): its blocks projected with their edges.
    fn project_region(
        &mut self,
        region: &Region,
        facts: &impl Facts,
    ) -> Result<Self::Residual, Self::Refusal>;
    /// A whole closed program (AOT): every function's region, facts per point.
    fn project_program(
        &mut self,
        program: &Self::Program,
        facts: &impl Facts,
    ) -> Result<Self::Residual, Self::Refusal>;
}
