//! The new core is three concepts (spec decision 19).
//!
//! **Term** (`term`): one homoiconic term all the way down: a head, children and a fact
//! signature. Code, data and control are terms; a front end emits one, rules read and write it,
//! residual code is the same term with more facts, and the printers (stencils, Cranelift, AOT)
//! are rules over it. There is no per-stage IR.
//!
//! **Fact** (`facts`, `signature`): anything known about a term: its type, representation,
//! lifetime, why it holds (proven at an edge, a checked TS type, or observed with
//! dependencies), the binding time of each input, its effects and its cost. Facts live in
//! finite-height lattices and only rise; a changed dependency retires them (`reactive`).
//!
//! **Rule** (`rule`, `engine`): a pattern, a fact guard (the signatures of the pattern's holes)
//! and a replacement, itself a term. One engine rewrites with every rule; it rewrites a site on
//! its first demand, retires the smallest site whose signature a changed dependency breaks, and
//! generalizes when a budget fact is reached, so it terminates without annotations.

mod basis;
mod engine;
mod facts;
mod lattice;
pub mod lifetime;
pub mod reactive;
pub mod repr;
mod rule;
mod signature;
mod term;
mod ty;

pub use basis::{Basis, DepId, Deps};
pub use engine::{Budget, CellId, Engine};
pub use facts::{Facts, representation};
pub use lattice::{Exact, Lattice};
pub use lifetime::{Lifetime, Regions};
pub use repr::Repr;
pub use rule::Bindings;
pub use signature::{Effects, Input, SigId, Signature, Stage};
pub use term::{Head, TermId, Terms};
pub use ty::{Interval, Kind, Kinds, ShapeId, Ty};

#[cfg(test)]
mod tests;
