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

/// Where the lane goes after a loop site's native attempt.
pub(crate) enum LoopContinuation {
    /// Take the backward jump in the interpreter.
    Jump,
    Resume(u32),
    /// The general path executes the instruction at this PC.
    Exit(u32),
    /// The general path executes callee PC `pc` of inlined frame `frame`, in the activation
    /// its call makes (`LaneExit::Inlined`).
    Inlined {
        frame: usize,
        pc: u32,
    },
    /// Native code of a stitched region left inside an inlined callee, and the lane recovered the
    /// activations around it (`inlined_continuation_in_lane`).
    Recovered(LaneBodyLeft),
    /// The backward jump's safepoint ends the execution termination stopped.
    Safepoint,
    /// The region's code compiles: take the jump, which declines nothing.
    Compiling,
    /// The region completed its activation with this value at this record.
    Completed(u32, Value),
    /// The call at record `pc` returned `value` to an activation whose body was retired during it (`LaneExit::Retired`):
    /// the activation resumes after the call with the value as the call's result (`retired_left_in_lane`).
    Retired { pc: u32, value: Value },
    /// The region raised the exception in `Vm::lane_raised` at this record: unwind from it.
    Threw(u32),
    /// A call activated the callee's lane body: leave the run in that activation.
    Callee,
}

/// The square root of the operand, written to the result register and carried as the accumulator.
fn f64_sqrt_step<const ACC: u8>(r: Registers, ip: Ip, i: &LaneInstruction, view: Carried) -> Resumed {
    let input = f64::from_bits(read::<ACC, ACC_B>(r, i.b, view).float_bits64());
    let root = quench_runtime::staged::math::float_unary(quench_runtime::staged::math::FloatUnary::Sqrt, input);
    let value = Value::from_float_bits64(root.to_bits());
    r.set(i.a, value);
    Resumed::At(r, following(ip), Carried { acc: Slot::of(value), ..view })
}

miss_projection! {
    /// f64 square root: an arithmetic operator, so a NaN operand matters
    /// only as a NaN (see `float_bits64`), and its result is held in place.
    pub(super) fn f64_sqrt_miss<ACC: u8>(cx, r, ip, i, view)
        chain [ resume f64_sqrt_step::<ACC>(r, ip, i, view) ]
}
