//! dispatch_fast: keeping activations.
#![allow(unused_imports)]
use quench_runtime::staged::Arenas;
use super::*;
use quench_runtime::staged::Concrete;
use quench_runtime::staged::call_activation::{
    ActivationCall, EntersCall, concrete_admits_activation, step_activation_of,
};
use quench_runtime::staged::call_keeping::KeepingFill;

/// `activate_in_lane` for a target that keeps its passed values, or for values a forwarding
/// activation or frame kept: the staged activation (`step_activation_of`) of `LaneKeepingCall`.
/// Out of line, so the common activation keeps its code. Without `MAY_CROSS` its callers route the
/// running program's targets, as every path but a plain call's makes them (`script_target_in_lane`),
/// so it takes that fact as proven.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn activate_keeping_in_lane<const MAY_CROSS: bool>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    arguments: ActivationArguments,
    this: Value,
    constructs: bool,
    forwarder: Option<SkippedForwarder>,
) -> Result<(Registers, Ip), Ip> {
    let call = &mut LaneKeepingCall::new::<MAY_CROSS>(
        cx,
        (r, ip),
        target,
        arguments,
        (this, constructs),
        forwarder,
    );
    step_activation_of(&mut read_stage(cx), call, ())
}

/// `activate_keeping_in_lane` for the parent constructor a `super(...)` of a lane activation runs (a target of
/// the running program, `construct_target_in_lane`): its construction completes as `Completion::SuperConstructs`,
/// whose return binds the caller's `this` (`derived_frames::super_constructed_in_lane`).
pub(super) fn activate_super_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    arguments: ActivationArguments,
    this: Value,
) -> Result<(Registers, Ip), Ip> {
    let call = &mut LaneKeepingCall::new::<false>(cx, (r, ip), target, arguments, (this, true), None)
        .completes_as(Completion::SuperConstructs);
    step_activation_of(&mut read_stage(cx), call, ())
}

/// `activate_keeping_in_lane` for the instance initializer a `super(...)` binding `this` runs
/// (`derived_frames::run_initializer_in_lane`): no arguments, its receiver `this`, completing as
/// `Completion::InitializesThis`, whose return resumes after the `InitializeThis` record `ip`.
pub(super) fn activate_initializer_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    this: Value,
) -> Result<(Registers, Ip), Ip> {
    let call = &mut LaneKeepingCall::new::<false>(
        cx,
        (r, ip),
        target,
        ActivationArguments::Window(Register::from_raw(0)),
        (this, false),
        None,
    )
    .completes_as(Completion::InitializesThis);
    step_activation_of(&mut read_stage(cx), call, ())
}

/// A keeping activation of the lane (`staged::call_activation::ActivationCall`): `target`'s call at `ip`
/// from registers `r`, passed `arguments`, its window shaped by `plan` (`KeepingFill`), its rest array
/// made at binding.
pub(super) struct LaneKeepingCall<'a> {
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &'a ScriptCallTarget,
    arguments: ActivationArguments,
    this: Value,
    constructs: bool,
    cross: bool,
    forwarder: Option<SkippedForwarder>,
    plan: KeepingPlan,
    rest: Option<Value>,
    /// The completion a `new` gives its activation instead of `Completion::Constructs`, when it is not the
    /// construction's own (`completes_as`).
    completion: Option<Completion>,
}

impl<'a> LaneKeepingCall<'a> {
    pub(super) fn new<const MAY_CROSS: bool>(
        cx: *mut LaneContext,
        (r, ip): (Registers, Ip),
        target: &'a ScriptCallTarget,
        arguments: ActivationArguments,
        (this, constructs): (Value, bool),
        forwarder: Option<SkippedForwarder>,
    ) -> Self {
        // A plain call passed more values than its parameters activates another program's callee
        // here too (`activate_in_lane`).
        let cross = crosses_in_lane::<MAY_CROSS>(cx, target);
        debug_assert!(!(cross && forwarder.is_some()));
        // SAFETY: `ip` is a record of the running view.
        let plan = KeepingPlan::of(
            target,
            passed_count(arguments, unsafe { &*ip }),
            forwarder.is_some(),
        );
        Self {
            cx,
            r,
            ip,
            target,
            arguments,
            this,
            constructs,
            cross,
            forwarder,
            plan,
            rest: None,
            completion: None,
        }
    }

