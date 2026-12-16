//! Where finished functions go. One trait, two instances: memory (u-jit) and object (AOT).

use cranelift_codegen::ir::{FuncRef, Function, GlobalValue, Signature};
use cranelift_codegen::isa::TargetIsa;

/// Names functions, data and edges for the function being lowered, and receives finished functions.
pub trait Sink {
    /// Reference, from `func`, to the function of block `id` (closed world: `Callee::Direct`).
    fn direct(&mut self, func: &mut Function, id: u32, signature: &Signature) -> FuncRef;
    /// Reference, from `func`, to runtime edge `id` with the given signature.
    fn edge(&mut self, func: &mut Function, id: u32, signature: &Signature) -> FuncRef;
    /// Address, from `func`, of code cell `id` (open world: `Callee::Cell`, repatched by mutation edges).
    fn cell(&mut self, func: &mut Function, id: u32) -> GlobalValue;
    /// Address, from `func`, of a fresh static data object of `bytes` (image data under AOT,
    /// an immortal cell under u-jit).
    fn data(&mut self, func: &mut Function, bytes: u32) -> GlobalValue;
    /// Take the finished function of block `id` and compile it for `isa`.
    fn define(&mut self, isa: &dyn TargetIsa, id: u32, func: Function);
}
