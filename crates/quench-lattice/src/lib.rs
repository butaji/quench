//! What the new core knows about a value, and why it may rely on it.
//!
//! A fact is a lattice value (`Ty`, a representation `Slot`, a lifetime `Place`, or their product
//! `Facts`) plus its `Basis`:
//! proven once at an edge, declared by a checked TypeScript type, or observed and therefore held
//! only while its dependencies stand. Joining two facts joins their values and keeps the weaker
//! basis; a broken dependency retires every residual that relied on it (`reactive`).

mod basis;
mod facts;
mod life;
pub mod reactive;
mod repr;
mod ty;

pub use quench_machine::{Place, Slot};

pub use basis::{Basis, DepId, Deps};
pub use facts::{Fact, Facts};
pub use life::Life;
pub use repr::{admits, representation};
pub use ty::{Interval, Kind, Kinds, ShapeId, Ty};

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

#[cfg(test)]
mod tests;
