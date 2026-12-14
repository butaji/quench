//! The row algebra: the one vocabulary every tier is written against (Futamura, Ershov, typed Jones optimality).
//!
//! - A **row** (`row`) is one staged step of the interpreter, written once, generic over the stage it runs on
//!   (tagless final: the interpreter, the b-jit and the u-jit/AOT are three interpretations of the same row).
//! - A **binding time** (`binding`) is a type: `Static`, `Stable` (static while a dependency holds) and `Dyn`.
//!   Nothing converts `Dyn` to `Static` or `Stable`; the only promotion takes a `Proven` fact, and a `Proven` is
//!   made only at an edge (`Edge::check`), so a residual cannot check again what an edge proved.
//! - A **combinator** (`combinator`) composes rows: `seq` (fusion), `guard` (a row under a proven fact, a quickened
//!   form) and `kernel` (a loop body over a trip fact). Rows and combinators form a category: `seq` is associative,
//!   `id` is its unit, and cost and effects are additive along it, so a fused row costs what its parts cost and
//!   carries what they carry, by construction.
//! - A **projection** (`projection`) is a tier: the only input it takes is a combinator over rows plus the facts it
//!   may assume. Its implementations are sealed (`quench_stack::projection!`), so a fifth tier or a per-tier
//!   handler outside a projection does not type.
//!
//! This crate depends on nothing of the runtime: facts, rows, projections and the runtime depend inward on it.

pub mod admission;
pub mod binding;
pub mod combinator;
pub mod cost;
pub mod effects;
pub mod evidence;
pub mod image;
pub mod projection;
pub mod region;
pub mod row;
pub mod specialization;

pub use admission::{Admission, Admitted, CodeBudget, Declined, admit};
pub use binding::{Dyn, Edge, Fact, Proven, Stable, Static};
pub use combinator::Combinator;
pub use cost::Cost;
pub use effects::Effects;
pub use evidence::{Affected, Entry, EntryId, Evidence, Plan, Registry, Stale, Subject};
pub use image::{RowImage, Shape};
pub use projection::{Projection, Tier};
pub use region::{BlockId, FunctionId, Instr, Point, Program, Region};
pub use row::{RowRef, RowTable};
pub use specialization::{Observed, Site, SiteFact, Specialization};
