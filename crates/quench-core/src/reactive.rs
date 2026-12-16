//! Reactive invalidation: residuals subscribe to the dependencies their facts were observed
//! under; changing a dependency retires its subscribers once. Nothing re-checks a fact per use.

use std::collections::HashMap;

use crate::{DepId, Deps};

/// Who relies on a dependency: a residual, named by its owner's index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Dependent(pub u32);

/// Dependency -> dependents.
#[derive(Default)]
pub struct Graph {
    dependents: HashMap<DepId, Vec<Dependent>>,
}

impl Graph {
    /// `who` relies on every dependency in `deps`.
    pub fn subscribe(&mut self, deps: &Deps, who: Dependent) {
        for dep in deps.iter() {
            self.dependents.entry(dep).or_default().push(who);
        }
    }

    /// `dep` changed: the dependents to retire, each once. The dependency starts over with none.
    pub fn change(&mut self, dep: DepId) -> Vec<Dependent> {
        let mut retired = self.dependents.remove(&dep).unwrap_or_default();
        retired.sort_unstable_by_key(|who| who.0);
        retired.dedup();
        retired
    }
}
