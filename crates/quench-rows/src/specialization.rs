//! Specialization as one shared abstraction: what a site has been proven to see (its shape, its operand kinds, its
//! call target, its integer range), bound to registry evidence. The interpreter's quickened forms, its inline
//! caches, the b-jit, the u-jit and AOT all read a site's `Specialization` and nothing else; none of them keeps its
//! own feedback, memo or site table. A `Specialization` is made only by `Registry::observe`, which checks the fact
//! at an edge (`Edge::check`) and issues evidence at the subject's current generation, so a specialization is a
//! proof, and invalidating its subject retires every plan built on it (`Registry::invalidate`).

use crate::binding::{Edge, Fact};
use crate::evidence::{Evidence, Registry, Subject};
use crate::region::Instr;

/// A site: an instruction of a function, the place a specialization is about.
pub type Site = Instr;

/// What a site was seen to do. One lattice for every tier: a tier asks for the fact, never for a tier's own record.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SiteFact {
    /// The receiver's shape (a layout id): its field offsets are constants under this fact.
    Shape(u32),
    /// The operands' kinds, packed one class per nibble (int32, number, string, object, ...).
    Operands(u16),
    /// The one callee the site calls.
    Target(u32),
    /// An int32 range the site's result stays in.
    Range { low: i32, high: i32 },
}

/// What an edge observed at a site, for a fact to be checked against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Observed {
    Shape(u32),
    Operands(u16),
    Target(u32),
    Int(i32),
}

impl Fact for SiteFact {
    type Subject = Observed;
    fn holds(self, seen: &Observed) -> bool {
        match (self, *seen) {
            (SiteFact::Shape(fact), Observed::Shape(seen)) => fact == seen,
            (SiteFact::Operands(fact), Observed::Operands(seen)) => fact & seen == seen,
            (SiteFact::Target(fact), Observed::Target(seen)) => fact == seen,
            (SiteFact::Range { low, high }, Observed::Int(seen)) => (low..=high).contains(&seen),
            _ => false,
        }
    }
}

/// A site's proven fact and the evidence it rests on. No public constructor: `Registry::observe` makes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Specialization {
    site: Site,
    fact: SiteFact,
    evidence: Evidence,
}

impl Specialization {
    pub const fn site(&self) -> Site {
        self.site
    }
    pub const fn fact(&self) -> SiteFact {
        self.fact
    }
    /// The dependency handle: a plan that folds this fact carries it, and `install` checks it is current.
    pub const fn evidence(&self) -> Evidence {
        self.evidence
    }
    /// The subject whose change retires everything built on this specialization.
    pub const fn subject(&self) -> Subject {
        self.evidence.subject()
    }
}

impl Registry {
    /// The edge: checks `fact` against what `site` saw and, if it holds, issues a specialization bound to `subject`
    /// at its current generation. The only constructor of `Specialization`.
    pub fn observe(
        &self,
        edge: &Edge<'_>,
        site: Site,
        subject: Subject,
        fact: SiteFact,
        seen: &Observed,
    ) -> Option<Specialization> {
        edge.check(fact, seen)?;
        Some(Specialization {
            site,
            fact,
            evidence: self.issue(subject),
        })
    }
}
