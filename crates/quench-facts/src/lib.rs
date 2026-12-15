//! The fact vocabulary: the pure data a row or projection names to state what it knows, with no runtime type in it.
//!
//! This crate depends on no other quench crate but `quench-edge`, the root of the fact algebra. Its imperative edge (`fact_edge`) is where a fact is tested, and only
//! an edge event may open it.

#![no_std]
#[cfg(test)]
extern crate std;

pub mod call_facts;
pub mod collection;
pub mod for_in;
pub mod held;
pub mod host_edges;
pub mod thrown;
pub mod thrown_kind;
pub mod ids;
pub mod regions;
pub mod fact_edge;
