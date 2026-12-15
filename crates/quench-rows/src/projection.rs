//! Projections: the tiers. A tier's only input is a combinator over rows and the facts it may assume; its output is
//! its residual (the interpreter's installed lane records, the b-jit's stitched stencils, the u-jit's and AOT's
//! Cranelift functions). Implementations are sealed by `quench_stack::projection!` (`Concrete`, `StencilStage`,
//! `Emit`): a tier that is not a projection of the staged rows does not type.

use crate::Combinator;
use crate::region::Region;
use crate::snapshot::ProvenFact;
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

/// The run-time exits a residual keeps, counted by class as the b-jit census does (`QUENCH_BJIT_EXIT_KINDS`, classed
/// by `link.rs`'s `exit_class`):
/// - `guards`: a guard that leaves the code. A Jones-optimal residual keeps none, since the facts decide every guard
///   it runs.
/// - `statuses`: a helper's status, a semantic outcome the program observes (an exception, a completion). Kept.
/// - `misses`: a fast arm's miss into its helper, a demand-driven continuation for an input the facts leave open.
///   Kept, because the residual is still optimal for the facts it was specialized on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Exits {
    pub guards: usize,
    pub statuses: usize,
    pub misses: usize,
}

/// A residual that counts its own run-time exits.
pub trait ResidualExits {
    fn exits(&self) -> Exits;
}

/// A residual certified Jones-optimal: it keeps no guard exit. Its only constructor is `certify`, so a residual with
/// a guard exit has no type that `JonesOptimal` names.
#[derive(Debug)]
pub struct JonesOptimal<R>(R);

impl<R> JonesOptimal<R> {
    /// The certified residual.
    pub fn residual(&self) -> &R {
        &self.0
    }
}

impl<R: AsRef<T>, T: ?Sized> AsRef<T> for JonesOptimal<R> {
    fn as_ref(&self) -> &T {
        self.0.as_ref()
    }
}

/// Certifies `residual` Jones-optimal when it keeps no guard exit. Otherwise returns its exit count, the evidence that
/// refuses it.
pub fn certify<R: ResidualExits>(residual: R) -> Result<JonesOptimal<R>, Exits> {
    let exits = residual.exits();
    if exits.guards == 0 {
        Ok(JonesOptimal(residual))
    } else {
        Err(exits)
    }
}
