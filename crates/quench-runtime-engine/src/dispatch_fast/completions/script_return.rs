//! The lane's primitives of a script activation's return (`call_return::ScriptReturn`), one per
//! record leaf form.
use super::*;

/// The lane's primitives of a script activation's return (`call_return::ScriptReturn`), for a
/// record of leaf form `LEAF`: `window` is the running plain frame's, which a returning run moves.
pub(crate) struct LaneScriptReturn<const LEAF: u8> {
    pub(in crate::dispatch_fast) cx: *mut LaneContext,
    pub(crate) window: Registers,
}

impl<const LEAF: u8> LaneScriptReturn<LEAF> {
    /// The return of the running activation, from the lane stack's running plain window.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn running(cx: *mut LaneContext) -> Self {
        Self {
            cx,
            window: Registers(unsafe { vm(cx) }.lane_stack.plain.registers.get()),
        }
    }
}

impl<const LEAF: u8> quench_runtime::staged::call_return::ScriptReturn for LaneScriptReturn<LEAF> {
    type Value = Value;
    type Returned = (Registers, Ip);
    #[inline]
    fn leaf(&self) -> bool {
        LEAF != NOT_LEAF
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn leaf_header(&mut self, value: Value) -> Option<(Registers, Ip)> {
        super::super::leaf_calls::lane_return_leaf_header(self.cx, value, LEAF)
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn complete_leaf(&mut self, value: Value) -> Option<(Registers, Ip)> {
        complete_leaf_in_lane(self.cx, value, LEAF)
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn plain_header(&mut self, value: Value) -> Option<(Registers, Ip)> {
        lane_return_header::<false>(self.cx, self.window, value)
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn returning_run(&mut self) -> Option<usize> {
        returning_plain_run(self.cx, self.window)
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn pop_returning(&mut self, above: usize) {
        // The run's frames were proved by `returning_plain_run`, which read their headers: the pops are one
        // walk down the caller links and one write of the plain words, not a staged pop per frame.
        if above == 0 {
            return;
        }
        let stack: &mut LaneStack = &mut unsafe { vm(self.cx) }.lane_stack;
        let (mut released, mut window, mut base) = (self.window, self.window, std::ptr::null());
        for _ in 0..above {
            released = window;
            let (_, caller_registers, caller_base) = window.plain_caller();
            (window, base) = (caller_registers, caller_base);
        }
        let before = stack.activation_count();
        stack.plain.depth.set(stack.plain.depth.get() - above);
        stack.clear_invalidations(before - above, before);
        stack.plain.registers.set(window.0);
        stack.frames_changed();
        // SAFETY: plain windows are the lane stack's own, so the outermost one's release is the top's move.
        unsafe { stack.values.set_top(released.0) };
        self.window = window;
        unsafe { ((*self.cx).registers, (*self.cx).base) = (window, base) };
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn side_return(&mut self, value: Value) -> Option<(Registers, Ip)> {
        return_from_in_lane::<false, false, false, false>(self.cx, value)
    }
}
