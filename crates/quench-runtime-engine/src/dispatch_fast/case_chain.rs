//! Case chains: a `switch` whose cases name `const` globals selects in one record, its chain's
//! first (`case_chain_head`), by one hash of the discriminant instead of a compare per case.
use super::*;

// Derivation runs once, as the lane view is derived; only the head runs per selection.
#[path = "../case_chain_derivation.rs"]
mod derivation;
pub(crate) use derivation::{CaseChain, install_case_chains, requicken_chain};

script_handler! {
    /// The first record of a case chain (`CaseChain`): continues at the selected case's body, or
    /// past the chain, with the values the compares would have loaded; where the table cannot be
    /// built, the record's own row runs the chain's records, and too many such runs stand it down.
    fn case_chain_head<>(cx, r, ip, i, view) {
        // SAFETY: the record names its view's live chain (`install_case_chains`).
        let chain = unsafe { &*(i.mode as *const CaseChain) };
        if let Some((case, distance)) = chain.select(unsafe { vm(cx) }, r.get(chain.disc)) {
            chain.load_values(r, case);
            // SAFETY: each distance names a record of the view (`CaseChain::at`).
            next!(cx, r, unsafe { ip.offset(distance) }, Carried::script_in(cx, view))
        }
        chain.pending.set(chain.pending.get() + 1);
        if chain.pending.get() >= derivation::MAX_PENDING_RUNS {
            // SAFETY: as `requicken_at`; the record holds this chain, in the running view.
            unsafe { set_record_row((*cx).base, ip, chain.original.get()) };
        }
        sibling!(chain.original.get().dispatch(), r, ip, Carried::script_in(cx, view))
    }
}
