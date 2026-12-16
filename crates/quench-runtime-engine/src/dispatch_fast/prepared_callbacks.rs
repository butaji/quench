//! Prepared callbacks: the prepared shapes, callback trampolines and prepared entries.

use super::*;
use crate::dispatch_fast::proof::Why;
use crate::dispatch_fast::rewrite;

#[quench_macros::ext(PreparedShapeOps1)]
impl PreparedShape {
    /// The shape of `target`'s activations from the native whose caller's context is
    /// `caller`, for calls passing `argc` values; `None` for a gathering target, whose rest
    /// array each call makes (`activate_keeping_in_lane`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn of(caller: &LaneContext, call: Ip, target: &ScriptCallTarget, argc: usize) -> Option<Self> {
        if target.entry == CallEntry::Gathers || argc > usize::from(u16::MAX) {
            return None;
        }
        Some(Self::admitted(caller, call, target, argc))
    }

    /// The shape of an activation `target` admits for `argc` values: the activation it makes, and
    /// the header of a callback that keeps nothing.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn admitted(caller: &LaneContext, call: Ip, target: &ScriptCallTarget, argc: usize) -> Self {
        let (params, registers) = (usize::from(target.params), usize::from(target.registers));
        let keeps = target.forwards() || argc > params && !target.drops_extra_arguments();
        let size = if keeps { registers + argc } else { registers };
        let activation = Activation::of_parts(
            target.function,
            call,
            caller.base,
            caller.registers,
            caller.program,
            ActivationKind::Script(ScriptActivation {
                callee: target.callee,
                argc: if keeps { argc } else { argc.min(params) } as u16,
                completion: Completion::ReturnsToNative,
                forwards: keeps,
                kept: if keeps { target.registers } else { 0 },
                environment: false,
                record: std::ptr::null_mut(),
            }),
        );
        let room = usize::from(target.room).max(fill_room::<ACTIVATION_FILL_BLOCK>(size));
        Self {
            argc,
            activation,
            header: Self::header_of(caller, call, target, argc, keeps),
            registers,
            passed: argc.min(params),
            keeps,
            size,
            room,
        }
    }

    /// The header of a callback that keeps nothing: it is pushed as a plain activation returning
    /// through the trampoline; one that keeps its values needs the record's `kept`.
    fn header_of(
        caller: &LaneContext,
        call: Ip,
        target: &ScriptCallTarget,
        argc: usize,
        keeps: bool,
    ) -> Option<CallbackHeader> {
        let params = usize::from(target.params);
        (!keeps).then(|| {
            // SAFETY: the lane's VM, which outlives its context; the trampoline is the lane stack's.
            let (trampoline, result) = unsafe { (*caller.vm).lane_stack.callback_return.bind() };
            CallbackHeader {
                plain: quench_runtime::staged::protocol::PlainHeader::new(
                    trampoline,
                    result,
                    caller.base.expose_provenance() as u64,
                    target.function,
                    argc.min(params) as u16,
                    0,
                    target.callee.to_bits(),
                ),
                program: u64::from(caller.program.raw()),
                call,
                caller_registers: caller.registers,
            }
        })
    }
}

#[quench_macros::ext(CallbackTrampolineOps1)]
impl CallbackTrampoline {
    /// Binds the handler of the VM `H` (`callback_trampoline_returned`) to its records, and answers
    /// the words a callback's header names: its call record and its result window. The call
    /// record is never dispatched; it holds the handler too.
    fn bind(&mut self) -> (u64, u64) {
        let handler = lane_row!(callback_trampoline_returned).handler();
        for record in &mut self.records {
            rewrite::detached(record, handler, Why::INSTALL.rule());
        }
        // The array steps' pair, bound with it: a step's header is its shape's with the call
        // record replaced (`step_call`).
        let stepping = lane_row!(array_step_returned).handler();
        for record in &mut self.steps {
            rewrite::detached(record, stepping, Why::INSTALL.rule());
        }
        (
            self.records.as_ptr().expose_provenance() as u64,
            self.result.as_ptr().expose_provenance() as u64,
        )
    }

    /// The call record word an array step's header names (`steps[0]`), whose `following` is the
    /// stepping record. Bound once `bind` ran for a shape, which every step's shape did.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn step_call(&self) -> u64 {
        self.steps.as_ptr().expose_provenance() as u64
    }
}

/// The native's caller's registers restored and the callback's value its completion, leaving the lane at its call.
fn callback_trampoline_step(cx: *mut LaneContext, r: Registers, i: &LaneInstruction) -> Resumed {
    let vm = unsafe { vm(cx) };
    let value = r.get(Register::from_raw(i.a));
    let stack = &mut vm.lane_stack;
    let (call, caller_registers) = (stack.callback_return.call.get(), stack.callback_return.caller_registers.get());
    // SAFETY: the running lane's context, which nothing else accesses.
    unsafe { (*cx).registers = caller_registers };
    // What the callback's loops and scopes owned completed with it.
    stack.drop_owned_from(stack.activation_count());
    vm.lane.completion.set(LaneCompletion::NativeReturned(value));
    Resumed::Exit(exit(cx, LaneExit::At((call) as usize)))
}

miss_projection! {
    /// `records[1]` of the return trampoline (`CallbackTrampoline`): the callback's plain return
    /// wrote its value to the trampoline's result register and restored its caller's records
    /// and the values' top. The native's caller's registers are the context's again and the run
    /// ends with the value, which the native receives, as `complete_native_callback_in_lane` ends a
    /// callback's record.
    pub(super) fn callback_trampoline_returned<>(cx, r, ip, i, view)
        chain [ resume callback_trampoline_step(cx, r, i) ]
}
#[quench_macros::ext(PreparedEntryOps1)]
impl PreparedEntry {
    /// The window layout the callback family's rows fill (`staged::call_callback::CallbackWindow`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn window(&self) -> quench_runtime::staged::call_callback::CallbackWindow {
        quench_runtime::staged::call_callback::CallbackWindow {
            registers: self.registers as u16,
            passed: self.passed,
            argc: self.argc,
            keeps: self.keeps,
        }
    }

    /// The frame context its callee runs with (`staged::protocol::WindowContext`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn context(&self) -> quench_runtime::staged::protocol::WindowContext<u64> {
        quench_runtime::staged::protocol::WindowContext {
            this: self.this.to_bits(),
            env: self.env.to_bits(),
            capture: self.capture.expose_provenance() as u64,
        }
    }
}

#[quench_macros::ext(PreparedShapeOps2)]
impl PreparedShape {
    /// The entry of its activations of `target` with `this`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn entry(&self, target: &ScriptCallTarget, this: Value) -> PreparedEntry {
        PreparedEntry {
            view: target.view,
            env: target.env,
            capture: target.capture,
            this,
            registers: self.registers,
            passed: self.passed as u16,
            argc: self.argc as u16,
            keeps: self.keeps,
            size: self.size,
            program: target.program(),
            function: target.function,
        }
    }
}
