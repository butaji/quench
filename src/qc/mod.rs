//! QuenchCode: the reader, the QuenchCode emitter, and the compiler primitives that let compilers
//! written in QuenchCode build prototypes.

pub mod algebra;
pub mod boot;
pub mod built;
pub mod builder;
pub mod emit_tests;
pub mod disasm;
pub mod expand;
pub mod heap;
pub mod mix;
pub mod mixrt;
pub mod image;
pub mod kernel_gen;
pub mod library;
mod mutations;
pub mod native;
pub mod par;
pub mod point;
pub mod primitives;
pub mod purity;
pub mod reader;
pub mod rust_ops;
pub mod residual;
pub(crate) mod records;
pub mod rt;
pub mod varargs;
pub mod vm_heap;

#[cfg(test)]
mod tests;
