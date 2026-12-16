//! Reactive invalidation: residuals subscribe to the dependencies their facts were observed
//! under; changing a dependency retires its subscribers once. Nothing re-checks a fact per use.

use crate::{DepId, Deps};

/// Who relies on a dependency: a residual, named by its owner's index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Dependent(pub u32);

/// Dependency -> dependents, indexed by `DepId`.
#[derive(Default)]
pub struct Graph {
    dependents: Vec<Vec<Dependent>>,
}

impl Graph {
    /// `who` relies on every dependency in `deps`.
    pub fn subscribe(&mut self, deps: &Deps, who: Dependent) {
        for dep in deps.iter() {
            let index = dep.0 as usize;
            if self.dependents.len() <= index {
                self.dependents.resize_with(index + 1, Vec::new);
            }
            self.dependents[index].push(who);
        }
    }

    /// `dep` changed: the dependents to retire, each once. The dependency starts over with none.
    pub fn change(&mut self, dep: DepId) -> Vec<Dependent> {
        let mut retired = self
            .dependents
            .get_mut(dep.0 as usize)
            .map(std::mem::take)
            .unwrap_or_default();
        retired.sort_unstable_by_key(|who| who.0);
        retired.dedup();
        retired
    }
}
