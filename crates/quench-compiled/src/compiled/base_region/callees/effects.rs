//! What a body's callees may do to its caller's proofs, and what their bodies prove of the values they return.

use super::*;

impl Callees {
    /// What the call at `pc` may do to its caller's proofs: the union over the callees its site recorded, unknown where
    /// it recorded none.
    pub fn call_effects(&self, pc: usize) -> CallEffects {
        match self.at.get(pc).and_then(Option::as_ref) {
            Some(range) => self.effects[range.clone()]
                .iter()
                .fold(CallEffects::NONE, |summary, effects| summary.union(*effects)),
            None => CallEffects::UNKNOWN,
        }
    }

    /// What the call at `pc` returns, as its callees' bodies prove: the meet over the callees its site recorded, unknown
    /// where it recorded none.
    pub fn call_returns(&self, pc: usize) -> ReturnFact {
        match self.at.get(pc).and_then(Option::as_ref) {
            Some(range) => ReturnFact::meet_all(self.returns[range.clone()].iter().copied()),
            None => ReturnFact::UNKNOWN,
        }
    }
}
