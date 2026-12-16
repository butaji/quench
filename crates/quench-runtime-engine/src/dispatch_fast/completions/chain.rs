//! The lane's chain of returning activations: a run of returning calls and a crossing return
//! complete through `call_return::ReturningChain`, whose primitives are the lane's.
use super::*;
use quench_runtime::staged::call_complete::{concrete_side_completion, frame_packed};
use quench_runtime::staged::call_return::ChainCompletion;

/// The walk's frames as the chain reads them: a script activation's, or `None` for any other.
/// Always inlined, as the walk is: an adapter's out-of-line `next` would build and copy each
/// frame's whole view for the one or two fields the chain reads.
struct ScriptFrames<I>(I);

impl<I: Iterator<Item = ActivationView>> Iterator for ScriptFrames<I> {
    type Item = Option<ActivationView>;

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn next(&mut self) -> Option<Option<ActivationView>> {
        self.0.next().map(|frame| frame.completion().map(|_| frame))
    }
}

/// The lane's primitives of a returning chain and a crossing return (`call_return::ReturningChain`).
pub(in crate::dispatch_fast) struct LaneChain {
    pub(in crate::dispatch_fast) cx: *mut LaneContext,
}

impl quench_runtime::staged::call_return::ReturningChain for LaneChain {
    type Value = Value;
    type Resume = Resumed;
    type Frame = ActivationView;
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn frames(&mut self) -> impl Iterator<Item = Option<ActivationView>> {
        // The run walked where its frames are, headers with their side records, then records: no
        // spill and no record built (one-frame-one-call.md F4).
        ScriptFrames(unsafe { vm(self.cx) }.lane_stack.frames_innermost())
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn completion(frame: &ActivationView) -> ChainCompletion {
        match frame.completion() {
            Some(Completion::Plain) => ChainCompletion::Plain,
            Some(Completion::Cross) => ChainCompletion::Cross,
            _ => ChainCompletion::Flagged,
        }
    }
    // SAFETY: the call record belongs to the caller's live view.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn call_result(frame: &ActivationView) -> u64 {
        u64::from(unsafe { (*frame.call()).a })
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn discard(&mut self, above: usize, outermost: ActivationView) {
        // The inner ones go where they are: script activations hold no Wasm storage
        // (`LaneStack::pop_activation`), and their windows lie above the outermost's, which its
        // return releases. What they owned goes with them.
        let vm = unsafe { vm(self.cx) };
        vm.lane_stack
            .drop_owned_from(vm.lane_stack.activation_count() - above);
        for _ in 0..above {
            // SAFETY: an activation runs, a script one of the chain.
            unsafe { vm.lane_stack.discard_top_frame() };
        }
        if above != 0 {
            // The outermost runs now: its window is the running one its return pops.
            unsafe { (*self.cx).registers = Registers(outermost.window_ptr()) };
        }
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn reenter_caller(&mut self, outermost: ActivationView) {
        enter_program_in_lane(self.cx, outermost.caller_program());
        unsafe { (*self.cx).memory = MemoryView::script(self.cx) };
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn complete_plain(&mut self, value: Value) -> Option<Resumed> {
        complete_plain_activation_in_lane::<NOT_LEAF>(self.cx, value)
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn plain_header_crosses(&mut self) -> Option<bool> {
        let stack = &unsafe { vm(self.cx) }.lane_stack;
        (stack.plain.depth.get() != 0).then(|| {
            concrete_side_completion(frame_packed(
                &mut read_stage(self.cx),
                stack.plain.registers.get().expose_provenance() as u64,
            ))
            .crosses
        })
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn return_crossing(&mut self, value: Value) -> Option<Resumed> {
        let (registers, next) = return_from_in_lane::<true, false, false, false>(self.cx, value)?;
        Some(Resumed::At(registers, next, Carried::script(self.cx)))
    }
}
