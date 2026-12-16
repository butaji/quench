//! JavaScript calls of exported Wasm functions in the lane: the lane's primitives of
//! `wasm_activation::WasmExportCall`, whose rules order them.
use super::*;
use quench_runtime::staged::Concrete;
use quench_runtime::staged::call::room_fits;
use quench_runtime::vm::call_arguments::INLINE_ARGUMENTS;

/// An admitted export carries the activation choice from the same view that
/// proved its prologue can be skipped. Both call paths use the encoded arguments.
pub(super) struct LaneExport {
    code: Rc<ResidualProgram>,
    program: ProgramId,
    function: u32,
    instance: Value,
    encoded: smallvec::SmallVec<[Value; INLINE_ARGUMENTS]>,
    result: Option<quench_runtime::WasmType>,
    activation: Option<(ActivationShape, Ip)>,
}

/// The lane's primitives of a JavaScript call of an exported Wasm function and of its frame's
/// return (`wasm_activation::WasmExportCall`); `ip` and `i` are the call's record.
pub(super) struct LaneExportCall {
    pub(super) cx: *mut LaneContext,
    pub(super) r: Registers,
    pub(super) ip: Ip,
    pub(super) i: *const LaneInstruction,
}

impl quench_runtime::staged::wasm_activation::WasmExportCall for LaneExportCall {
    type Resume = Resumed;
    type Export = LaneExport;
    type Pending = CallRecord;
    type Value = Value;
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn admits(&mut self) -> bool {
        // SAFETY: a call's primitives run with its record.
        let (cx, i) = (self.cx, unsafe { &*self.i });
        let returns = i.returns_from_frame();
        (unsafe { hosts_script_calls_in_lane(cx) }) && (!returns || returning_call_admitted(cx))
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn export(&mut self) -> Option<LaneExport> {
        // SAFETY: a call's primitives run with its record.
        let (cx, r, i) = (self.cx, self.r, unsafe { &*self.i });
        let vm = unsafe { vm(cx) };
        // SAFETY: the call's window is registers of the running function, read before any
        // activation becomes a frame.
        let args = unsafe { call_window_in_lane(r, i) };
        let (program, function, instance, encoded, result) =
            vm.wasm_export_frame_call(r.get(Register::from_raw(i.b)), args)?;
        let callee_code = vm.programs.get(program)?;
        if !vm.admits_in_lane(program, &callee_code)
            || !vm.call_may_derive_in_lane(program, function)
        {
            return None;
        }
        // A tier's prologue is entered by the calls of its view; the lane's activation skips it.
        let view = export_view(vm, program, function)?;
        if super::inlined_views::prologue_claimed(view) {
            return None;
        }
        Some(LaneExport {
            code: callee_code,
            program,
            function,
            instance,
            encoded,
            result,
            activation: view.activation.map(|shape| (shape, view.records())),
        })
    }
    /// The call as a frameless Wasm activation of the export (`ActivationKind::WasmEntry`) over its
    /// instance environment, pushed as a Wasm call's activation is (`wasm_invoke::step_call_known_of`)
    /// beside the caller's activations, which stay activations. The lane grows in place for the
    /// window. The run goes on as a Wasm run (`LaneContext::inline_calls`) until the activation returns.
    /// `None` where the callee has no activation shape, a tier prologue takes the call, or the guest stack
    /// or the Wasm activation limit refuses it: the export's frame is pushed instead (`export_frame`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn export_activation(&mut self, export: &LaneExport) -> Option<Resumed> {
        let (cx, ip) = (self.cx, self.ip);
        let (shape, base) = export.activation?;
        let vm = unsafe { vm(cx) };
        let count = shape.window_words();
        let frame_storage_bytes = count.saturating_mul(std::mem::size_of::<Value>());
        if !export_storage_admitted(vm, frame_storage_bytes) {
            return None;
        }
        enter_export_activation(
            cx,
            ip,
            export,
            shape,
            base,
            count,
            frame_storage_bytes,
        )
    }
    #[inline(never)]
    fn export_frame(&mut self, export: LaneExport) -> Resumed {
        // SAFETY: a call's primitives run with its record.
        let (cx, ip, i) = (self.cx, self.ip, unsafe { &*self.i });
        let vm = unsafe { vm(cx) };
        let LaneExport {
            code: callee_code, program, function, instance, ref encoded, result, ..
        } = export;
        let (caller, call_pc) = note_export_call_site(vm, cx, ip);
        // The callee runs in its own program, which its frame belongs to and the loop's executing
        // one sets aside as a frame call into another program does (`push_frame_call_in_lane`).
        let caller_program = unsafe { (*cx).program };
        enter_program_in_lane(cx, program);
        let (callee, call_guard) = match vm.push_wasm_frame_over(&callee_code, function, instance, encoded) {
            Ok(pushed) => pushed,
            Err(error) => return trap_export_frame(vm, cx, ip, caller_program, error),
        };
        let saved = enter_export_program(cx, program, callee_code);
        let record = export_call_record(i, caller, call_pc, result, call_guard, saved);
        // SAFETY: the general loop's pending calls outlive the lane run.
        unsafe { &mut *(*cx).pending }.push(PendingGeneralCall { callee, record });
        // The pushed frame's guard narrows the activations the thread admits.
        vm.lane_stack.refresh_activation_limit();
        enter_frame_in_lane(cx, caller + 1, 0)
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn retire_frame(&mut self) -> CallRecord {
        let (cx, vm) = (self.cx, unsafe { vm(self.cx) });
        // SAFETY: the general loop's pending calls outlive the lane run.
        let (callee, mut call) = unsafe { &mut *(*cx).pending }
            .pop()
            .expect("the export's frame has its pending call")
            .split();
        vm.retire_wasm_frame(callee);
        let saved = call
            .caller_program
            .take()
            .expect("an export's frame runs its own program");
        // SAFETY: the general loop's executing program outlives the lane run.
        let executing = unsafe { &mut *(*cx).executing };
        (executing.id, executing.retained) = (saved.id, saved.retained);
        enter_program_in_lane(cx, saved.id);
        unsafe {
            (*cx).inline_calls = false;
            set_hosts_script_calls_in_lane(cx, true)
        };
        drop(call.call_guard.take());
        vm.active.registers = vm.frames[call.caller].registers.as_mut_ptr();
        call
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn export_value(&mut self, call: &CallRecord, value: Value) -> Value {
        let CallCompletion::WasmExport(result) = call.completion else {
            unreachable!("the caller tested the completion")
        };
        unsafe { vm(self.cx) }.wasm_export_result(value, result)
    }
    #[inline]
    fn caller_returns(call: &CallRecord) -> bool {
        call.returns
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn complete_caller(&mut self, call: CallRecord, value: Value) -> Resumed {
        // The caller completes too, at its call record, as a returning frame call's does
        // (`return_script_frame_in_lane`).
        let (_, call_ip, _) = frame_state_in_lane(self.cx, call.caller, call.call_pc as usize);
        Resumed::Exit(return_script_frame_in_lane(self.cx, call_ip, value))
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn resume_caller(&mut self, call: CallRecord, value: Value) -> Resumed {
        unsafe { vm(self.cx) }.write(call.caller, call.destination, value);
        enter_script_frame_in_lane(self.cx, call.caller)
    }
}

/// The lane view of `function` of `program`, derived on first use (`Vm::view_any_in_lane`).
#[inline]
fn export_view(
    vm: &Vm,
    program: ProgramId,
    function: u32,
) -> Option<&quench_runtime::vm::engine_types::LaneView> {
    // SAFETY: views live as long as their program entry.
    vm.view_any_in_lane(program, function).map(|view| unsafe { &*view })
}

/// Whether the guest stack and the Wasm activation limit admit an export's activation of
/// `frame_storage_bytes` of the guest stack, which no growth of the lane stack changes.
#[inline]
fn export_storage_admitted(vm: &Vm, frame_storage_bytes: usize) -> bool {
    let stack = &vm.lane_stack;
    frame_storage_bytes
        <= quench_runtime::stack::GuestCallGuard::remaining_storage_bytes()
            .saturating_sub(stack.wasm_storage_bytes)
        && vm.frames.len() + stack.activation_count()
            < quench_runtime::vm::dispatch_frame::WASM_ACTIVATION_LIMIT
}

/// Whether the lane admits an export's activation of `count` registers now: an activation, and the
/// window's room (`make_room` grew for it, unless a collection is due).
#[inline]
fn export_activation_admitted(vm: &Vm, count: usize) -> bool {
    let stack = &vm.lane_stack;
    room_fits(
        &mut Concrete::new(),
        stack.entry_room(0, 1, 0),
    ) && stack.values.room() >= fill_room::<ACTIVATION_FILL_BLOCK>(count)
}

/// Writes the callee's registers over `window` of the lane's values: its fill and the encoded
/// arguments it passes as parameters, then its context words, and the caller's receiver,
/// environment and capture (`ActivationState::of`). Returns the callee's registers.
fn export_registers(
    vm: &mut Vm,
    shape: ActivationShape,
    encoded: &[Value],
    r: Registers,
    window: usize,
) -> Registers {
    let stack: &mut LaneStack = &mut vm.lane_stack;
    let count = shape.window_words();
    let passed = encoded.len().min(usize::from(shape.params));
    // SAFETY: capacity holds the window; each slot is written before the length covers it,
    // and no activation's window moves.
    unsafe {
        let registers = stack.values.as_mut_ptr().add(window);
        fill_window(registers, usize::from(shape.fill), shape.initial);
        fill_window(
            registers.add(usize::from(shape.registers)),
            usize::from(shape.locals),
            Value::UNDEFINED,
        );
        for (offset, &value) in encoded[..passed].iter().enumerate() {
            registers
                .add(usize::from(shape.parameters) + offset)
                .write(value);
        }
        stack.values.set_len(window + count + lane_values::CONTEXT);
        Registers(registers).set_this(r.this());
        Registers(registers).set_env(r.env());
        Registers(registers).set_capture(r.capture());
        Registers(registers)
    }
}

/// Pushes the export's activation `kind` for `function` over `window`, called from the caller's
/// registers `r` at the call record `ip`.
fn push_export_activation(
    vm: &mut Vm,
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    function: u32,
    window: usize,
    kind: ActivationKind,
) {
    let (caller_program, caller_base) = unsafe { ((*cx).program, (*cx).base) };
    // SAFETY: capacity holds the activation.
    unsafe {
        let at = vm.lane_stack.values.as_mut_ptr().wrapping_add(window);
        vm.lane_stack.push_activation(
            Activation::of_parts(function, ip, caller_base, r, caller_program, kind),
            at,
        );
    }
}

/// Enters the export's activation on the lane context `cx`: the program runs in its registers
/// from `base`, with a fresh memory register, which holds no memory until the function's
/// instance binding loads it, and the Wasm run (`LaneContext::inline_calls`).
fn enter_export_run(
    cx: *mut LaneContext,
    program: ProgramId,
    instance: Value,
    registers: Registers,
    base: Ip,
) -> Resumed {
    enter_program_in_lane(cx, program);
    unsafe {
        (*cx).registers = registers;
        (*cx).base = base;
        (*cx).memory = MemoryView::NONE;
        (*cx).instance = instance;
        (*cx).inline_calls = true;
        set_hosts_script_calls_in_lane(cx, false);
    }
    let view = Carried {
        memory: MemoryView::NONE,
        integers: quench_runtime::value::IntegerEncoding::TAG,
        acc: Slot::of(Value::UNDEFINED),
    };
    Resumed::At(registers, base, view)
}

/// Records the call's site in the caller's frame, so the export's return resumes the caller after
/// the call record (`pc_is_resume`), once the lane's activations are materialized. Returns the
/// caller's frame and the call record's PC.
fn note_export_call_site(vm: &mut Vm, cx: *mut LaneContext, ip: Ip) -> (usize, usize) {
    // SAFETY: the lane context is live while its run materializes.
    unsafe { vm.materialize_lane_activations(cx) };
    let caller = unsafe { (*cx).frame() };
    // SAFETY: the call record lies in the running view.
    let call_pc = unsafe { record_pc(cx, ip) };
    resume_at_call_site(&mut vm.frames[caller], call_pc);
    (caller, call_pc)
}

/// Makes `program` the executing program of the lane run, with `code` retained by it. The run goes
/// on as a Wasm run (`LaneContext::inline_calls`) until the frame returns, which completes on the
/// general path, as it completes any call into another program (`return_frame_in_lane`); the
/// caller's lane run starts afresh there. Returns the program the general loop sets aside.
fn enter_export_program(
    cx: *mut LaneContext,
    program: ProgramId,
    code: Rc<ResidualProgram>,
) -> quench_runtime::vm::dispatch_frame::SavedProgram {
    // SAFETY: the general loop's executing program outlives the lane run.
    let executing = unsafe { &mut *(*cx).executing };
    let saved = quench_runtime::vm::dispatch_frame::SavedProgram {
        id: executing.id,
        retained: executing.retained.replace(code),
    };
    executing.id = program;
    unsafe {
        (*cx).inline_calls = true;
        set_hosts_script_calls_in_lane(cx, false);
    }
    saved
}

/// Traps an export whose frame the exhausted guest stack refused: the trap reaches the caller as a
/// `RuntimeError`, and the lane leaves at the call record.
#[cold]
#[inline(never)]
fn trap_export_frame(
    vm: &mut Vm,
    cx: *mut LaneContext,
    ip: Ip,
    caller_program: ProgramId,
    error: JsError,
) -> Resumed {
    enter_program_in_lane(cx, caller_program);
    // SAFETY: the context's program, the caller's again, outlives the lane run.
    let error = vm.trap_raised_in_javascript(unsafe { &*(*cx).code }, error);
    vm.lane.completion.raise(error);
    Resumed::Exit(exit(cx, LaneExit::At((ip) as usize)))
}

/// The export's activation once the guest stack admits its storage: the lane stack grows to hold
/// its window, then the activation is pushed and the lane enters it. `None` where the grown stack
/// refuses the activation, which the caller's frame call then takes.
#[cold]
#[inline(never)]
fn enter_export_activation(
    cx: *mut LaneContext,
    ip: Ip,
    export: &LaneExport,
    shape: ActivationShape,
    base: Ip,
    count: usize,
    frame_storage_bytes: usize,
) -> Option<Resumed> {
    let vm = unsafe { vm(cx) };
    vm.lane_stack
        .make_room(cx, fill_room::<ACTIVATION_FILL_BLOCK>(count));
    // The room grew in place: the caller's registers moved with the values, so they are read now.
    let r = unsafe { (*cx).registers };
    if !export_activation_admitted(vm, count) {
        return None;
    }
    let window = vm.lane_stack.values.len();
    let callee_registers = export_registers(vm, shape, &export.encoded, r, window);
    let kind = ActivationKind::WasmEntry {
        instance: export.instance,
        result: export.result,
        frame_storage_bytes,
        program: export.program,
        pc: 0,
    };
    push_export_activation(vm, cx, r, ip, export.function, window, kind);
    Some(enter_export_run(
        cx,
        export.program,
        export.instance,
        callee_registers,
        base,
    ))
}

/// The call record of an export's frame, pushed from the call instruction `i` of the caller's frame
/// `caller` at `call_pc`, which the export's return completes with `result`.
fn export_call_record(
    i: &LaneInstruction,
    caller: usize,
    call_pc: usize,
    result: Option<quench_runtime::WasmType>,
    call_guard: quench_runtime::stack::GuestCallGuard,
    saved: quench_runtime::vm::dispatch_frame::SavedProgram,
) -> CallRecord {
    CallRecord {
        caller,
        caller_cursor: None,
        call_pc: call_pc as u32,
        destination: quench_runtime::bytecode::Register::from_raw(
            i.a & quench_runtime::bytecode::REGISTER_MASK,
        ),
        completion: CallCompletion::WasmExport(result),
        returns: i.returns_from_frame(),
        call_guard: Some(call_guard),
        caller_program: Some(saved),
    }
}
