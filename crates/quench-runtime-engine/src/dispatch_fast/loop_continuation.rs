//! Loop continuation: the lane loop exit and its continuation state.

use super::*;

#[quench_macros::ext(DispatchFastVm)]
impl Vm {
    /// `LaneStack::unprove_view_entries` on every lane stack that may run again: the live one,
    /// the parked runs' (`nested_lane_run`) and the spares, whose entries a later run of the
    /// same generation admits.
    #[cold]
    #[inline(never)]
    fn unprove_view_entries(&mut self, view: &LaneView) {
        let view = std::ptr::from_ref(view);
        self.lane_stack.unprove_view_entries(view);
        for parked in &mut self.lane.roots {
            parked.stack.unprove_view_entries(view);
        }
        for spare in &mut self.lane.spare_stacks {
            spare.unprove_view_entries(view);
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

script_handler! {
    /// f64 square root: an arithmetic operator, so a NaN operand matters
    /// only as a NaN (see `float_bits64`), and its result is held in place.
    pub(super) fn f64_sqrt_miss<ACC: u8>(cx, r, ip, i, view) {
        let input = f64::from_bits(read::<ACC, ACC_B>(r, i.b, view).float_bits64());
        let root = quench_runtime::staged::math::float_unary(quench_runtime::staged::math::FloatUnary::Sqrt, input);
        produce!(cx, r, ip, i.a, Value::from_float_bits64(root.to_bits()), view)
    }
}
