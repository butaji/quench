//! Wasm frame pushes: the activations of a Wasm function in the running dispatch loop, over a
//! caller's window or with its own registers.

use super::*;

impl Vm {
    /// Activate a Wasm function in the running dispatch loop. Wasm bodies
    /// observe only their locals and registers: no receiver, arguments
    /// object, dynamic binding or `with` scope belongs to the activation.
    /// A known call stays within its instance, and a Wasm frame is never
    /// captured nor enters a `with` scope, so the callee's environment is
    /// the caller's: the instance environment.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn push_wasm_frame(
        &mut self,
        p: &ResidualProgram,
        caller: usize,
        id: u32,
        arguments: crate::bytecode::RegisterWindow,
    ) -> Result<(FrameHandle<Live>, crate::stack::GuestCallGuard), JsError> {
        let caller = &self.frames[caller];
        let arguments_base = arguments.base.index();
        let arguments: *const [Value] =
            &caller.registers[arguments_base..arguments_base + usize::from(arguments.count)];
        let env = caller.env;
        // SAFETY: the caller's registers stay in place while the callee's frame is filled.
        self.push_wasm_frame_over(p, id, env, unsafe { &*arguments })
    }

    /// Pushes `frame` on the frame stack and mints the handle of the frame it pushed. The push is the only
    /// place a live handle is minted; every push returns its handle to the caller.
    pub fn push_frame(&mut self, frame: Box<Frame>) -> FrameHandle<Live> {
        self.frames.push(frame);
        FrameHandle::pushed(self.frames.len() - 1)
    }

    /// Activate Wasm function `id` of the active program `p` over instance environment
    /// `env`, passed the encoded `arguments`: the frame a Wasm call pushes
    /// (`push_wasm_frame`), or a JavaScript call of an exported function
    /// (`dispatch_fast::lane_wasm_export_frame`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn push_wasm_frame_over(
        &mut self,
        p: &ResidualProgram,
        id: u32,
        env: Value,
        arguments: &[Value],
    ) -> Result<(FrameHandle<Live>, crate::stack::GuestCallGuard), JsError> {
        // An in-loop activation grows the frame stack, not the native stack, so it counts
        // against the live guest-call budget.
        let function = &p.function(id as usize);
        let frame_storage_bytes = (usize::from(function.locals) + usize::from(function.registers))
            .saturating_mul(std::mem::size_of::<Value>());
        let call_guard = crate::stack::GuestCallGuard::enter_with_storage(frame_storage_bytes)
            .map_err(|crate::stack::StackExhausted| Self::wasm_call_stack_exhausted())?;
        let program = self.active.program;
        let with_base = self.with_stack.len();
        let mut frame = self.pooled_frame();
        bind_wasm_locals(&mut frame, function, arguments);
        frame.prepare_wasm_registers(function, arguments);
        frame.place(id, program, env, Value::UNDEFINED, with_base, self.enter_region());
        frame.context = CallOrigin::Internal;
        frame.fixed_this = false;
        Ok((self.push_frame(frame), call_guard))
    }

    /// Activate a Wasm function whose registers and locals already hold `registers` and `locals`:
    /// a lane activation becoming a frame. Its environment is the caller's.
    pub fn push_wasm_frame_with_registers(
        &mut self,
        p: &ResidualProgram,
        env: Value,
        id: u32,
        (registers, locals): (&[Value], &[Value]),
    ) -> (FrameHandle<Live>, crate::stack::GuestCallGuard) {
        let function = p.function(id as usize);
        debug_assert_eq!(usize::from(function.locals), locals.len());
        let frame_storage_bytes = (usize::from(function.registers) + locals.len())
            .saturating_mul(std::mem::size_of::<Value>());
        // Lane admission reserves these bytes before it stores the activation. Materializing
        // the lane transfers that reservation to the frame's weighted guest-call guard.
        let call_guard = crate::stack::GuestCallGuard::enter_with_storage(frame_storage_bytes)
            .expect("lane Wasm activation storage was admitted before materialization");
        let program = self.active.program;
        let with_base = self.with_stack.len();
        let mut frame = self.pooled_frame();
        frame.locals.clear();
        frame.registers.clear();
        frame.registers.extend_from_slice(registers);
        frame.locals.extend_from_slice(locals);
        frame.initialized_registers = frame.initialized_registers.max(registers.len());
        frame.place(id, program, env, Value::UNDEFINED, with_base, self.enter_region());
        frame.context = CallOrigin::Internal;
        frame.fixed_this = false;
        (self.push_frame(frame), call_guard)
    }
}
