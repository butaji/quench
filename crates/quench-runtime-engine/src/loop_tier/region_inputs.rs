//! The inputs a loop region's analysis takes from the running lane: the calls its code may
//! make directly (`region_calls`) and the function the lane runs.

use super::*;

/// The calls of `function` that a BaseJIT region of it may inline: the callees its call sites
/// reached, which the lane would activate in place (`direct_callees_in_lane`).
pub(crate) fn region_calls(
    cx: *mut LaneContext,
    machine: &mut Vm,
    program: &ResidualProgram,
    function: u32,
) -> crate::compiled::RegionCalls {
    // SAFETY: the program's views outlive the lane run.
    let own = unsafe { &*(*cx).views }
        .get(function as usize)
        .and_then(quench_runtime::vm::program_store::derived_lane_view);
    let (Some(own), Some(body)) = (own, program.function_get(function as usize)) else {
        return Default::default();
    };
    let candidates = direct_callees_in_lane(machine, own, function, program, body);
    machine.region_calls(program, function, own, &candidates)
}

/// The running activation's function in `code`, the context's program: its index, body and
/// decoded code, from which a loop site's region is analyzed.
pub(crate) fn loop_function_in_lane(
    cx: *mut LaneContext,
    code: &ResidualProgram,
) -> Option<(
    u32,
    &quench_runtime::bytecode::Function,
    Vec<WideInstruction>,
)> {
    let machine = unsafe { vm(cx) };
    let function_index = machine.lane_stack.top_frame().map_or_else(
        || machine.frames[unsafe { (*cx).frame() }].function,
        |activation| activation.function(),
    );
    let function = code.function_get(function_index as usize)?;
    Some((function_index, function, function.instructions().collect()))
}
