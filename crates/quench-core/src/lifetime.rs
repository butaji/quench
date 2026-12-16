//! Lifetime as a fact (new core). Every allocation site and value has a lifetime in the
//! lattice `Register ⊑ Region ⊑ Static ⊑ Heap` (`lattice`), solved over a block's flow
//! (`escape`): a value that never leaves its block's registers is never allocated, one that
//! leaves no region dies with the region's arena (`region`), and only stores the solution says
//! may link an older object to a younger one take a write barrier (`barrier`).


pub mod barrier;
pub mod escape;
pub mod lattice;
pub mod region;

pub use lattice::{Lifetime, RegionId, Regions, join, outlives};
