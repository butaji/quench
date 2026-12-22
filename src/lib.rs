//! ql: the QuenchCode kernel (`kernel`: its seed reader, bytecode compiler and VM), the one
//! Cranelift printer (`clif`), and the JS front end's edge (`js`: OXC to Blocks, until the QC
//! grammar parses JS). `block` and `qc::reader` serve those two edges only.

pub mod block;
pub mod clif;
pub mod hash;
pub mod js;
pub mod kernel;
pub mod qc;

/// The stack of a thread that runs deep code: the JS parser and lowering recurse once per nested
/// expression, past a thread's default stack.
pub const BIG_STACK: usize = 256 << 20;

/// A thread builder with the `BIG_STACK` stack.
pub fn big_stack() -> std::thread::Builder {
    std::thread::Builder::new().stack_size(BIG_STACK)
}
