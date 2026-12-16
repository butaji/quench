//! Why a fact may be relied on.

/// A dependency a fact was observed under (a shape's layout, a global's binding, a callee's
/// identity): when it changes, every residual relying on it is retired (`reactive::Graph`).
/// Named by the digest of what it names (a global's name, a shape's construction site), so the
/// same dependency has the same id in every run and a residual memoized across runs keeps it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DepId(pub u64);

/// A small sorted set of dependencies.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Deps(Vec<DepId>);

impl Deps {
    pub fn of(dep: DepId) -> Self {
        Self(vec![dep])
    }

    pub fn union(&self, other: &Self) -> Self {
        let mut all: Vec<DepId> = self.0.iter().chain(&other.0).copied().collect();
        all.sort_unstable();
        all.dedup();
        Self(all)
    }

    pub fn iter(&self) -> impl Iterator<Item = DepId> + '_ {
        self.0.iter().copied()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// The basis of a fact, strongest first. Proven and declared facts hold for the value's whole
/// lifetime and are never re-checked; an observed fact holds while its dependencies stand.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Basis {
    /// A compile-time constant or a consequence of the calculus itself.
    Static,
    /// Checked once where the value entered (a call boundary, an allocation, a host return).
    Edge,
    /// A TypeScript type the front end checked: an edge proof made before the program ran.
    Declared,
    /// Seen at run time and assumed from then on, until a dependency changes.
    Observed(Deps),
}

impl Basis {
    /// The basis of a fact derived from two facts: the weaker one, with both dependency sets.
    pub fn and(&self, other: &Self) -> Self {
        match (self, other) {
            (Self::Observed(a), Self::Observed(b)) => Self::Observed(a.union(b)),
            (Self::Observed(deps), _) | (_, Self::Observed(deps)) => Self::Observed(deps.clone()),
            (Self::Declared, _) | (_, Self::Declared) => Self::Declared,
            (Self::Edge, _) | (_, Self::Edge) => Self::Edge,
            (Self::Static, Self::Static) => Self::Static,
        }
    }

    /// The dependencies a residual built on this fact must subscribe to.
    pub fn deps(&self) -> Option<&Deps> {
        match self {
            Self::Observed(deps) => Some(deps),
            Self::Static | Self::Edge | Self::Declared => None,
        }
    }
}
