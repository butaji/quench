//! Wasm calls the lane enters as activations: statically known calls and reference calls. They run
//! the one call step JavaScript calls run (`staged::wasm_invoke`); this file is the lane's state the
//! step's Wasm frame runs on (`LaneCall`) and the lane's own steps.
use super::lane_stack_growth::LaneStackFull;
use super::*;
use quench_runtime::staged::machine::{Machine, MachineStage};
use quench_runtime::staged::wasm_activation::{
    self as activation, CallTarget, EntryOffer, NativeCall, WasmActivation, WasmNativeEntry,
    offer_entry,
};
use quench_runtime::vm::JsError;
use quench_runtime::vm::program_store::HandoffTiers;

#[path = "wasm_calls/callee_frames.rs"]
mod callee_frames;
#[path = "wasm_calls/js_imports.rs"]
mod js_imports;
use callee_frames::{fill_callee_window, running_instance_address};
use js_imports::{js_import_entry, js_import_of};

/// Whether a tier claims the function `callee` resolves to (`prologue_claimed`): its view's calls
/// enter the tier prologue, which a lane activation would bypass. `false` where `callee` does not
/// resolve, which activates nothing.
fn callee_claimed_by_tier(vm: &mut Vm, cx: *mut super::LaneContext, callee: Value) -> bool {
    // SAFETY: the running lane's context; its code is the caller's program.
    let code = unsafe { &*(*cx).code };
    let target = match vm.cross_call_entry(callee) {
        // SAFETY: as `Vm::script_call_entry`; the entry is copied before anything resolves.
        Some(entry) => unsafe { *entry },
        None => match vm.resolve_script_call_target(code, callee) {
            Some(target) => target,
            None => return false,
        },
    };
    // SAFETY: the program store keeps a resolved target's view alive with its program.
    super::inlined_views::prologue_claimed(unsafe { &*target.view })
}

/// The known call's handler, for the shared handler table.
pub(crate) const fn known_call_handler() -> LaneRow {
    lane_row!(lane_call_known)
}

/// The reference call's handler, for Wasm views.
pub(crate) const fn reference_call_handler() -> LaneRow {
    lane_row!(lane_call_wasm_reference)
}

/// A Wasm call as the lane makes it: the context, the caller's registers and record, and its
/// memory view. The rules of `staged::wasm_activation` decide the call over these primitives.
struct LaneCall<'a> {
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &'a LaneInstruction,
    memory: MemoryView,
    /// The code the tiers offered for the callee (`WasmNativeEntry::offer`).
    offered: Option<std::rc::Rc<quench_runtime::vm::engine_types::CompiledProgram>>,
}

impl LaneCall<'_> {
    /// The callee's function index from the row of the indirect target the lane made just before
    /// this call (`IndirectSlot`), where this call is that target's next record and reads its
    /// register and reference unchanged, and the row names a function of the running instance (one
    /// instance record per environment and program, so its address decides). Otherwise `None`, and
    /// the reference is resolved from the heap. The slot is consumed either way.
    #[inline(always)]
    fn indirect_callee(&mut self) -> Option<u32> {
        // SAFETY: the context outlives the lane run.
        let slot = unsafe { (*self.cx).wasm_table.indirect };
        unsafe { (*self.cx).wasm_table.indirect.next = std::ptr::null() };
        if slot.next != self.ip
            || slot.register != Register::from_raw(self.i.b)
            || slot.reference != self.r.get(Register::from_raw(self.i.b)).to_bits()
        {
            return None;
        }
        let running = running_instance_address(self.cx);
        if running == 0 || slot.instance != running as u64 {
            return None;
        }
        u16::try_from(slot.entry).ok().map(u32::from)
    }

    /// Pushes the activation of the Wasm function `function`, whose window of `shape` starts at `window`
    /// on the lane stack; the caller's registers and record are kept for its return.
    #[inline]
    fn push_wasm_record(&self, vm: &mut Vm, function: u32, shape: ActivationShape, window: usize) {
        let frame_storage_bytes = shape.window_words().saturating_mul(std::mem::size_of::<Value>());
        // A call of this program's own functions (`lane_call_known`, `lane_call_wasm_reference`).
        let function_program = unsafe { (*self.cx).program };
        // SAFETY: capacity holds the activation; the window's start has not moved.
        unsafe {
            let stack = &mut vm.lane_stack;
            let at = stack.values.as_mut_ptr().wrapping_add(window);
            stack.push_activation(
                Activation::of_parts(
                    function,
                    self.ip,
                    (*self.cx).base,
                    self.r,
                    (*self.cx).program,
                    ActivationKind::Wasm {
                        memory: self.memory,
                        frame_storage_bytes,
                        program: function_program,
                        pc: 0,
                    },
                ),
                at,
            );
        }
    }
}

