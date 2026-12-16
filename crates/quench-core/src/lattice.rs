//! The lattice every fact lives in. Facts only rise (join) and finite height bounds how far.

/// A bounded lattice. `bottom` is "nothing yet" (no value reaches here), `top` is "anything".
pub trait Lattice: Clone + PartialEq {
    fn bottom() -> Self;
    fn top() -> Self;
    fn join(&self, other: &Self) -> Self;
    fn meet(&self, other: &Self) -> Self;

    /// `self` says at least as much as `other`: everything `self` allows, `other` allows too.
    fn leq(&self, other: &Self) -> bool {
        self.join(other) == *other
    }
}

/// The flat lattice over `T`: nothing, exactly one `T`, or any.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Exact<T> {
    None,
    Is(T),
    Any,
}

impl<T: Clone + PartialEq> Lattice for Exact<T> {
    fn bottom() -> Self {
        Self::None
    }

    fn top() -> Self {
        Self::Any
    }

    fn join(&self, other: &Self) -> Self {
        match (self, other) {
            (Self::None, x) | (x, Self::None) => x.clone(),
            (Self::Is(a), Self::Is(b)) if a == b => self.clone(),
            _ => Self::Any,
        }
    }

    fn meet(&self, other: &Self) -> Self {
        match (self, other) {
            (Self::Any, x) | (x, Self::Any) => x.clone(),
            (Self::Is(a), Self::Is(b)) if a == b => self.clone(),
            _ => Self::None,
        }
    }
}