    /// The activation completes as `completion` (its own `new` or call, otherwise).
    fn completes_as(mut self, completion: Completion) -> Self {
        self.completion = Some(completion);
        self
    }

    /// Pushes the activation, its window at `callee_registers`, with the forwarder's payload it carries.
    fn push(&mut self, vm: &mut Vm, callee_registers: Registers) {
        let completion = self.completion.unwrap_or_else(|| {
            keeping_completion(self.forwarder.is_some(), self.constructs, self.cross)
        });
        let activation = keeping_activation(
            self.cx,
            self.target,
            self.ip,
            self.r,
            &self.plan,
            completion,
        );
        push_keeping_activation(
            &mut vm.lane_stack,
            activation,
            callee_registers,
            self.forwarder.take(),
        );
    }
}

impl LaneActivation for LaneKeepingCall<'_> {
    fn cx(&self) -> *mut LaneContext {
        self.cx
    }

    fn call_ip(&self) -> Ip {
        self.ip
    }

    fn room_words(&self, _argc: u16) -> usize {
        fill_room::<ACTIVATION_FILL_BLOCK>(self.plan.window_size)
    }
}

impl ActivationCall<Concrete<Arenas>> for LaneKeepingCall<'_> {
    type Entry = Self;
    type Declined = Ip;

    fn bind(&mut self) -> Result<(u16, ()), Result<(Registers, Ip), Ip>> {
        let vm = unsafe { vm(self.cx) };
        self.rest = keeping_rest_array(vm, self.r, self.arguments, self.target, &self.plan);
        // A call that returns its callee's completion completes its caller too, which only an
        // activation's return does in the lane (`plain_activation_refused`).
        match u16::try_from(self.plan.argc) {
            Ok(argc) if !plain_activation_refused(self.cx, self.ip) => Ok((argc, ())),
            _ => Err(Err(exit(self.cx, LaneExit::At((self.ip) as usize)))),
        }
    }

    fn room(&mut self, _stage: &mut Concrete<Arenas>, argc: u16) -> [(u64, u64); 2] {
        self.room_in_lane(argc)
    }

    fn no_room(&mut self, argc: u16) -> Ip {
        self.no_room_in_lane(argc)
    }

    fn entry(&mut self) -> &mut Self {
        self
    }
}

impl EntersCall<Concrete<Arenas>> for LaneKeepingCall<'_> {
    type Out = (Registers, Ip);
    type Bound = ();
    type Window = KeepingFill<u64>;

    #[inline(always)]
    fn window(&mut self, _stage: &mut Concrete<Arenas>, argc: u16) -> (u64, KeepingFill<u64>) {
        let registers = unsafe { vm(self.cx) }
            .lane_stack
            .values
            .top()
            .expose_provenance() as u64;
        // SAFETY: the passed values lie in the caller's window or where they were kept, below the
        // new window or in a frame, outside it.
        let passed = match self.arguments {
            ActivationArguments::Window(base) => unsafe {
                self.r.0.add(base.index()).cast_const()
            },
            ActivationArguments::Kept(values, _) => values,
        };
        let rest = self.rest.unwrap_or(Value::UNDEFINED).to_bits();
        (
            registers,
            KeepingFill {
                arguments: passed.expose_provenance() as u64,
                argc,
                shape: self.plan.shape,
                rest,
            },
        )
    }

    #[inline(always)]
    fn entered(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        registers: u64,
        _bound: (u16, ()),
    ) -> (Registers, Ip) {
        let vm = unsafe { vm(self.cx) };
        let registers = std::ptr::with_exposed_provenance_mut::<Value>(registers as usize);
        // SAFETY: capacity holds the admitted window; no activation's window moves.
        unsafe {
            vm.lane_stack
                .values
                .set_top(registers.add(self.plan.window_size + lane_values::CONTEXT))
        };
        let callee_registers = Registers(registers);
        self.push(vm, callee_registers);
        let start = enter_keeping_callee(
            vm,
            self.cx,
            self.target,
            self.this,
            callee_registers,
            self.constructs,
            self.cross,
        );
        (callee_registers, start)
    }
}

