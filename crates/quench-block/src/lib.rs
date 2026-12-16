//! The one recursive Block of the new core.
//!
//! WHAT a program means is a `Block`: a row of a language extension (`Language::Row`), or a
//! composition of blocks. Composition is categorical: `Seq` is vertical (f then g), `Par` is
//! horizontal (f beside g, each on its own inputs), `Choose` eliminates a choice on a `Bit`,
//! `Loop` is recursion (the trace of a body), `Call` names another block, and `Lazy` is the
//! meta level: a block computed on demand from a source, which is either code to load or a
//! (block, facts) pair to specialize. A specialized block is memoized by its facts and retired
//! when a fact it relied on changes (`quench_lattice::reactive`).
//!
//! HOW a block runs is one fold into a `quench_machine::Machine`; the interpreter, stencils,
//! u-jit and AOT are instances of that algebra, never a second lowering.

mod arena;
mod facts;
mod fold;
mod lazy;

pub use arena::{Arena, BlockId, LazyId, Node, RowId, Source, Span};
pub use facts::{Facts, representation};
pub use lazy::{Deferred, Session};

use quench_lattice::Deps;
use quench_machine::{Machine, Signature};

/// A language extension of the shared core calculus: its rows, how each row lowers into the
/// execution algebra, how its deferred code loads, and how its blocks specialize to facts.
pub trait Language: Sized {
    /// One operation of the language (a bytecode, a Wasm instruction, a Lua op).
    type Row;
    /// Code whose block is built on first demand (a function's source span, a module's bytes).
    type Source: Clone;
    type Error;

    /// The row's meaning in the algebra: `args` in, results out, slots as `signature` says.
    fn lower<M: Machine>(
        &self,
        row: &Self::Row,
        signature: &Signature,
        args: &[M::Value],
        m: &mut M,
    ) -> Vec<M::Value>;

    /// Builds the block of deferred code into `arena`.
    fn load(&self, source: &Self::Source, arena: &mut Arena<Self>) -> Result<BlockId, Self::Error>;

    /// Builds the residual of `block` under `facts` (one per parameter) into `arena`, with the
    /// observed dependencies the residual relies on.
    fn specialize(
        &self,
        arena: &mut Arena<Self>,
        block: BlockId,
        facts: &[Facts],
    ) -> Result<(BlockId, Deps), Self::Error>;
}

#[cfg(test)]
mod tests;