impl Machine for LaneCall<'_> {
    type Word = u64;

    quench_runtime::machine_operators! {}
}

quench_runtime::projection!(LaneCall<'_> => Concrete);

impl MachineStage for LaneCall<'_> {
    type Exit = JsError;

    quench_runtime::scalar_operators! {}

    fn trap_when(&mut self, flag: u64, trap: quench_runtime::WasmTrap) -> Result<(), JsError> {
        if flag == 0 {
            Ok(())
        } else {
            Err(JsError::wasm_trap_error(trap))
        }
    }
}

impl WasmNativeEntry for LaneCall<'_> {
    type Resume = Resumed;
    #[inline(always)]
    fn returns_to_register(&self) -> bool {
        self.i.returns_from_frame()
    }

    /// The lane makes no compile: one an entry makes due leaves for the general loop (`HandoffTiers`).
    #[inline(always)]
    fn offer(&mut self, function: u32) -> EntryOffer<()> {
        let (vm, program) = (unsafe { vm(self.cx) }, unsafe { (*self.cx).program });
        offer_entry(
            &mut HandoffTiers {
                store: &mut vm.programs,
                program,
            },
            function,
        )
        .keep(&mut self.offered)
    }

    #[inline(always)]
    fn enter_compiled(&mut self, function: u32) -> NativeCall {
        // SAFETY: the window is the caller's registers, read into raw words before native code
        // runs, so before guest code could make the activations frames.
        let args = unsafe { call_window_in_lane(self.r, self.i) };
        let (program, env) = (unsafe { (*self.cx).program }, instance_env_in_lane(self.cx));
        let offered = self
            .offered
            .take()
            .expect("a native entry runs the code its tiers offered");
        let called = in_place_in_lane(self.cx, self.ip, |vm, _| {
            vm.run_offered_values(offered, program, env, function, args)
                .transpose()
        });
        match called {
            None => NativeCall::Left,
            Some(None) => NativeCall::Declined,
            Some(Some(value)) => NativeCall::Ran(value.to_bits()),
        }
    }

    #[inline(always)]
    fn left(&mut self) -> Resumed {
        Resumed::Exit(exit(self.cx, LaneExit::At((self.ip) as usize)))
    }

    #[inline(always)]
    fn complete_call(&mut self, word: u64) -> Resumed {
        let vm = unsafe { vm(self.cx) };
        // The caller's view is of the run's resolved binding, which its return reads again: the
        // callee may have grown the memory.
        let (binding, resolved) = unsafe { (*self.cx).resolved };
        let memory = if self.memory.bytes == resolved.bytes {
            let fresh = memory_view(vm, binding);
            unsafe { (*self.cx).resolved = (binding, fresh) };
            fresh
        } else {
            MemoryView::NONE
        };
        // SAFETY: guest code the callee ran may have made the activations frames, whose
        // registers the context then names.
        let r = unsafe {
            (*self.cx).memory = memory;
            (*self.cx).registers
        };
        r.set(Register::from_raw(self.i.a), Value::from_bits(word));
        let view = Carried {
            memory,
            integers: quench_runtime::value::IntegerEncoding::TAG,
            acc: Slot::of(Value::UNDEFINED),
        };
        Resumed::At(r, following(self.ip), view)
    }
}

