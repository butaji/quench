//! The proof tables a plan names its proofs through (`ProofTable`). A proof is linear, so a plan never holds one: it holds
//! a `Ticket`, a `Copy` index into its table, and each query that reads the plan mints the proof fresh from the table's
//! entry (`ProofTable::mint`). The query is the edge where a proof is handed out, and a plan stays `Copy` where its
//! proofs are not.

use std::fmt;
use std::marker::PhantomData;

/// A proof a table holds: it mints a fresh copy of the same fact for each query (`ProofTable::mint`).
pub trait Minted: Sized {
    /// A fresh proof of the fact `self` proves.
    fn fresh(&self) -> Self;
}

/// The index of a proof in its table, of family `P`. `Copy` whatever `P` is, so a plan that names a proof stays `Copy`.
/// Only `ProofTable::push` makes one, so a ticket always names an entry of the table it came from.
pub struct Ticket<P> {
    index: u32,
    family: PhantomData<fn() -> P>,
}

impl<P> Clone for Ticket<P> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<P> Copy for Ticket<P> {}

impl<P> PartialEq for Ticket<P> {
    fn eq(&self, other: &Self) -> bool {
        self.index == other.index
    }
}

impl<P> Eq for Ticket<P> {}

impl<P> fmt::Debug for Ticket<P> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Ticket({})", self.index)
    }
}

/// The proofs one plan names, by ticket. A query mints each proof fresh (`mint`); the table keeps the original.
pub struct ProofTable<P> {
    entries: Vec<P>,
}

impl<P> Default for ProofTable<P> {
    fn default() -> Self {
        Self { entries: Vec::new() }
    }
}

impl<P: Minted> ProofTable<P> {
    /// Records `proof` and returns the ticket that names it.
    pub fn push(&mut self, proof: P) -> Ticket<P> {
        let index = u32::try_from(self.entries.len()).expect("a plan names fewer proofs than a u32 indexes");
        self.entries.push(proof);
        Ticket { index, family: PhantomData }
    }

    /// The proof `ticket` names, minted fresh for this query. The ticket came from this table's `push`.
    pub fn mint(&self, ticket: Ticket<P>) -> P {
        self.entries[ticket.index as usize].fresh()
    }
}
