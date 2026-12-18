//! ql: QuenchCode + Lua. A metacircular interpreter: the Rust core holds only what would be slower
//! written in QuenchCode (values, the heap, the interpreter loop, the Lua parser, the primitives);
//! the compilers (Lua's and QuenchCode's own) are QuenchCode programs that run on the same
//! interpreter.

/// The base and table libraries (`src/lib/`); the path attribute is needed because the crate root is `lib.rs`.
#[path = "lib/mod.rs"]
pub mod lib;
pub mod lua;
pub mod op;
pub mod proto;
pub mod tree;
pub mod value;
pub mod vm;

pub use vm::{Args, NativeFn, Vm};
