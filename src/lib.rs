//! ql: the QuenchCode kernel (`kernel`: the CEK machine, its bytecode compiler and VM), the
//! QuenchCode reader and the tree's sources (`qc`), the Blocks data they share (`block`), and the
//! JS front end's edge (`js`: OXC to Blocks, until the QC grammar parses JS).

use std::path::Path;

pub mod block;
pub mod clif;
pub mod hash;
pub mod js;
pub mod kernel;
pub mod qc;

/// The crate root: the QuenchCode sources and the conformance programs live under it.
pub fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// The stack of a thread that runs deep code: the JS parser and lowering recurse once per nested
/// expression, past a thread's default stack.
pub const BIG_STACK: usize = 256 << 20;

/// A thread builder with the `BIG_STACK` stack.
pub fn big_stack() -> std::thread::Builder {
    std::thread::Builder::new().stack_size(BIG_STACK)
}
