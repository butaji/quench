//! Interpreter observations for a body whose direct self calls can stay within a native entry.
use super::{Runs, Unit};

/// A self edge adds work to the current activation tree. Only its root pays the entry toll.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyEdge {
    Root,
    Recur,
}

/// Work and boundary crossings are different measures. Pricing both from the total would
/// charge for every recursive call, or count a tree's saved work once per descendant.
#[derive(Clone, Copy, Debug, Default)]
pub struct BodyEntries {
    roots: Runs,
    recursive: Runs,
}

impl BodyEntries {
    /// Record an activation. Reprice at the quoted root count and on geometric changes
    /// in recursive evidence, even if the previous quote could never amortize.
    #[inline]
    pub fn observe(&mut self, edge: BodyEdge, next: Runs) -> bool {
        // Observation can start within a tree. Its first observed activation
        // owns the boundary, even when the caller is the same function.
        match (edge, self.roots) {
            (BodyEdge::Root, _) | (_, Runs::ZERO) => {
                self.roots = self.roots + Runs::ONE;
                self.roots >= next
            }
            (BodyEdge::Recur, _) => {
                self.recursive = self.recursive + Runs::ONE;
                self.recursive.0.is_power_of_two()
            }
        }
    }

    pub fn activations(self) -> Runs {
        self.roots + self.recursive
    }

    /// Entries crossing the boundary into the observed call tree.
    pub fn roots(self) -> Runs {
        self.roots
    }

    /// Round down the mean tree size. The compile still pays for the body only once.
    pub fn price(self, unit: Unit) -> Unit {
        let trips = self.activations().0 / self.roots.0.max(1);
        Unit { trips: Runs(trips.max(1)), ..unit }
    }
}
