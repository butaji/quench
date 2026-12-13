//! The lane's entries the compiled tiers call whose lane form is generic or speaks lane-only types: each is
//! stated here over plain types and trait objects, under a `quench_lane_*` symbol the compiled tiers declare
//! (`compiled::lane_interface`), and checked against that declaration.
use super::*;

/// Runs the loop kernel the record `ip` heads, if it holds one (`loop_kernel::kernel_at`, `enter_kernel`): whether it
/// ran any iteration.
///
/// # Safety
/// `cx` is the running lane's context, `ip` a live record of the view whose first record is `(*cx).base`.
#[unsafe(export_name = "quench_lane_kernel_ran")]
pub(crate) unsafe fn kernel_ran(cx: *mut LaneContext, ip: Ip) -> bool {
    // SAFETY: the caller's contract.
    unsafe { loop_kernel::kernel_at((*cx).base, ip) }
        .is_some_and(|kernel| unsafe { loop_kernel::enter_kernel(kernel, cx, (*cx).registers, ip) })
}
const _: [unsafe fn(*mut LaneContext, Ip) -> bool; 2] = [kernel_ran, crate::compiled::lane_interface::kernel_ran];

/// Whether a kernel runs the loop `span` in fewer instructions than a tier's rows (`LoopKernel::beats_rows`).
#[unsafe(export_name = "quench_lane_kernel_beats_rows")]
pub(crate) fn kernel_beats_rows(
    decoded: &[WideInstruction],
    constants: &[Value],
    function: &Function,
    span: (usize, usize),
    live: Option<&quench_runtime::compile::liveness::RegisterMasks>,
) -> bool {
    loop_kernel::LoopKernel::beats_rows(decoded, constants, function, span, live)
}
const _: [fn(
    &[WideInstruction],
    &[Value],
    &Function,
    (usize, usize),
    Option<&quench_runtime::compile::liveness::RegisterMasks>,
) -> bool; 2] = [kernel_beats_rows, crate::compiled::lane_interface::kernel_beats_rows];

/// `call_body_forms::leaf_body` with the private-name test as a trait object.
#[unsafe(export_name = "quench_lane_leaf_body_of")]
pub(crate) fn leaf_body_of(
    body: &Function,
    code: &ResidualProgram,
    private: &dyn Fn(quench_runtime::bytecode::Atom) -> bool,
) -> Option<LeafForm> {
    call_body_forms::leaf_body(body, code, private)
}
const _: [fn(&Function, &ResidualProgram, &dyn Fn(quench_runtime::bytecode::Atom) -> bool) -> Option<LeafForm>; 2] =
    [leaf_body_of, crate::compiled::lane_interface::leaf_body_of];

/// `native_frames::in_innermost_frame` with the helper as a trait object.
#[unsafe(export_name = "quench_lane_in_innermost_frame_of")]
pub(crate) fn in_innermost_frame_of(cx: *mut LaneContext, helper: &mut dyn FnMut() -> u64) -> u64 {
    native_frames::in_innermost_frame(cx, helper)
}
const _: [fn(*mut LaneContext, &mut dyn FnMut() -> u64) -> u64; 2] =
    [in_innermost_frame_of, crate::compiled::lane_interface::in_innermost_frame_of];

/// `in_place_in_lane` with a Value-making operation as a trait object.
#[unsafe(export_name = "quench_lane_in_place_value_in_lane")]
pub(crate) fn in_place_value_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    operation: &mut dyn FnMut(&mut Vm, &ResidualProgram) -> Result<Value, JsError>,
) -> Option<Value> {
    in_place_in_lane(cx, ip, operation)
}
const _: [fn(*mut LaneContext, Ip, &mut dyn FnMut(&mut Vm, &ResidualProgram) -> Result<Value, JsError>) -> Option<Value>; 2] =
    [in_place_value_in_lane, crate::compiled::lane_interface::in_place_value_in_lane];
