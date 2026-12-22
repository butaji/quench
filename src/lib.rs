//! ql: the QuenchCode kernel (`kernel`: its seed reader, bytecode compiler and VM) and the one
//! Cranelift printer (`clif`). `block` is the printer's tree type.

pub mod block;
pub mod clif;
pub mod kernel;

/// The stack of a thread that runs deep code: the kernel's programs recurse once per nested
/// expression, past a thread's default stack.
pub const BIG_STACK: usize = 256 << 20;

/// A thread builder with the `BIG_STACK` stack.
pub fn big_stack() -> std::thread::Builder {
    std::thread::Builder::new().stack_size(BIG_STACK)
}
