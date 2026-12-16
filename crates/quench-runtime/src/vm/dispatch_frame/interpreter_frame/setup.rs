use super::*;

impl<'a> InterpreterFrame<'a> {
    /// The frame over the running activation `frame` of the VM `vm`, its registers and locals read and written in
    /// place; `pc` is the resume PC the row's effects are made at, and `instruction` the record the row runs.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn over(
        vm: *mut Vm,
        program: &'a ResidualProgram,
        frame: usize,
        pc: usize,
        allow_inline_calls: bool,
        instruction: WideInstruction,
    ) -> Self {
        let (registers, locals, locals_len, function, captured) = Self::activation(vm, frame);
        let environment_function = captured.then(|| program.function(function as usize));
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
            environment_function,
            raised: None,
            allow_inline_calls,
            pushed: None,
            instruction,
        }
    }

    /// The register file, local slots and function of the running activation `frame`, and whether it
    /// made its environment.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn activation(vm: *mut Vm, frame: usize) -> (*mut Value, *mut Value, usize, u32, bool) {
        // SAFETY: `vm` is the running VM, live for the row. The register and local pointers are the
        // running activation's, which stay allocated for the activation's run.
        unsafe {
            let running = &mut (&mut *vm).frames[frame];
            (
                running.registers.as_mut_ptr(),
                running.locals.as_mut_ptr(),
                running.locals.len(),
                running.function,
                running.captured,
            )
        }
    }

    /// Whether local `slot` is the frame's own: inside its locals, and not one its captured
    /// activation's environment keeps (`environment_function`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn holds_local(&self, slot: u16) -> bool {
        usize::from(slot) < self.locals_len
            && self
                .environment_function
                .is_none_or(|function| !function.local_slot_uses_environment(usize::from(slot)))
    }
}
