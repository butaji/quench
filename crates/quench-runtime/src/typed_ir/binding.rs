//! Binding times, the proofs that hold facts of each, and Ershov's division over them.

/// The Ershov division of a source fact. Location and Site fix an address or
/// feedback index, never the contents read from it. Stable is heap state that rarely
/// changes (a prototype's value, a shape's layout, a callee's identity): a specializer
/// folds it as a constant only under a code dependency, whose change retires the code
/// instead of a guard at each use (AGENTS.md, Execution laws 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindingTime {
    Static,
    Location,
    Stable,
    Site,
    Dynamic,
}

/// Proof obligations are part of IR, not inferred from the selected encoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Proof {
    Static,
    CanonicalValue,
    EntryGuard,
    Definition,
    /// A code dependency on the fact's subject: its change retires the code that holds it.
    Dependency,
}

/// Which binding times a specializer treats as known (Ershov's division).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Division {
    /// Build-time facts only: static inputs and storage locations. An AOT image
    /// with no frozen facts folds nothing else.
    Offline,
    /// Also Stable heap facts, each under a code dependency whose change retires
    /// the code, but no feedback site contents: the AOT image's whole-program
    /// division. The facts come from the closed program, not from a training run.
    Frozen,
    /// Also the contents of feedback sites, each behind a guard whose failure
    /// resumes the interpreter at the exact PC, and Stable heap facts under a
    /// code dependency: the JIT's regions.
    Online,
}

impl Division {
    pub const fn folds(self, time: BindingTime) -> bool {
        match time {
            BindingTime::Static | BindingTime::Location => true,
            BindingTime::Stable => matches!(self, Self::Frozen | Self::Online),
            BindingTime::Site => matches!(self, Self::Online),
            BindingTime::Dynamic => false,
        }
    }
}

/// How an `EntryGuard` or `CanonicalValue` witness establishes a location or site fact.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SiteProof {
    EntryGuard,
    CanonicalValue,
}

/// Algebraic pairing of a [`BindingTime`] with its legal [`Proof`] witness.
///
/// Only 7 of the 25 `(BindingTime, Proof)` pairs are valid; representing them directly makes
/// illegal provenance combinations unrepresentable where `VerifiedFact` or planners construct them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provenance {
    Static,
    Location(SiteProof),
    Stable,
    Site(SiteProof),
    Dynamic,
}

impl Provenance {
    /// Returns the single valid [`Provenance`] for `(binding, proof)`, or `None` if illegal.
    pub const fn from_parts(binding: BindingTime, proof: Proof) -> Option<Self> {
        match (binding, proof) {
            (BindingTime::Static, Proof::Static) => Some(Self::Static),
            (BindingTime::Location, Proof::EntryGuard) => Some(Self::Location(SiteProof::EntryGuard)),
            (BindingTime::Location, Proof::CanonicalValue) => {
                Some(Self::Location(SiteProof::CanonicalValue))
            }
            (BindingTime::Stable, Proof::Dependency) => Some(Self::Stable),
            (BindingTime::Site, Proof::EntryGuard) => Some(Self::Site(SiteProof::EntryGuard)),
            (BindingTime::Site, Proof::CanonicalValue) => {
                Some(Self::Site(SiteProof::CanonicalValue))
            }
            (BindingTime::Dynamic, Proof::Definition) => Some(Self::Dynamic),
            _ => None,
        }
    }

    pub const fn binding_time(self) -> BindingTime {
        match self {
            Self::Static => BindingTime::Static,
            Self::Location(_) => BindingTime::Location,
            Self::Stable => BindingTime::Stable,
            Self::Site(_) => BindingTime::Site,
            Self::Dynamic => BindingTime::Dynamic,
        }
    }

    pub const fn proof(self) -> Proof {
        match self {
            Self::Static => Proof::Static,
            Self::Location(SiteProof::EntryGuard) | Self::Site(SiteProof::EntryGuard) => {
                Proof::EntryGuard
            }
            Self::Location(SiteProof::CanonicalValue) | Self::Site(SiteProof::CanonicalValue) => {
                Proof::CanonicalValue
            }
            Self::Stable => Proof::Dependency,
            Self::Dynamic => Proof::Definition,
        }
    }

    pub const fn folds_under(self, division: Division) -> bool {
        division.folds(self.binding_time())
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;

    #[test]
    fn stable_facts_are_proved_by_dependencies_alone() {
        let callee = Type::function(Value::direct_function(7)).unwrap();
        let fact = Fact {
            ty: callee,
            representation: Representation::Tagged,
            binding: BindingTime::Stable,
            proof: Proof::Dependency,
            projection: Projection::Exact,
        };
        assert!(
            fact.verify(),
            "a callee's identity is stable under its dependency"
        );
        assert!(VerifiedFact::static_fact(callee, Representation::Tagged).is_none());
        let verified = VerifiedFact::stable(callee, Representation::Tagged).unwrap();
        assert_eq!(verified.provenance(), Provenance::Stable);
        for proof in [
            Proof::Static,
            Proof::CanonicalValue,
            Proof::EntryGuard,
            Proof::Definition,
        ] {
            assert!(
                !Fact { proof, ..fact }.verify(),
                "{proof:?} does not hold a stable fact"
            );
        }
        for binding in [
            BindingTime::Static,
            BindingTime::Location,
            BindingTime::Site,
            BindingTime::Dynamic,
        ] {
            assert!(
                !Fact { binding, ..fact }.verify(),
                "only a stable fact rests on a dependency: {binding:?}"
            );
        }
    }
}
