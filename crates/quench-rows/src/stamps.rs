//! The stamps a unit's facts rest on, collected as the facts are recorded: each is a dependency at the generation the
//! registry holds then, so `lifecycle::publish` refuses the unit once any of them has moved on.

use crate::binding::{Dep, Stamp};
use crate::registry::Registry;

impl Stamp {
    /// The stamp of `dependency` at the generation `registry` holds now.
    pub fn at(dependency: Dep, registry: &impl Registry) -> Self {
        Self { dependency, generation: registry.generation(dependency) }
    }
}

/// The stamps of one unit's facts, in the order they were recorded.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stamps(Vec<Stamp>);

impl Stamps {
    /// Keeps `stamp`, a fact's recorded stamp.
    pub fn push(&mut self, stamp: Stamp) {
        self.0.push(stamp);
    }

    /// Keeps `stamp` when the fact holds (`Some`); whether it did.
    pub fn admit(&mut self, stamp: Option<Stamp>) -> bool {
        match stamp {
            Some(stamp) => {
                self.0.push(stamp);
                true
            }
            None => false,
        }
    }

    /// Keeps each of `stamps`.
    pub fn extend(&mut self, stamps: impl IntoIterator<Item = Stamp>) {
        self.0.extend(stamps);
    }

    pub fn as_slice(&self) -> &[Stamp] {
        &self.0
    }
}
