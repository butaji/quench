//! QuenchCode: the reader, the bootstrap compiler, and the compiler primitives that let compilers
//! written in QuenchCode build prototypes.

pub mod boot;
pub mod builder;
pub mod compile;
pub mod disasm;
pub mod heap;
pub mod image;
pub mod primitives;
pub mod reader;
mod programs;
pub mod vm_heap;

#[cfg(test)]
mod tests;
