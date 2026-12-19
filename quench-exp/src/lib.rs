//! ql: QuenchCode + Lua. A metacircular interpreter: the Rust core holds only what would be slower
//! written in QuenchCode (values, the heap, the interpreter loop, the Lua parser, the primitives);
//! the compilers (Lua's and QuenchCode's own) are QuenchCode programs that run on the same
//! interpreter.

#![feature(explicit_tail_calls, rust_preserve_none_cc, thread_local)]
#![allow(incomplete_features)]

pub mod asm;
pub mod block;
pub mod dev;
pub mod hash;
pub mod heap;
pub mod image;
/// The standard libraries (`src/lib/`); the path attribute is needed because the crate root is `lib.rs`.
#[path = "lib/mod.rs"]
pub mod lib;
pub mod lua;
pub mod num;
pub mod op;
#[cfg(test)]
mod parallel;
pub mod proto;
pub mod qc;
pub mod value;
pub mod vm;

pub use vm::{Args, NativeFn, Vm};