impl WasmActivation for LaneCall<'_> {
    type Shape = (ActivationShape, Ip);
    type Full = LaneStackFull;
    type Pushed = (FrameHandle<Live>, quench_runtime::stack::GuestCallGuard);

    #[inline(always)]
    fn caller_registers(&mut self) -> u64 {
        self.r.0.expose_provenance() as u64
    }

    #[inline(always)]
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

    #[inline(always)]
    fn inline_calls(&mut self) -> bool {
        unsafe { (*self.cx).inline_calls }
    }

    #[inline(always)]
    fn shape(&mut self, function: u32) -> Option<(ActivationShape, Ip)> {
        // SAFETY: the running lane's context; a Wasm call names a function of its program.
        let (program, vm) = unsafe { ((*self.cx).program, vm(self.cx)) };
        // The callee's view is derived on first use, as every lane call's is (`view_any_in_lane`).
        let lane_view = unsafe { &*vm.view_any_in_lane(program, function)? };
        Some((lane_view.activation?, lane_view.records()))
    }

    #[inline(always)]
    fn shape_registers(shape: Self::Shape) -> usize {
        shape.0.window_words()
    }

    #[inline(always)]
    fn activation_room(&mut self) -> bool {
        let vm = unsafe { vm(self.cx) };
        // A full record array grows in place; a limit the thread or a due collection sets stays.
        if vm.lane_stack.activation_count() >= vm.lane_stack.frame_capacity() {
            vm.lane_stack.make_room(self.cx, 0);
        }
        vm.lane_stack.activation_count() < vm.lane_stack.activation_limit.get()
    }

    #[inline(always)]
    fn frame_room(&mut self) -> bool {
        let vm = unsafe { vm(self.cx) };
        vm.frames.len() + vm.lane_stack.activation_count()
            < super::dispatch_frame::WASM_ACTIVATION_LIMIT
    }

    #[inline(always)]
    fn storage_room(&mut self, registers: usize) -> bool {
        // Depth and room are per call: each activation the lane pushes or pops moves them, so
        // they are not facts a link proves once.
        let vm = unsafe { vm(self.cx) };
        registers.saturating_mul(std::mem::size_of::<Value>())
            <= quench_runtime::stack::GuestCallGuard::remaining_storage_bytes()
                .saturating_sub(vm.lane_stack.wasm_storage_bytes)
    }

    #[inline(always)]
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

    #[inline(always)]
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

    #[inline(always)]
    fn frame_window_room(&mut self) -> usize {
        // SAFETY: the context's code outlives the lane run.
        let code = unsafe { &*(*self.cx).code };
        let count = usize::from(code.function(usize::from(self.i.b)).registers);
        fill_room::<ACTIVATION_FILL_BLOCK>(count)
    }

    #[inline(always)]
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

    #[inline(always)]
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
    #[inline(always)]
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

    #[inline(always)]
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

/// The call of a known function of the program, or `None` where the lane leaves.
fn call_known_step(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction, view: Carried) -> Option<Resumed> {
    let mut call = LaneCall { cx, r, ip, i, memory: view.memory, offered: None };
    quench_runtime::staged::wasm_invoke::step_call_known_of(&mut read_stage(cx), &mut call, i.b, (ImmediateLayout::call_window_base(i.imm()), ImmediateLayout::argument_count(i.imm())), Register::from_raw(i.a))
}

/// The reference call of a function of the running program, or `None` where the lane leaves.
fn call_reference_step(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction, view: Carried) -> Option<Resumed> {
    let mut call = LaneCall { cx, r, ip, i, memory: view.memory, offered: None };
    quench_runtime::staged::wasm_invoke::step_call_reference_of(&mut read_stage(cx), &mut call, (ImmediateLayout::call_window_base(i.imm()), ImmediateLayout::argument_count(i.imm())), Register::from_raw(i.a))
}

miss_projection! { @lane
    /// A Wasm call to a function of the same program, through the one call step.
    fn lane_call_known<>(cx, r, ip, i, view)
        chain [ let Some(resumed) = call_known_step(cx, r, ip, i, view), else exit; resume resumed ]
}

miss_projection! { @lane
    /// A Wasm reference call (`call_ref`, or `call_indirect` past its target check) of a
    /// function of the running program and instance, entered as `lane_call_known` enters its
    /// callee. Validation proved the callee's type. Any other callee leaves for the general loop.
    fn lane_call_wasm_reference<>(cx, r, ip, i, view)
        chain [ let Some(resumed) = call_reference_step(cx, r, ip, i, view), else exit; resume resumed ]
}
