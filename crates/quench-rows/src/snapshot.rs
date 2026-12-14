//! Snapshots: what a program is specialized against, observed at one point. Immutable: the fields are private and
//! only `Snapshot::new` (the runtime's observation) and the getters touch them. A proof is minted only from an edge's
//! `Proven`, and every stable value and proof carries the (dependency, generation) it rests on.

use crate::binding::{Dep, Dyn, Fact, Proven, Stable, Stamp, Static};
use crate::projection::Facts;

/// A fact an edge proved, valid while the stamp's generation holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Proof {
    fact: u32,
    stamp: Stamp,
}

impl Proof {
    /// `fact` as `proven` by an edge, resting on `stamp`. The `Proven` argument is the only proof of the fact.
    pub fn new<F: Fact>(fact: u32, proven: Proven<'_, F>, stamp: Stamp) -> Self {
        let _ = proven;
        Self { fact, stamp }
    }
    pub fn fact(self) -> u32 {
        self.fact
    }
    pub fn stamp(self) -> Stamp {
        self.stamp
    }
}

/// The values a program is specialized against: build-time values, stable values with their dependency, the dynamic
/// operands a residual reads at run time, and the facts an edge proved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    statics: Vec<Static<u64>>,
    stable: Vec<Stable<u64, Dep>>,
    dynamic: Vec<Dyn<u64>>,
    proofs: Vec<Proof>,
}

impl Snapshot {
    pub fn new(
        statics: Vec<Static<u64>>,
        stable: Vec<Stable<u64, Dep>>,
        dynamic: Vec<Dyn<u64>>,
        proofs: Vec<Proof>,
    ) -> Self {
        Self { statics, stable, dynamic, proofs }
    }
    pub fn statics(&self) -> &[Static<u64>] {
        &self.statics
    }
    pub fn stable(&self) -> &[Stable<u64, Dep>] {
        &self.stable
    }
    pub fn dynamic(&self) -> &[Dyn<u64>] {
        &self.dynamic
    }
    pub fn proofs(&self) -> &[Proof] {
        &self.proofs
    }
    /// Whether there is anything to fold: a static, a stable value, or a proof.
    pub fn has_foldable(&self) -> bool {
        !(self.statics.is_empty() && self.stable.is_empty() && self.proofs.is_empty())
    }
    /// Every (dependency, generation) the snapshot's folds rest on, each once: a stable value and a proof may share one.
    pub fn stamps(&self) -> Vec<Stamp> {
        let stable =
            self.stable.iter().map(|value| Stamp { dependency: value.dependency(), generation: value.generation() });
        let mut stamps: Vec<Stamp> = Vec::new();
        for stamp in stable.chain(self.proofs.iter().map(|proof| proof.stamp())) {
            if !stamps.contains(&stamp) {
                stamps.push(stamp);
            }
        }
        stamps
    }
}

impl Facts for Snapshot {
    fn holds(&self, fact: u32) -> bool {
        self.proofs.iter().any(|proof| proof.fact() == fact)
    }
}
