use super::*;

/// The dispatch payload word of an entry: zero for a numeric completion, else the context's adapter payload.
pub(super) fn entry_payload(
    stage: &mut Emit<'_, '_>,
    numeric: bool,
    context: ir::Value,
) -> ir::Value {
    if numeric {
        stage.raw_const(Lane::I64, 0)
    } else {
        stage.raw_load(
            Lane::I64,
            regions::dispatch(),
            context,
            std::mem::offset_of!(CallContext, head.adapter_payload) as i32,
        )
    }
}

/// Whether the region has a call-like instruction, which exits to the native caller.
pub(super) fn has_native_calls(inputs: &Inputs<'_>, completion: &Completion) -> bool {
    completion.status_and_pc()
        && inputs.unit.instructions.iter().any(|instruction| {
            instruction.op().control_flow_layout()
                == quench_runtime::bytecode::ControlFlowLayout::Call
        })
}
