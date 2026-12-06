//! The inputs a loop region's analysis takes from the running lane: the calls its code may
//! make directly (`region_calls`, `unit_region_calls`) and the function the lane runs.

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

/// The calls of `function` a Cranelift region of it calls by their entries: the callees its call
/// sites reached, whose bodies are then in demand (`bind_callees`), as a lane body's are.
pub(crate) fn unit_region_calls(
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
    // A callee with no published body yet is called through its entry cell, which holds its body
    // once that publishes: the region compiled before its callees still calls them natively.
    let candidates = direct_callees_in_lane(machine, own, function, program, body);
    for callees in &candidates {
        crate::compiled::bind_region_callees(callees, own);
    }
    crate::compiled::RegionCalls::direct(candidates)
}

/// The running activation's function in `code`, the context's program: its index, body and
/// decoded code, and the program's constants, from which a loop site's region is analyzed.
pub(crate) fn loop_function_in_lane(
    cx: *mut LaneContext,
    code: &ResidualProgram,
) -> Option<(
    u32,
    &quench_runtime::bytecode::Function,
    Vec<WideInstruction>,
    Vec<Value>,
)> {
    let machine = unsafe { vm(cx) };
    let function_index = machine.lanes.lane_stack.top_frame().map_or_else(
        || machine.call_stack.frames[unsafe { (*cx).frame() }].function,
        |activation| activation.function(),
    );
    let function = code.function_get(function_index as usize)?;
    let constants = machine
        .programs
        .constants(unsafe { (*cx).program })
        .to_vec();
    Some((
        function_index,
        function,
        function.instructions().collect(),
        constants,
    ))
}
