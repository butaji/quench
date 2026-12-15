//! Abstraction: facts computed from a snapshot without effects. An `Abstraction` is a pure function of what the program
//! was observed to be, so its result is memoizable on the snapshot's stamps alone (`lifecycle::abstraction_plan`).

use crate::projection::Facts;
use crate::snapshot::{ProvenFact, Snapshot};

/// Facts computed from a snapshot. No effects: it returns its facts, never a `M`.
pub trait Abstraction {
    type Facts: Facts;
    fn abstract_(&self, snapshot: &Snapshot) -> Self::Facts;
}

/// The facts, proved by an edge, that an abstraction computed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FactSet(Vec<ProvenFact>);

impl Facts for FactSet {
    fn holds(&self, fact: ProvenFact) -> bool {
        self.0.contains(&fact)
    }
}

/// The facts the snapshot's edges proved: the one abstraction every tier starts from.
pub struct Proofs;

impl Abstraction for Proofs {
    type Facts = FactSet;
    fn abstract_(&self, snapshot: &Snapshot) -> FactSet {
        FactSet(snapshot.proofs().iter().map(|proof| proof.fact()).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::binding::{Dep, Generation, Space};
    use crate::specialization::SiteFact;
    use crate::testing::observed;

    #[test]
    fn proofs_abstract_the_facts_an_edge_proved() {
        let snapshot = observed(Dep::owner(Space::from_raw(9), 7), Generation::INITIAL);
        let facts = Proofs.abstract_(&snapshot);
        assert!(facts.holds(ProvenFact::Site(SiteFact::Target(4))));
        assert!(!facts.holds(ProvenFact::Site(SiteFact::Target(5))));
    }
}
