//! The standalone closed-world residual: the S3 shared Cranelift lowering and the S4 native binary
//! emitter. `try_compile_standalone` proves the program at the edge (`plan`), lowers it with no VM,
//! runtime or facts (`lower`), and links only libc (`object`). Any program outside the proof falls
//! back to the runtime-linked Core image.

mod lower;
mod numeric;
mod object;
mod plan;
mod print;

use quench_runtime::bytecode::ResidualProgram;
use quench_runtime::compile::aot_facts::AotFacts;

pub use plan::UnsupportedReason;

/// What a standalone compile produced.
#[derive(Clone, Copy, Debug)]
pub struct StandaloneReport {
    pub binary_bytes: u64,
    pub functions: usize,
    pub scoped_functions: usize,
}

/// Compiles `program` to a standalone native binary at `out_path`, or says why the closed-world
/// subset does not hold. The caller falls back to the runtime-linked image on `Err`.
pub fn try_compile_standalone(
    program: &ResidualProgram,
    facts: &AotFacts,
    out_path: &std::path::Path,
) -> Result<StandaloneReport, UnsupportedReason> {
    let plan = plan::plan(program, facts)?;
    let object = object::object_bytes(program, &plan)?;
    let binary_bytes = object::link(&object, out_path)?;
    Ok(StandaloneReport {
        binary_bytes,
        functions: plan.functions.len(),
        scoped_functions: plan
            .functions
            .iter()
            .filter(|function| function.reset)
            .count(),
    })
}
