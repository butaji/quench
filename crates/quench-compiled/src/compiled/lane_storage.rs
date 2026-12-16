//! What a lane run binds in the thread's lane frame: a VM's constants once, the rest per run.

use super::*;

#[quench_macros::ext(JsStepDispatchOps2)]
impl JsStepDispatch {
    /// A direct call reads the current lane context, including after a nested entry returns.
    #[inline]
    pub fn bind_lane_context(&mut self, context: usize) {
        self.head.lane_context = context;
        // SAFETY: `context` is the running lane's context, which the run binds (`LaneContext`).
        self.head.callee_acc = unsafe {
            std::ptr::addr_of!(
                (*(context as *const quench_runtime::vm::engine_types::LaneContext)).callee.callee_acc
            )
        }
        .addr();
    }

    /// What a VM may change between native entries: the call targets its eval state admits. The host's
    /// tail-call setting is the VM's for its life (its lane views are derived with it), so it is bound
    /// once, where the frame first meets the VM (`bind_native_storage`), not per entry.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn bind_run_storage(&mut self, vm: &Vm) {
        self.call_targets = if vm.eval.direct || vm.eval.parameter {
            NO_CALL_TARGETS.as_ptr()
        } else {
            vm.call.targets.as_ptr()
        } as usize;
    }

    /// The storage a lane run reads: the thread's lane frame binds a VM's constants when it
    /// first meets the VM, and each run binds only what the VM may have changed since.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub unsafe fn bind_lane_storage(&mut self, vm: *mut Vm) {
        if self.vm == vm.addr() {
            // SAFETY: the VM outlives the run that binds it.
            self.bind_run_storage(unsafe { &*vm });
        } else {
            self.vm = vm.addr();
            // SAFETY: `vm` is the live VM this lane frame binds (`bind_lane_storage`'s caller).
            unsafe { self.bind_native_storage(vm) };
        }
    }

    /// A lane entry's refresh: the bases stand while this VM's record layout and atom words are
    /// as the last entry read them (a helper's refresh in between only made them fresher).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn refresh_object_bases_at_entry(&mut self, vm: &Vm) {
        self.refresh_object_bases(vm);
    }
}
