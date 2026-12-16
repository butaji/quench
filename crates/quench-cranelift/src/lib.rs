//! Cranelift instance of the execution algebra.
//!
//! One lowering, one sink: [`sink::ModuleSink`] over a Cranelift module. A `JITModule` places
//! code in memory for u-jit, an `ObjectModule` writes an object file for AOT. AOT differs from
//! u-jit only by the facts the Block carries (closed world gives `Callee::Direct` and
//! `Place::Static`), never by a branch in this crate.

mod calls;
mod clif;
mod compile;
mod control;
mod entry;
mod machine;
mod memory;
pub mod sink;
mod slots;
mod values;

pub use clif::{Clif, Edges};
pub use compile::{HostIsaError, host_isa, lower};
pub use entry::{EntryIds, Successor, entry};
pub use sink::Sink;
