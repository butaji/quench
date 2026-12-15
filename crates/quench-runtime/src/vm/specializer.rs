//! Futamura's first projection: the interpreter specialized to one program.
//!
//! The contract is shared by every publication and every tier. AOT and JIT are two
//! invocations of it: they differ in the `Division` they fold and in where the residual
//! code is published, never in what a specializer is. The implementation lives beside the
//! lowering it drives: `WasmSpecializer` in `quench_compiled::compiled::wasm_specializer`,
//! whose publications are the u-jit's Cranelift body and entry, the b-jit's stitched rows,
//! and the AOT image's rows.

use crate::bytecode::ResidualProgram;

/// The first projection of the interpreter onto one program.
///
/// `Residual` is the publication: linked object code, Cranelift IR, copied stencils, or a
/// lowered region. The trait deliberately carries no division or tier: those are the
/// caller's plan, so a JIT and an AOT publication can use the same implementation.
pub trait Specializer {
    type Residual;

    fn specialize(self, program: &ResidualProgram) -> Result<Self::Residual, String>;
}
