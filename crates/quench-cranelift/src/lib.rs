//! Cranelift instance of the execution algebra.
//!
//! One lowering, two sinks: [`sink::MemorySink`] places code in memory for u-jit,
//! [`sink::ObjectSink`] writes an object file for AOT. AOT differs from u-jit only by the
//! facts the Block carries (closed world gives `Callee::Direct` and `Place::Static`), never
//! by a branch in this crate.

mod calls;
mod clif;
mod control;
mod machine;
mod memory;
pub mod sink;
mod slots;
mod values;

pub use clif::{Clif, Edges};
pub use sink::Sink;
