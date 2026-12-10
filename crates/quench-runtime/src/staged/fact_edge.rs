//! The imperative edge: the one capability that lets code test a fact (S1.5, `proof`).
//!
//! A proof constructor that tests a word (`Int32::guard`, `Float64::checked`, `ArrayRecord::guard`, ...)
//! takes a `&FactEdge`, and a `FactEdge` is made only at an edge event (`FactEdge::at`): a load, a
//! link, a call's entry, a site's installation, an allocation, an invalidation, or the miss where an
//! unproved dynamic value is first consumed. The functional core (a row's body) holds none, so it
//! cannot test a fact: it receives proofs (`Int32`, `Float64`, `ArrayRecord`) and only executes.
//! The field is private and the type is neither `Copy` nor `Clone` nor `Default`, so no other code
//! names one; which files open an edge is the reviewed list `staged/edge_sites.txt`, and a core row
//! that still tests a fact opens one by `core_check_debt`, counted by `staged/core_check_debt.txt`
//! (`tests/staged_guards/coverage/fact_edges.rs`). The token is zero-sized: it costs no instruction.

use core::marker::PhantomData;

/// The events where a dynamic fact may be proved, once per lifetime of what carries it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EdgeEvent {
    /// A program or module is loaded: its constants and their types are known.
    Load,
    /// A unit is linked against the realm: its globals, builtins and callees resolve.
    Link,
    /// A call enters a body: its arguments are first read.
    CallEntry,
    /// A site is installed or quickened: its feedback fixes the form it runs.
    Install,
    /// A record is allocated: its shape and layout are chosen.
    Allocate,
    /// A code dependency is invalidated: what relied on it retires.
    Invalidate,
    /// An unproved dynamic value is first consumed: a frame's operand read, leaving at its miss.
    Miss,
}

/// The capability to test a fact, held only at an edge event.
#[must_use]
pub struct FactEdge<'e>(PhantomData<&'e mut ()>);

impl FactEdge<'static> {
    /// The edge of `event`, opened only in the files `staged/edge_sites.txt` lists. The event names
    /// the decision that list records; the token carries nothing at run time.
    #[inline(always)]
    pub const fn at(_event: EdgeEvent) -> Self {
        FactEdge(PhantomData)
    }
    /// A fact test still inside the core, per run: debt that `staged/core_check_debt.txt` counts and
    /// that may only shrink, as each test moves to the edge that proves its fact once.
    #[inline(always)]
    pub const fn core_check_debt() -> Self {
        FactEdge(PhantomData)
    }
}

/// The token is a capability only: it occupies nothing and costs no instruction.
const _: () = assert!(core::mem::size_of::<FactEdge<'static>>() == 0);