/// The count of values a call passes: its instruction's argument count for a window, or the kept count.
fn passed_count(arguments: ActivationArguments, i: &LaneInstruction) -> usize {
    match arguments {
        ActivationArguments::Window(_) => usize::from(ImmediateLayout::argument_count(i.imm())),
        ActivationArguments::Kept(_, count) => count,
    }
}

/// The window a keeping activation takes for `argc` values passed to `target`: its registers,
/// then the values it keeps (`KeepingWindow`).
#[derive(Clone, Copy)]
struct KeepingPlan {
    argc: usize,
    window_size: usize,
    shape: quench_runtime::staged::call_keeping::KeepingWindow,
}

impl KeepingPlan {
    fn of(target: &ScriptCallTarget, argc: usize, forwarded: bool) -> Self {
        // A forwarding activation keeps every value passed after its registers, as does one for
        // a skipped forwarding constructor, whose frame passed them on, and one passed more values
        // than it has parameters.
        // A rest body keeps nothing its rest array holds, unless a kept `arguments` or legacy
        // reflection reads them (`TARGET_GATHERS_KEEPING`).
        let gathers = target.entry == CallEntry::Gathers;
        // A rest view keeps them too, as a gathering window (`LaneWindowCall::gathering`) keeps them: its reads and
        // its frame, once materialized, take the values passed, never a rest array.
        let keeps = forwarded
            || if gathers {
                target.forms & (TARGET_GATHERS_KEEPING | TARGET_REST_VIEW) != 0
            } else {
                target.forwards() || argc > usize::from(target.params)
            };
        let count = usize::from(target.registers);
        Self {
            argc,
            window_size: if keeps { count + argc } else { count },
            shape: quench_runtime::staged::call_keeping::KeepingWindow {
                registers: target.registers,
                params: target.params,
                keeps,
                gathers,
            },
        }
    }
}

/// The rest array a rest body takes, made before its window is: the values past its other
/// parameters, read in place from the caller's window or the kept values. A rest view that
/// keeps the values reads them in place (`LaneFrame::rest_view`), so makes none.
fn keeping_rest_array(
    vm: &mut Vm,
    r: Registers,
    arguments: ActivationArguments,
    target: &ScriptCallTarget,
    plan: &KeepingPlan,
) -> Option<Value> {
    let keeps = plan.shape.keeps;
    (plan.shape.gathers && !(keeps && target.forms & TARGET_REST_VIEW != 0)).then(|| {
        let fixed = usize::from(target.params) - 1;
        let passed: &[Value] = match arguments {
            // SAFETY: the window holds `argc` registers of the caller.
            ActivationArguments::Window(base) => unsafe {
                std::slice::from_raw_parts(r.0.add(base.index()), plan.argc)
            },
            // SAFETY: kept values hold `argc` values.
            ActivationArguments::Kept(values, _) => unsafe {
                std::slice::from_raw_parts(values, plan.argc)
            },
        };
        vm.rest_parameter_array(passed.get(fixed..).unwrap_or_default())
    })
}

/// How a keeping call completes in its caller: a forwarder's, else the call's own.
fn keeping_completion(forwarded: bool, constructs: bool, cross: bool) -> Completion {
    if forwarded {
        Completion::Forwarder
    } else {
        Completion::of(constructs, cross, false)
    }
}

