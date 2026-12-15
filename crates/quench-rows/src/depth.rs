//! Depths: how much of the program's facts a function's code is specialized on, and the cap a run puts on that depth.
//!
//! One function at four depths. `Depth::Zero` has no facts (the generated executor), `Stencil` the stitched
//! stencils (b-jit), `Full` the facts the whole program gives (u-jit, Cranelift) and `Closed` the closed world
//! (AOT, `quench compile`). A `DepthCap` is the maximum depth a run may use; the cost layer chooses the depth of
//! each function at or below it. A cap is a maximum, never a separate code path.

use crate::lattice::Lattice;

/// A depth of specialization, from no facts to the closed world. Ordered: a deeper depth has more facts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Depth {
    /// Zero facts: the generated executor.
    Zero,
    /// Stencils: the stencil stage (b-jit).
    Stencil,
    /// Full facts: the program's facts over an open world (u-jit, Cranelift).
    Full,
    /// The closed world: every fact of the whole program, compiled ahead (AOT).
    Closed,
}

/// The maximum depth a run may use. The only input of the cost layer's depth choice that is a mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DepthCap(pub Depth);

/// The depths form a chain: `join` is the deeper, `meet` the shallower.
impl Lattice for Depth {
    const TOP: Self = Depth::Closed;
    const BOTTOM: Self = Depth::Zero;

    fn join(self, other: Self) -> Self {
        self.max(other)
    }

    fn meet(self, other: Self) -> Self {
        self.min(other)
    }
}

impl DepthCap {
    /// `--no-jit`: the executor alone.
    pub const NO_JIT: Self = Self(Depth::Zero);
    /// `--b-jit`: stencils at most.
    pub const B_JIT: Self = Self(Depth::Stencil);
    /// `--u-jit`: full facts at most.
    pub const U_JIT: Self = Self(Depth::Full);
    /// No flag: the cost layer chooses up to full facts.
    pub const DEFAULT: Self = Self(Depth::Full);
    /// `quench compile`: the closed world.
    pub const COMPILE: Self = Self(Depth::Closed);

    /// Whether a run under this cap may use depth `d`.
    pub const fn allows(self, d: Depth) -> bool {
        d as u8 <= self.0 as u8
    }
}

impl Default for DepthCap {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lattice::assert_laws;

    #[test]
    fn depths_are_a_chain_lattice() {
        assert_laws(&[Depth::Zero, Depth::Stencil, Depth::Full, Depth::Closed]);
    }

    #[test]
    fn a_cap_allows_every_depth_up_to_itself() {
        assert!(DepthCap::NO_JIT.allows(Depth::Zero));
        assert!(!DepthCap::NO_JIT.allows(Depth::Stencil));
        assert!(DepthCap::B_JIT.allows(Depth::Stencil));
        assert!(!DepthCap::B_JIT.allows(Depth::Full));
        assert!(DepthCap::DEFAULT.allows(Depth::Full));
        assert!(!DepthCap::DEFAULT.allows(Depth::Closed));
        assert!(DepthCap::COMPILE.allows(Depth::Closed));
        assert_eq!(DepthCap::default(), DepthCap::DEFAULT);
    }
}
