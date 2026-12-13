//! Case chains: a `switch` whose cases name `const` globals selects in one record, its chain's
//! first (`case_chain_head`), by one hash of the discriminant instead of a compare per case.
use super::*;
use crate::dispatch_fast::rewrite;

// Derivation runs once, as the lane view is derived; only the head runs per selection.
#[path = "../case_chain_derivation.rs"]
mod derivation;
pub(crate) use derivation::{CaseChain, install_case_chains, requicken_chain};
use quench_runtime::staged::case_select::step_case_select_of;

script_handler! {
    /// The first record of a case chain (`CaseChain`): continues at the selected case's body, or
    /// past the chain, with the values the compares would have loaded; where the table cannot be
    /// built, the record's own row runs the chain's records, and too many such runs stand it down.
    fn case_chain_head<>(cx, r, ip, i, view) {
        // SAFETY: the record names its view's live chain (`install_case_chains`).
        let chain = unsafe { &*(i.mode as *const CaseChain) };
        let mut stage = derivation::ChainStage { chain, vm: unsafe { vm(cx) }, r };
        if let Some(case) = step_case_select_of(&mut stage) {
            // SAFETY: each target names a record of the view (`CaseChain::at`).
            next!(cx, r, unsafe { ip.offset(chain.target(case)) }, Carried::script_in(cx, view))
        }
        chain.pending.set(chain.pending.get() + 1);
        if chain.pending.get() >= derivation::MAX_PENDING_RUNS {
            // SAFETY: as `requicken_at`; the record holds this chain, in the running view.
            unsafe { rewrite::live((*cx).base, ip, chain.original.get()) };
        }
        sibling!(chain.original.get().dispatch(), r, ip, Carried::script_in(cx, view))
    }
}
