//! Lifetime as a fact (new core). Every allocation site and value has a lifetime in the
//! lattice `Register ⊑ Region ⊑ Static ⊑ Heap` (`lifetime`), solved over a block's flow
//! (`escape`): a value that never leaves its block's registers is never allocated, one that
//! leaves no region dies with the region's arena (`region`), and only stores the solution says
//! may link an older object to a younger one take a write barrier (`barrier`).
//!
//! Depends on no runtime crate.

pub mod lifetime;
pub mod escape;
pub mod region;
pub mod barrier;
