//! Snapshots: what a program is specialized against, observed at one point. Immutable: the fields are private and
//! only the constructors and getters touch them. A proof is minted only from an edge's
//! `Proven`, and every stable value and proof carries the (dependency, generation) it rests on.

use crate::binding::{Dep, Dyn, Evidence, Fact, Proven, Stable, Stamp, Static};
use crate::projection::Facts;
use crate::spec::Extends;
use crate::specialization::{SiteFact, Specialization};
use quench_edge::ClosedWorld;

/// A fact an edge proved, the one name a snapshot and its projections use for it: a site's fact or the closed world.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProvenFact {
    Site(SiteFact),
    ClosedWorld,
}

impl From<SiteFact> for ProvenFact {
    fn from(fact: SiteFact) -> Self {
        Self::Site(fact)
    }
}

impl From<ClosedWorld> for ProvenFact {
    fn from(_: ClosedWorld) -> Self {
        Self::ClosedWorld
    }
}

/// A fact an edge proved, valid while the stamp's generation holds. It keeps the fact its `Proven` named: the
/// fact is read from the proof, never supplied beside it.
#[derive(Debug, PartialEq, Eq)]
pub struct Proof {
    fact: ProvenFact,
    stamp: Stamp,
}

impl From<Specialization> for Proof {
    fn from(site: Specialization) -> Self {
        Self { fact: site.fact().into(), stamp: site.stamp() }
    }
}

impl Proof {
    /// Share the same fact and stamp between independently owned snapshots.
    pub fn share(&self) -> Self {
        Self { fact: self.fact, stamp: self.stamp }
    }

    /// The fact `proven` proves, resting on `stamp`. The `Proven` is borrowed: its owner keeps it, so the rewrites
    /// the fact licenses discharge from it (`specialization::Observation`).
    pub fn new<F: Fact + Copy + Into<ProvenFact>>(proven: &Proven<F>, stamp: Stamp) -> Self {
        Self { fact: (*proven.fact()).into(), stamp }
    }
    pub fn fact(&self) -> ProvenFact {
        self.fact
    }
    pub fn stamp(&self) -> Stamp {
        self.stamp
    }
}

/// The values a program is specialized against: build-time values, stable values with their dependency, the dynamic
/// operands a residual reads at run time, and the facts an edge proved.
#[derive(Debug, PartialEq, Eq)]
pub struct Snapshot {
    statics: Vec<Static<u64>>,
    stable: Vec<Stable<u64, Dep>>,
    dynamic: Vec<Dyn<u64>>,
    proofs: Evidence<Proof>,
}

impl Snapshot {
    /// Quickening and closed-world AOT both specialize on a single proof.
    #[inline]
    pub fn single(proof: Proof) -> Self {
        Self { statics: Vec::new(), stable: Vec::new(), dynamic: Vec::new(), proofs: Evidence::One(proof) }
    }

    pub fn new(
        statics: Vec<Static<u64>>,
        stable: Vec<Stable<u64, Dep>>,
        dynamic: Vec<Dyn<u64>>,
        proofs: Vec<Proof>,
    ) -> Self {
        let proofs = match <[Proof; 1]>::try_from(proofs) {
            Ok([one]) => Evidence::One(one),
            Err(group) => Evidence::Group(group.into_boxed_slice()),
        };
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
        self.proofs.as_slice()
    }
    /// Whether there is anything to fold: a static, a stable value, or a proof.
    pub fn has_foldable(&self) -> bool {
        !(self.statics.is_empty() && self.stable.is_empty() && self.proofs().is_empty())
    }
    /// Every (dependency, generation) the snapshot's folds rest on, each once: a stable value and a proof may share one.
    pub fn stamps(&self) -> Vec<Stamp> {
        let stable =
            self.stable.iter().map(|value| Stamp { dependency: value.dependency(), generation: value.generation() });
        let proofs = self.proofs().iter().map(Proof::stamp);
        Stamp::canonical(stable.chain(proofs).collect())
    }
}

impl Facts for Snapshot {
    fn holds(&self, fact: ProvenFact) -> bool {
        self.proofs().iter().any(|proof| proof.fact() == fact)
    }
}

/// Zero facts is the interpreter's depth: every snapshot extends the empty one, which holds nothing to fold.
impl Extends<()> for Snapshot {
    fn embed((): ()) -> Self {
        Self::new(Vec::new(), Vec::new(), Vec::new(), Vec::new())
    }

    fn forget(self) {}
}
