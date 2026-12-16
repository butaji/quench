//! Proofs: a fact an edge checked of a subject. `Fact` is sealed to this crate, and its check (`Holds`) is crate-private,
//! so no other crate can decide a fact or mint a `Proven`. A proof anywhere in the workspace is one a prover of this
//! crate made, and a core crate only ever receives it.

/// The seal of `Fact`. Crate-private: no other crate can name it, so no other crate can implement `Fact`.
pub(crate) mod sealed {
    pub trait Sealed {}
}

/// A fact about a non-word subject: a site's shape, the closed world. Word facts are `Word`s, carried by `Value<F>`.
/// A fact is a value, never a proof of itself: only `check` turns one into a `Proven`.
pub trait Fact: sealed::Sealed {
    /// What the fact is about. A proof keeps its subject, so the subject is cheap to copy (a raw word, a record id).
    type Subject: Clone;
}

/// The check of a fact. Crate-private, so the predicate that decides a fact is reachable only through `check`.
pub(crate) trait Holds: Fact {
    /// Whether `subject` has this fact.
    fn holds(&self, subject: &Self::Subject) -> bool;
}

/// The one check every prover runs: the proof exists only where the fact holds.
#[must_use]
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
///
/// Linear: no `Clone`, no `Copy`. A proof is moved into the one place that keeps it (`specialization::observe`, which
/// keeps it in the `Observation` its rewrites discharge, or `Stable::proved`), so it backs at most one of them.
#[must_use = "a proof backs one observation or stable value; move it into `observe` or `Stable::proved`"]
pub struct Proven<F: Fact> {
    fact: F,
    subject: F::Subject,
}

impl<F: Fact> Proven<F> {
    /// The fact, carrying any data it names.
    pub fn fact(&self) -> &F {
        &self.fact
    }
    /// The subject the proof holds of (for a value fact, the raw word).
    pub fn subject(&self) -> &F::Subject {
        &self.subject
    }
    /// The subject, moved out of the proof: the proof is consumed.
    pub fn into_subject(self) -> F::Subject {
        self.subject
    }
    /// Drops the proof. The only way to discard one: a proof is never dropped silently.
    pub fn forget(self) -> F::Subject {
        self.subject
    }
}

/// Defines a fact whose test is a pure function of its subject: its marker, its `Sealed`, `Fact` and `Holds` impls
/// (`holds` is the body, with the subject bound by reference), and, when named, its prover over `check`.
macro_rules! pure_fact {
    ($(#[$meta:meta])* $marker:ident, $subject:ty, |$s:ident| $holds:expr $(, $prover:ident)?) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub struct $marker;
        impl $crate::proof::sealed::Sealed for $marker {}
        impl $crate::proof::Fact for $marker {
            type Subject = $subject;
        }
        impl $crate::proof::Holds for $marker {
            fn holds(&self, $s: &$subject) -> bool {
                $holds
            }
        }
        $(
            pub fn $prover($s: $subject) -> Option<$crate::proof::Proven<$marker>> {
                $crate::proof::check($marker, $s)
            }
        )?
    };
}
pub(crate) use pure_fact;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::ClosedWorld;

    #[test]
    fn a_proof_exists_only_where_the_fact_holds() {
        let proof = check(ClosedWorld, None).expect("a closed program");
        assert_eq!(*proof.subject(), None);
        assert!(check(ClosedWorld, Some("eval")).is_none());
    }
}
