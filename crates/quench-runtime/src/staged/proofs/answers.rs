//! The solve's answers the closed lowering asks by a cell, a site or a body: an environment cell with the representation its
//! value takes, a site's placement, a body's block leaders, and whether a body's returns are observed. Each is read from the
//! solve here and returned as an owned value, so no caller holds a borrow of the stage.
use super::{Effect, EnvironmentCell, Proofs, Site, rep_of_slot};
use crate::staged::lifetime::{Placed};
use quench_facts::held::{HeldLifetime, StoredProof};

impl<'a> Proofs<'a> {
    /// The environment cell `pc` of `function` reads or writes, with the representation its value takes
    /// (`Effect::Environment`).
    pub fn environment_at(&self, function: u32, pc: usize) -> Option<EnvironmentCell> {
        match self.effect(function, pc)? {
            Effect::Environment { slot, value, write } => {
                // A captured cell is a heap record's word: a write's value must be one a heap home may hold.
                let store = write
                    .then(|| StoredProof::new(self.sites_lifetime(self.stage.sites(value.value)), HeldLifetime::Heap))
                    .flatten();
                Some(EnvironmentCell::new(slot, rep_of_slot(self.stage, value), write, store))
            }
            _ => None,
        }
    }

    /// The placement proof of `site`: the lifetime its records may hold (`lifetime::plans`).
    pub fn placed(&self, site: Site) -> Placed {
        self.plans.placed(site)
    }

    /// The pcs of body `function` that begin a block (`Solved::leaders`), or `None` where the solve does not reach it.
    pub fn leaders(&self, function: u32) -> Option<Vec<usize>> {
        Some(self.body(function)?.leaders.iter().collect())
    }

    /// Whether the solve leaves body `function`'s returns unobserved (`Abstract::unobserved_return_count`).
    pub fn unobserved_return_count(&self, function: u32) -> bool {
        self.stage.unobserved_return_count(function)
    }
}
