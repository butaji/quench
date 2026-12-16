//! Cranelift instance of the execution algebra.
//!
//! One lowering, two sinks: [`sink::MemorySink`] places code in memory for u-jit,
//! [`sink::ObjectSink`] writes an object file for AOT. AOT differs from u-jit only by the
//! facts the Block carries (closed world gives `Callee::Direct` and `Place::Static`), never
//! by a branch in this crate.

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
pub use entry::{Successor, entry};
pub use sink::Sink;
