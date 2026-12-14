//! A job's window: the activation over its suspended frame's register file that a job's lane enters,
//! at its resume point or raising the error a throwing resume delivers there.
use super::*;
use crate::dispatch_fast::body_calls::{Entering, enter_suspended_in_lane, resumed_start_in_lane};
use quench_runtime::vm::activation::FrameRecord;

/// A job's activation over its frame's register file, ready to enter (`Vm::admit_job`): the
/// frame the owner keeps, the window and the records of its function's view, where the frame
/// resumes, what the lane is made for it and its first activation. The guest-stack guard lasts
/// the run.
pub(super) struct JobWindow {
    pub(super) frame: *mut FrameRecord,
    pub(super) registers: *mut Value,
    pub(super) base: Ip,
    pub(super) pc: usize,
    pub(super) entry: PreparedEntry,
    pub(super) activation: Activation,
    pub(super) _stack: quench_runtime::stack::StackGuard,
}

impl JobWindow {
    /// Enters the window in `cx`, the context made for it: the activation is the lane stack's
    /// first, the frame's loops and scope chain resume as its own (`LaneStack::iterators`,
    /// `LaneStack::with_objects`), and the lane continues where the frame resumes in its
    /// function's view (`enter_suspended_in_lane`, as `entering` says).
    pub(super) fn enter(&self, cx: *mut LaneContext, entering: Entering) -> Ip {
        // SAFETY: the lane stack's limit admits its first activation, which resumes over the
        // frame's registers, nothing else writing them.
        unsafe {
            (*cx).memory = MemoryView::script(cx);
            let stack = &mut vm(cx).lane_stack;
            stack.push_generator_activation(self.activation);
            stack.restore_iterators(0, &mut (*self.frame).active_iterators);
            stack.restore_with_objects(0, &mut *self.frame);
            vm(cx).record_window_owner(&*(*cx).code, 0);
            resumed_start_in_lane(
                cx,
                enter_suspended_in_lane(cx, &self.entry, self.registers, self.pc, entering),
            )
        }
    }

    /// Enters the window as `enter` does, to raise `error` at the instruction the frame
    /// suspended at, the one before its resume point: a handler of its function covering that
    /// record catches the error, else the activation ends in its owner (`raised_exit_in_lane`).
    /// The record the lane exits at.
    pub(super) fn enter_raising(&self, cx: *mut LaneContext, error: JsError) -> Ip {
        self.enter(cx, Entering::Raises);
        let suspended = self.pc.saturating_sub(1);
        // SAFETY: the running lane's context.
        let vm = unsafe { vm(cx) };
        vm.lane.completion.raise(error);
        vm.lane.raise_site = crate::compiled::raise_site(self.entry.function, suspended as u32);
        // SAFETY: the suspended instruction's record lies in its function's view, which `base` starts.
        raised_exit_in_lane(cx, unsafe { self.base.add(suspended) })
    }
}
