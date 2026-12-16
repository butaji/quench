//! Residual code on words (spec rule W1: terms are code, words are data). A residual term from
//! the partial evaluator is printed (`compile`) into a tree of Rust closures over frame slots of
//! boxed words, and run (`exec`) on the word heap: no term is built or hash-consed at run time.
//!
//! This is the base depth for residual code. Calls in tail position return to the caller's
//! trampoline, so residual loops (self tail calls) run in constant stack. `reset` delimits and
//! `shift` aborts to the nearest delimiter with its body's value, which is every use the Lua
//! lowering makes (return, break, error); a `shift` whose body uses its continuation is refused
//! at print time.

pub mod compile;
pub mod exec;
pub mod transfer;

pub use compile::compile_program;
pub use exec::{Flow, Program, State, run_main};
pub use transfer::transfer;
