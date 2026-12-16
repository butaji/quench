//! Loop continuation: the lane loop exit and its continuation state.

use super::*;

#[quench_macros::ext(DispatchFastVm)]
impl Vm {
    /// Retires every script call target and link (`LaneStack::clear_script_targets`) on every lane
    /// stack that may run again: the live one, the parked runs' (`nested_lane_run`) and the spares,
    /// whose targets a later run of the same generation admits. A view whose entry cell just
    /// published a body makes its entries' proofs (`Admission::UNPROVEN`) stale, as a proved call
    /// would skip the body.
    #[cold]
    #[inline(never)]
    fn retire_view_targets(&mut self) {
        self.lane_stack.clear_script_targets();
        for parked in &mut self.lane.roots {
            parked.stack.clear_script_targets();
        }
        for spare in &mut self.lane.spare_stacks {
            spare.clear_script_targets();
        }
    }
}

pub(crate) use crate::compiled::lane_types::RETIRED_HEADER;

/// Where the lane goes after a loop site's native attempt. A native run's leave is `Exit`, the lane's one exit
/// vocabulary (`LaneExit`); whether an `At` leave is the loop's guard or the jump past it is `LaneExit::is_guard_of`.
pub(crate) enum LoopContinuation {
    /// Take the backward jump in the interpreter.
    Jump,
    /// The region's code compiles: take the jump, which declines nothing.
    Compiling,
    /// Native code of a stitched region left inside an inlined callee, and the lane recovered the
    /// activations around it (`inlined_continuation_in_lane`).
    Recovered(LaneBodyLeft),
    /// The backward jump's safepoint ends the execution termination stopped.
    Safepoint,
    /// The native run left at this exit.
    Exit(crate::compiled::LaneExit),
}

/// The square root of the operand, written to the result register and carried as the accumulator.
fn f64_sqrt_step<const ACC: u8>(r: Registers, ip: Ip, i: &LaneInstruction, view: Carried) -> Resumed {
    let input = f64::from_bits(read::<ACC, ACC_B>(r, i.b, view).float_bits64());
    let root = quench_runtime::staged::math::float_unary(quench_runtime::staged::math::FloatUnary::Sqrt, input);
    let value = Value::from_float_bits64(root.to_bits());
    r.set(Register::from_raw(i.a), value);
    Resumed::At(r, following(ip), Carried { acc: Slot::of(value), ..view })
}

miss_projection! {
    /// f64 square root: an arithmetic operator, so a NaN operand matters
    /// only as a NaN (see `float_bits64`), and its result is held in place.
    pub(super) fn f64_sqrt_miss<ACC: u8>(cx, r, ip, i, view)
        chain [ resume f64_sqrt_step::<ACC>(r, ip, i, view) ]
}
