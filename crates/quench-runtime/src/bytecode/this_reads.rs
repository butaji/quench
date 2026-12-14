//! Whether a function's activation reads its `this`: the one fact a direct call needs to write the receiver into the
//! callee's window header (`CONTEXT_THIS`, `quench-bjit/stencils/call_rows.rs`). Conservative: any op that may read it counts.

use super::*;

/// Whether `function` of `code` may read the `this` of its activation: it loads, initializes or checks `this`, reads a
/// field, stores or calls through it, makes an arrow that reads an implicit binding, or reads its scope by name.
pub fn activation_reads_this(code: &ResidualProgram, function: &Function) -> bool {
    function.has_dynamic_scope_access()
        || function.instructions().any(|instruction| {
            let op = instruction.op();
            op.immediate_role() == ImmediateRole::SuperinstructionIndex
                || match op {
                    Op::InitializeThis | Op::SuperCallCheck => true,
                    Op::MakeClosure => arrow_chain_reads_implicit_bindings(
                        code,
                        instruction.closure_function_index(),
                    ),
                    _ => reads_receiver(code, instruction),
                }
        })
}
