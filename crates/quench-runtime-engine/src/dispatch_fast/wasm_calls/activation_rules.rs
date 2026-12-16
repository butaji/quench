//! The Wasm activation rules over the lane's state: how `LaneCall` offers, enters, pushes and runs a
//! Wasm callee's frame, as `staged::wasm_activation` decides them.
use super::*;

impl WasmActivation for LaneCall<'_> {
    type Shape = (ActivationShape, Ip);
    type Full = LaneStackFull;
    type Pushed = (FrameHandle<Live>, quench_runtime::stack::GuestCallGuard);

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn caller_registers(&mut self) -> u64 {
        self.r.0.expose_provenance() as u64
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn reference(&mut self) -> CallTarget {
        if let Some(function) = self.indirect_callee() {
            return CallTarget::Function(function);
        }
        let vm = unsafe { vm(self.cx) };
        let running = (
            unsafe { (*self.cx).program },
            Some(instance_env_in_lane(self.cx)),
        );
        match vm.function_record(self.r.get(Register::from_raw(self.i.b))) {
            Some(record) => match record.kind() {
                FunctionKind::User(program, function)
                    if (program, Some(record.env)) == running =>
                {
                    u16::try_from(function).map_or(CallTarget::Other, |function| {
                        CallTarget::Function(u32::from(function))
                    })
                }
                FunctionKind::Native(Native::WasmHost) => CallTarget::Import,
                _ => CallTarget::Other,
            },
            _ => CallTarget::Other,
        }
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn inline_calls(&mut self) -> bool {
        unsafe { (*self.cx).inline_calls }
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn shape(&mut self, function: u32) -> Option<(ActivationShape, Ip)> {
        // SAFETY: the running lane's context; a Wasm call names a function of its program.
        let (program, vm) = unsafe { ((*self.cx).program, vm(self.cx)) };
        // The callee's view is derived on first use, as every lane call's is (`view_any_in_lane`).
        let lane_view = unsafe { &*vm.view_any_in_lane(program, function)? };
        Some((lane_view.activation?, lane_view.records()))
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn shape_registers(shape: Self::Shape) -> usize {
        shape.0.window_words()
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn activation_room(&mut self) -> bool {
        let vm = unsafe { vm(self.cx) };
        // A full record array grows in place; a limit the thread or a due collection sets stays.
        if vm.lane_stack.activation_count() >= vm.lane_stack.frame_capacity() {
            vm.lane_stack.make_room(self.cx, 0);
        }
        vm.lane_stack.activation_count() < vm.lane_stack.activation_limit.get()
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn frame_room(&mut self) -> bool {
        let vm = unsafe { vm(self.cx) };
        vm.frames.len() + vm.lane_stack.activation_count()
            < super::dispatch_frame::WASM_ACTIVATION_LIMIT
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn storage_room(&mut self, registers: usize) -> bool {
        // Depth and room are per call: each activation the lane pushes or pops moves them, so
        // they are not facts a link proves once.
        let vm = unsafe { vm(self.cx) };
        registers.saturating_mul(std::mem::size_of::<Value>())
            <= quench_runtime::stack::GuestCallGuard::remaining_storage_bytes()
                .saturating_sub(vm.lane_stack.wasm_storage_bytes)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn values_room(&mut self, registers: usize) -> bool {
        let room = fill_room::<ACTIVATION_FILL_BLOCK>(registers);
        let vm = unsafe { vm(self.cx) };
        if vm.lane_stack.values.room() < room {
            vm.lane_stack.make_room(self.cx, room);
            // The values moved in place, and the call's caller registers with them.
            self.r = unsafe { (*self.cx).registers };
        }
        vm.lane_stack.values.room() >= room
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn push_activation(&mut self, function: u32, shape: Self::Shape) -> Resumed {
        let (shape, base) = shape;
        let vm = unsafe { vm(self.cx) };
        let window = vm.lane_stack.values.len();
        let callee = fill_callee_window(vm, self.r, self.i, shape);
        self.push_wasm_record(vm, function, shape, window);
        // A fresh activation's memory register holds no memory until the function's instance
        // binding loads it.
        unsafe {
            (*self.cx).registers = callee;
            (*self.cx).base = base;
            (*self.cx).memory = MemoryView::NONE;
        }
        let view = Carried {
            memory: MemoryView::NONE,
            integers: quench_runtime::value::IntegerEncoding::TAG,
            acc: Slot::of(Value::UNDEFINED),
        };
        Resumed::At(callee, base, view)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn frame_window_room(&mut self) -> usize {
        // SAFETY: the context's code outlives the lane run.
        let code = unsafe { &*(*self.cx).code };
        let count = usize::from(code.function(usize::from(self.i.b)).registers);
        fill_room::<ACTIVATION_FILL_BLOCK>(count)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn stack_full(&mut self, room: usize) -> LaneStackFull {
        let vm = unsafe { vm(self.cx) };
        vm.lane_stack.full(room)
    }

    fn materialize_activations(&mut self) {
        let vm = unsafe { vm(self.cx) };
        // SAFETY: the lane context is live while its run materializes.
        unsafe { vm.materialize_lane_activations(self.cx) };
    }

    fn grow_stack(&mut self, full: LaneStackFull, room: usize) {
        let vm = unsafe { vm(self.cx) };
        vm.lane_stack.grow(self.cx, full, room);
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn caller_frame(&mut self) -> usize {
        unsafe { (*self.cx).frame() }
    }

    fn push_callee_frame(&mut self, caller: usize) -> Option<Self::Pushed> {
        let vm = unsafe { vm(self.cx) };
        let code = unsafe { &*(*self.cx).code };
        let window = quench_runtime::bytecode::RegisterWindow {
            base: ImmediateLayout::call_window_base(self.i.imm()),
            count: ImmediateLayout::argument_count(self.i.imm()),
        };
        vm.push_wasm_frame(code, caller, u32::from(self.i.b), window)
            .ok()
    }

    fn push_pending_call(&mut self, caller: usize, (callee, guard): Self::Pushed) {
        // SAFETY: `ip` is a record of the active view.
        let call_pc = unsafe { record_pc(self.cx, self.ip) };
        let vm = unsafe { vm(self.cx) };
        resume_at_call_site(&mut vm.frames[caller], call_pc);
        unsafe { &mut *(*self.cx).pending }.push(PendingGeneralCall {
            callee,
            record: CallRecord {
                caller,
                caller_cursor: None,
                call_pc: call_pc as u32,
                destination: Register::from_raw(self.i.a),
                completion: CallCompletion::Value,
                returns: false,
                call_guard: Some(guard),
                caller_program: None,
            },
        });
    }

    fn refresh_activation_limit(&mut self) {
        let vm = unsafe { vm(self.cx) };
        vm.lane_stack.refresh_activation_limit();
    }

    fn enter_frame(&mut self, frame: usize) -> Resumed {
        enter_frame_in_lane(self.cx, frame, 0)
    }

    /// A Wasm reference call of a JavaScript-backed import whose callee the lane activates as a
    /// JavaScript call of another program would: the scalar arguments
    /// in their JavaScript form (ToJSValue, which allocates nothing for i32, f32 and f64), an
    /// `undefined` receiver, and a return that gives the Wasm caller the result's Wasm form
    /// (`Completion::ToWasm`). The import's wrapper is of the running realm and its native
    /// boundary is never observed: the callee runs as the wrapper's call of it would. `None`,
    /// which changes nothing, for any other import, callee or call.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn activate_import(&mut self) -> Option<Resumed> {
        let (cx, r, ip, memory) = (self.cx, self.r, self.ip, self.memory);
        // SAFETY: called only from the call handler of the record at `ip`, while the lane runs.
        let i = unsafe { &*ip };
        let vm = unsafe { vm(cx) };
        if i.returns_from_frame() {
            return None;
        }
        let plan = js_import_of(vm, r.get(Register::from_raw(i.b)))?;
        if plan.realm != vm.realm.globals || callee_claimed_by_tier(vm, cx, plan.callee) {
            return None;
        }
        // SAFETY: the window is the caller's registers.
        let window = unsafe { call_window_in_lane(r, i) };
        if window.len() != usize::from(plan.argc) {
            return None;
        }
        js_import_entry(cx, r, ip, memory, plan, window)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn import_native(&mut self) -> NativeCall {
        let vm = unsafe { vm(self.cx) };
        let callee = self.r.get(Register::from_raw(self.i.b));
        let Some((target, capture, signature)) = vm.host_import_js_target(callee) else {
            return NativeCall::Declined;
        };
        // SAFETY: the window is the caller's registers, copied before guest code runs.
        let args: smallvec::SmallVec<[Value; 8]> = unsafe { call_window_in_lane(self.r, self.i) }
            .iter()
            .copied()
            .collect();
        if args.len() != signature.params.len() {
            return NativeCall::Declined;
        }
        let program = unsafe { (*self.cx).program };
        let called = in_place_in_lane(self.cx, self.ip, |vm, code| {
            vm.call_compiled_js_wasm_import(
                program,
                code,
                callee,
                target,
                capture,
                &signature,
                Value::UNDEFINED,
                &args,
                Value::UNDEFINED,
                std::ptr::null_mut(),
            )
        });
        match called {
            None => NativeCall::Left,
            Some(value) => NativeCall::Ran(value.to_bits()),
        }
    }
}
