//! Proofs: a fact an edge checked of a subject. `Fact` is sealed to this crate, and its check (`Holds`) is crate-private,
//! so no other crate can decide a fact or mint a `Proven`. A proof anywhere in the workspace is one a prover of this
//! crate made, and a core crate only ever receives it.

/// The seal of `Fact`. Crate-private: no other crate can name it, so no other crate can implement `Fact`.
pub(crate) mod sealed {
    pub trait Sealed {}
}

/// A fact about a subject: a type, a shape, a range. Checking it is the edge's job, once.
pub trait Fact: sealed::Sealed + Copy {
    /// What the fact is about. A proof keeps its subject, so the subject is cheap to copy (a raw word, a record id).
    type Subject: Clone;
}

/// The check of a fact. Crate-private, so the predicate that decides a fact is reachable only through `check`.
pub(crate) trait Holds: Fact {
    /// Whether `subject` has this fact.
    fn holds(self, subject: &Self::Subject) -> bool;
}

/// The one check every prover runs: the proof exists only where the fact holds.
pub(crate) fn check<F: Holds>(fact: F, subject: F::Subject) -> Option<Proven<F>> {
    let holds = fact.holds(&subject);
    check_with(fact, subject, holds)
}

/// The proof of a fact that holds of its subject by construction: the caller's answer is the fact, never refused.
pub(crate) fn proven<F: Fact>(fact: F, subject: F::Subject) -> Proven<F> {
    Proven { fact, subject }
}

/// The proof of a fact whose check the prover made itself (it reads a table, or the runtime's reads): the proof
/// exists only where `holds` is true. Crate-private, so the caller's `holds` is always one of this crate's provers'.
pub(crate) fn check_with<F: Fact>(fact: F, subject: F::Subject, holds: bool) -> Option<Proven<F>> {
    holds.then(|| Proven { fact, subject })
}

/// A fact an edge proved of a subject. No public constructor: holding one is the proof.
#[derive(Clone)]
pub struct Proven<F: Fact> {
    fact: F,
    subject: F::Subject,
}

impl<F: Fact> Proven<F> {
    /// The fact, carrying any data it names.
    pub fn fact(&self) -> F {
        self.fact
    }
    /// The subject the proof holds of (for a value fact, the raw word).
    pub fn subject(&self) -> &F::Subject {
        &self.subject
    }
    /// Drops the proof. The only way to discard one: a proof is never dropped silently.
    pub fn forget(self) -> F::Subject {
        self.subject
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fact::Int32;

    #[test]
    fn a_proof_exists_only_where_the_fact_holds() {
        let word = crate::encoding::int_bits(3);
        let proof = check(Int32, word).expect("3 is an int32");
        assert_eq!(*proof.subject(), word);
        assert!(check(Int32, 3).is_none());
        assert!(check(Int32, 0.5f64.to_bits()).is_none());
    }
}
