//! A JavaScript step's dispatch for one activation (`with`), and the frame-storage check and
//! the callout steps that native operations make.

use super::*;

#[quench_macros::ext(JsStepDispatchOps1)]
impl JsStepDispatch {
    /// Construct and consume one owned activation in the entry's scope. The
    /// large dispatch does not cross an optional aggregate-return boundary.
    #[cfg(feature = "native-execution")]
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn with<R>(
        vm: &mut Vm,
        program_id: ProgramId,
        frame: usize,
        start_pc: usize,
        allow_inline_calls: bool,
        views: bool,
        run: impl FnOnce(&mut Self, &mut Vm) -> R,
    ) -> Option<R> {
        let function = vm.frames[frame].function;
        Self::with_function(
            vm,
            program_id,
            (frame, function),
            start_pc,
            allow_inline_calls,
            views,
            run,
        )
    }
    /// `with` for `function` of `program_id`, which runs above VM frame `frame`: a frameless
    /// activation's function is not its frame's, and may not be of the frame's program.
    /// The program is held as a local for the run: the payload borrows it (`residual`), and
    /// holding it keeps its record from unique-owner release while the dispatch runs. Reentrant
    /// entries own separate payloads, never a VM-local ID in TLS.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn with_function<R>(
        vm: &mut Vm,
        program_id: ProgramId,
        (frame, function): (usize, u32),
        start_pc: usize,
        allow_inline_calls: bool,
        views: bool,
        run: impl FnOnce(&mut Self, &mut Vm) -> R,
    ) -> Option<R> {
        let program = vm.programs.get(program_id)?;
        let body = program.function_get(function as usize)? as *const _;
        let mut dispatch = Self::activation_dispatch(
            vm,
            (program_id, frame, body, &program),
            (start_pc, allow_inline_calls),
        );
        if views {
            dispatch.refresh_heap_bases(vm, &program);
        }
        Some(run(&mut dispatch, vm))
    }

    /// The dispatch of `function`'s activation at VM frame `frame`, bound to the frame's registers
    /// and locals and to the receiver it holds.
    #[inline]
    fn activation_dispatch(
        vm: &mut Vm,
        (program_id, frame, body, program): (
            ProgramId,
            usize,
            *const Function,
            &Rc<ResidualProgram>,
        ),
        (start_pc, allow_inline_calls): (usize, bool),
    ) -> JsStepDispatch {
        let vm_word = vm as *mut Vm as usize;
        let activation = &mut vm.frames[frame];
        let dispatch = JsStepDispatch {
            head: JsStepHead {
                native_locals: activation.locals.as_mut_ptr(),
                local_count: activation.locals.len(),
                vm: vm_word,
                residual: Rc::as_ptr(program) as usize,
                ..JsStepDispatch::idle().head
            },
            program_id,
            frame,
            allow_inline_calls,
            start_pc,
            native_registers: activation.registers.as_mut_ptr(),
            register_count: activation.registers.len(),
            body,
            ..JsStepDispatch::idle()
        };
        Self::write_receiver(&dispatch, &vm.frames[frame]);
        dispatch
    }

    /// Writes the receiver a frame holds into its activation's header. The prologue already
    /// coerced `this` (`Vm::call_this_value`); a frame that has not initialized it leaves the
    /// receiver `DELETED`, at which a body's `LoadThis` leaves.
    fn write_receiver(dispatch: &JsStepDispatch, frame: &Frame) {
        let this = if frame.fixed_this {
            frame.this
        } else {
            Value::DELETED
        };
        // SAFETY: the activation's register file is live for this run, and its header is its own.
        unsafe { set_frame_word(dispatch.native_registers, CONTEXT_THIS, this.to_bits()) };
    }
}

#[cfg(feature = "native-execution")]
pub(super) fn js_native_frame_storage_unchanged(frame: &Frame, dispatch: &JsStepDispatch) -> bool {
    frame.registers.len() == dispatch.register_count
        && frame.registers.as_ptr() == dispatch.native_registers
        && frame.locals.len() == dispatch.local_count
        && frame.locals.as_ptr() == dispatch.native_locals
}
#[cfg(feature = "native-execution")]
pub(super) enum JsCalloutStep {
    Continue(usize),
    Stop(JsNativeStep),
}

/// Resolve a compiler opcode identity to its derived semantic helper. The opcode
/// inventory generates this mapping; linked entries never dispatch an opcode.
#[cfg(feature = "native-execution")]
pub fn native_js_operation_entry_for(opcode: usize) -> Option<NativeJsOperationEntry> {
    Op::from_index(opcode).map(Op::native_semantic_entry)
}
