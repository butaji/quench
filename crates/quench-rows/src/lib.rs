//! The row algebra: the one vocabulary every tier is written against (Futamura, Ershov, typed Jones optimality).
//!
//! - A **row** (`row`) is one staged step of the interpreter, written once, generic over the stage it runs on
//!   (tagless final: the interpreter, the b-jit and the u-jit/AOT are three interpretations of the same row).
//! - A **binding time** (`binding`) is a type: `Static`, `Stable` (static while a dependency holds, at a generation)
//!   and `Dyn`. Nothing converts `Dyn` to `Static` or `Stable`; the only promotion takes a `Proven` fact, and a
//!   `Proven` is made only by an edge's prover (`quench_edge::prove_*`), so a residual cannot check again what an edge
//!   proved.
//! - A **combinator** (`combinator`) composes rows with four glue forms: `seq` (fusion), `branch` (a guard is a branch
//!   whose miss arm leaves: a row under a proven fact, a quickened form), `loop_` (a body over a trip) and `call`. The
//!   signature of effects is also a type (`typed::Term`, `effects::EffectSet`). Rows and combinators form a category: `seq` is associative,
//!   `id` is its unit, and cost is additive along it. Effects are ordered: `trace` (`trace` module) keeps the steps in
//!   order, `commutes_with` decides reordering, and `effects` is only the union of the trace.
//! - An **algebra** (`algebra`) is a tier as a functor over combinators: `map` folds a term through its images of the
//!   rows and composition forms. Cost and trace are its two algebras; `Combinator::cost` and `trace` are `map`s.
//! - A **projection** (`projection`) is a tier: a specializer (`spec`) of code on the snapshot's facts, whose residual
//!   is its code. Its implementations are sealed (`quench_stack::projection!`), so a fifth tier or a per-tier
//!   handler outside a projection does not type.
//! - A **lifecycle** (`lifecycle`, `snapshot`, `registry`) is a specialization's life as types: `specialize` mints a
//!   `Plan<D>` at the depth `D` it installs at, `install` mints an `Entry<D>` only while its generations hold,
//!   `publish_classified` mints one that carries its residual's exit census, and `invalidate` retires them.
//!
//! The five primitives of the machine, as this crate names them:
//! - `interpret` (`interpret`): `Semantics::step` gives an event its meaning as `M<State>`, the state with its ordered
//!   trace; `interpret` folds it over events, and `kleisli` sequences steps.
//! - `abstract` (`abstraction`): `Abstraction::abstract_` computes facts from a snapshot, without effects.
//! - `specialize` (`lifecycle`): projects a program on a tier under a snapshot, minting a `Plan<D>`.
//! - `memo` (`memo`): the one code cache, `Memo<K, D, R>`, keyed by `K` (`Key`: combinator and stamps for specialized
//!   residuals). Entries come only from `lifecycle::install` or `publish`; `retire` is its eviction.
//! - `compose` (`combinator`): the algebra's sequential composition.
//!
//! This crate depends on nothing of the runtime: facts, rows, projections and the runtime depend inward on it.

pub mod abstraction;
pub mod admission;
pub mod algebra;
pub mod binding;
#[path = "../../quench-bjit/src/call_record.rs"]
pub mod call_record;
pub use quench_facts::call_facts;
pub mod combinator;
pub mod cost;
pub mod depth;
pub mod depth_state;
pub mod dependencies;
pub mod effects;
pub mod epoch;
pub mod guard;
pub mod image;
pub mod interpret;
pub mod lattice;
pub mod lifecycle;
pub mod memo;
pub mod optics;
pub mod oracle;
pub mod projection;
pub mod region;
pub mod registry;
pub mod reorder;
pub mod residual;
pub mod row;
pub mod rewrite;
pub mod samples;
pub mod session;
pub mod snapshot;
pub mod spec;
pub mod specialization;
pub mod stamps;
pub mod trace;
pub mod typed;

#[cfg(test)]
mod laws;
#[cfg(test)]
mod testing;

pub use admission::{Admission, Admitted, CodeBudget, Declined, admit};
pub use binding::{Dep, Dyn, Fact, Generation, Global, Proven, ShapeId, SlotIndex, Space, Stable, Stamp, Static};
pub use combinator::{Combinator, GuardedLeaf, Test, Trip, compose};
pub use cost::Ir;
pub use depth::{Depth, DepthCap};
pub use dependencies::Dependencies;
pub use effects::Effects;
pub use image::{RowImage, Shape};
pub use quench_edge::{Id, IdFamily, id};
pub use lattice::Lattice;
pub use projection::{Projection, Tier};
pub use region::{BlockId, FunctionId, Instr, Point, Program, Region};
pub use row::{RowRef, RowTable};
pub use specialization::{Observed, Site, SiteFact, Specialization};
pub use stamps::Stamps;
pub use trace::{Step, Trace};