/// The activation a keeping call pushes, with the script record its window's shape derives.
fn keeping_activation(
    cx: *mut LaneContext,
    target: &ScriptCallTarget,
    ip: Ip,
    r: Registers,
    plan: &KeepingPlan,
    completion: Completion,
) -> Activation {
    // An activation keeping nothing passed its parameters alone, which its window holds
    // (a rest body's rest array among them): its materialization reads them there.
    let record = quench_runtime::staged::call_keeping::KeepingRecord::of(plan.shape, plan.argc);
    script_activation(cx, r, ip, target, record, completion)
}

/// Pushes the keeping activation with its window at `callee_registers`, and the forwarder's payload
/// it carries.
fn push_keeping_activation(
    stack: &mut LaneStack,
    activation: Activation,
    callee_registers: Registers,
    forwarder: Option<SkippedForwarder>,
) {
    // SAFETY: the capacity check above leaves room for the activation.
    unsafe { stack.push_activation(activation, callee_registers.0) };
    if let Some(forwarder) = forwarder {
        stack.attach_payload(SidePayload::Forwarder(forwarder));
    }
}

/// Enters the callee a keeping call pushed: its base and registers, its `this` and context, and its
/// program where the call crosses into another one. Returns the record the callee starts at.
fn enter_keeping_callee(
    vm: &mut Vm,
    cx: *mut LaneContext,
    target: &ScriptCallTarget,
    this: Value,
    callee_registers: Registers,
    constructs: bool,
    cross: bool,
) -> Ip {
    let base = enter_callee_frame(cx, target, callee_registers);
    note_lane_this(vm, this, || unsafe { (*target.view).this_rows });
    quench_runtime::staged::protocol::write_context(
        &mut read_stage(cx),
        callee_registers.0.expose_provenance() as u64,
        quench_runtime::staged::protocol::WindowContext {
            this: this.to_bits(),
            env: target.env.to_bits(),
            capture: target.capture.expose_provenance() as u64,
        },
    );
    if cross {
        enter_program_in_lane(cx, target.program());
    }
    vm.programs
        .record_js_jit_lane_entry(target.program(), target.function);
    entry_record(target, base, constructs)
}

/// A frameless call without room on the lane stack: the stacks grow in place, and the call is retried
/// in the lane, where its callee is entered as an activation. A grow that still leaves the lane refusing
/// (a collection due, the thread's limit) leaves for the general path, which pushes the frame. Out of
/// line, so the activation path saves no registers.
#[cold]
#[inline(never)]
pub(super) fn script_call_frame_in_lane(ip: Ip, room: usize) -> Ip {
    let cx = context_in_lane();
    let vm = unsafe { vm(cx) };
    // The callee's own room, which a function of many registers makes larger than a common
    // window: reserving less would send each of its calls at this depth here again.
    let room = room.max(LANE_SCRIPT_WINDOW);
    vm.lane_stack.make_room(cx, room);
    if concrete_admits_activation(lane_room(vm, room)) {
        // The registers the call reads are the grown window's: the record runs again in the lane.
        ip
    } else {
        exit(cx, LaneExit::At(ip as usize))
    }
}

/// A Wasm view's handler for `op` where it differs from a JavaScript view's: a reference call
/// enters Wasm functions and a return completes a Wasm activation; a value row (a capture
/// access, `this`) reads the context a Wasm view lacks.
pub(super) fn wasm_lane_handler(instruction: WideInstruction) -> Option<Option<LaneHandler>> {
    let call = LaneHandler {
        handler: reference_call_handler(),
        produces: false,
    };
    let ret = LaneHandler {
        handler: lane_row!(lane_return_wasm),
        produces: false,
    };
    if matches!(
        instruction.op().staged(),
        Some(quench_runtime::bytecode::Decoder::Value)
    ) {
        // A value row reads the receiver and the captures from the context, which a Wasm view lacks.
        return Some(None);
    }
    let op = instruction.op();
    match op {
        _ if quench_runtime::staged::call_family(op) => Some(Some(call)),
        _ if quench_runtime::staged::return_family(op) => Some(Some(ret)),
        _ => None,
    }
}
