//! Observed assumptions: facts a block relied on that the program can later change (a shape, a
//! callee's identity, a global's value). Edge proofs (types, TS annotations, the source itself)
//! are part of the key and need no entry here; only what a mutation can refute is listed.

use crate::Digest;

/// A dependency's identity, stable across runs: the digest of what it names (a global's name, a
/// shape's construction site), truncated to 64 bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DepId(pub u64);

/// One observed assumption: `dep` had the value whose digest is `observed` when the block was built.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Assumption {
    pub dep: DepId,
    pub observed: u64,
}

impl Assumption {
    /// The facts digest of a set of assumptions, independent of the order they were observed in.
    pub fn digest(assumptions: &mut [Assumption]) -> Digest {
        assumptions.sort_unstable();
        let mut bytes = Vec::with_capacity(assumptions.len() * 16);
        for assumption in assumptions.iter() {
            bytes.extend_from_slice(&assumption.dep.0.to_le_bytes());
            bytes.extend_from_slice(&assumption.observed.to_le_bytes());
        }
        Digest::of(&bytes)
    }
}
