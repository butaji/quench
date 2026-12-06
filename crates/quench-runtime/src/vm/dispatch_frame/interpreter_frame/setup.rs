use super::*;

impl<'a> InterpreterFrame<'a> {
    /// The frame over the running activation `frame` of the VM `vm`, its registers and locals read and written in
    /// place; `pc` is the resume PC the row's effects are made at.
    #[inline(always)]
    pub(super) fn over(
        vm: *mut Vm,
        program: &'a ResidualProgram,
        frame: usize,
        pc: usize,
        allow_inline_calls: bool,
    ) -> Self {
        // SAFETY: `vm` is the running VM, live for the row. The register and local pointers are the
        // running activation's, which stay allocated for the activation's run.
        let (registers, locals, locals_len, function) = unsafe {
            let running = &mut (&mut *vm).call_stack.frames[frame];
            (
                running.registers.as_mut_ptr(),
                running.locals.as_mut_ptr(),
                running.locals.len(),
                running.function,
            )
        };
        let site = CallSite {
            owner: VarOwner::Frame(frame),
            function,
            resume: pc,
        };
        Self {
            vm,
            program,
            site,
            registers,
            locals,
            locals_len,
            raised: None,
            stashed: Value::UNDEFINED,
            resume: None,
            allow_inline_calls,
            pushed: None,
        }
    }
}
