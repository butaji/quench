//! A generator the lane resumes as an activation over its suspended frame's register file
//! (`FrameRecord`, `Vm::resume_generator_window`): the record keeps the frame and its
//! registers, which the activation's window is, so a resume allocates no `Box<Frame>` and
//! copies no register. A `yield` suspends the frame in place and pops the activation, and a
//! return completes the generator.
use super::*;
pub(crate) mod plans;
mod step_results;
mod window_plans;
use super::body_calls::{Entering, enter_suspended_in_lane};
pub(crate) use plans::window_plan;
use quench_runtime::vm::activation::{FrameRecord, Gen, GeneratorRecord, generator_state};
use quench_runtime::vm::engine_types::frame_lens::Resume;
pub(crate) use step_results::{
    delegate_in_place_in_lane, generator_returned_in_lane, suspend_generator_in_lane,
};
pub use window_plans::WindowPlanOps1;
pub(crate) use window_plans::{
    WindowLocals, cached_window_plan, record_window_plan, store_window_plan,
};

#[quench_macros::ext(ActivationOps4)]
impl Activation {
    /// What its caller's frame resumes with when the activation becomes a frame, as the register
    /// that takes its result and how the frame resumes: after the call record into the record's
    /// result register. A delegate generator's step (`Completion::Delegates`) is the `yield*`
    /// itself, which resumes at that record (`Resume::At`) to read the step's result from its
    /// state register.
    pub(crate) fn caller_resume(
        &self,
        call_pc: usize,
    ) -> (quench_runtime::bytecode::Register, Resume) {
        // SAFETY: the call record belongs to the caller's live view.
        let call = unsafe { &*self.call };
        let pc = call_pc as u32;
        match self.script() {
            Some(script) if script.completion == Completion::Delegates => {
                (ImmediateLayout::register_pair(call.imm()).0, Resume::At(pc))
            }
            _ => (Register::from_raw(call.a), Resume::After(pc)),
        }
    }
}

#[quench_macros::ext(ActivationViewOps2)]
impl ActivationView {
    /// The dynamic bindings its record holds (implicit ones, a direct eval's), which the
    /// environment its window makes for its first closure takes over, as a frame's promotion
    /// takes its own (`Vm::promote_frame_environment`); none once taken, or for an activation
    /// without a record (a plain header's is its side record's, `frame::OWNS_FLAG`).
    pub(crate) fn take_record_bindings(&self) -> Vec<(quench_runtime::bytecode::Atom, Value)> {
        let record = self
            .script()
            .map_or(std::ptr::null_mut(), |script| script.record);
        // SAFETY: a record outlives the activation that runs over it, and nothing else accesses it.
        unsafe { record.as_mut() }
            .map(FrameRecord::take_dynamic_bindings)
            .unwrap_or_default()
    }
}

#[quench_macros::ext(LaneStackOps8)]
impl LaneStack {
    /// Pushes `activation` over the register file of a suspended frame, which its window names
    /// (the record's `registers`): the window is marked as no lane stack's (`HEAP_WINDOW`), so
    /// its return frees nothing there.
    ///
    /// # Safety
    /// The activations' room holds one more.
    pub(crate) unsafe fn push_generator_activation(&mut self, mut activation: Activation) {
        activation.window |= HEAP_WINDOW;
        // A heap window stays a record (side record R waits for the window's own header words);
        // the plain headers below it are sealed, not spilled (one-frame-one-call.md F4 (3)).
        self.seal_plain();
        // SAFETY: as the caller guarantees; a script activation holds no Wasm storage.
        unsafe { self.records_mut().push_unchecked(activation) };
    }

    /// The iterators a resumed generator's loops left open, now the loops of the activation at
    /// `depth` (`LaneStack::iterators`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn restore_iterators(
        &mut self,
        depth: usize,
        open: &mut Vec<quench_runtime::vm::ActiveIterator>,
    ) {
        if !open.is_empty() {
            self.iterators
                .extend(open.drain(..).map(|iterator| (depth, iterator)));
        }
    }
}

/// Whether the running activation is a generator over its record's register file.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn running_generator(vm: &Vm) -> bool {
    vm.lane_stack
        .top_frame()
        .and_then(|frame| frame.script())
        .is_some_and(|script| script.completion.is_generator())
}

/// A `Call` record `i` of `native`, the callee in `b` and the receiver in `c`, that is this realm's
/// `Generator.prototype.next` of a generator that is not running (`Vm::steps_as_generator`): the
/// generator resumes as an activation over its record (`resume_generator_in_lane`), sent the call's
/// first argument, and its yield or return writes a fresh iterator result to the call's register
/// (`Completion::Steps`), as the native's call would. No frame is made of the caller's
/// activations. `None`, before any effect, leaves the call to the native: another callee, a call
/// that returns its result from the frame, a run that makes no script calls, or a generator with
/// no window.
#[inline(never)]
pub(crate) fn resume_called_generator(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    native: Native,
) -> Option<Resumed> {
    let method = r.get(Register::from_raw(i.b));
    let generator = r.get(Register::from_raw(i.c));
    if native != Native::GeneratorNext
        || !quench_runtime::staged::call_iteration::resumes_at_site(Register::from_raw(i.a))
        || !unsafe { hosts_script_calls_in_lane(cx) }
        || !unsafe { vm(cx) }.steps_as_generator(generator, method)
    {
        return None;
    }
    let sent = super::async_requests::first_window_value_in_lane(r, i);
    resume_generator_in_lane(
        cx,
        r,
        ip,
        generator,
        method,
        sent,
        (
            Completion::Steps,
            super::lane_frames::SidePayload::None,
            Entering::Resumes,
        ),
    )
}

/// `frame_call_in_lane` of a generator function of the running program whose parameters run no code
/// of their own (`Function::parameter_end_pc` 0): the generator object, made as the general call
/// makes it (`Vm::call_generator`) beside the caller's activations (`in_place_in_lane`), since making
/// it runs no guest code, and the call completed with it (`native_complete_in_lane`). No frame is made
/// of the caller's activations. `None`, before any effect, leaves the call to the general path.
#[inline(never)]
pub(crate) fn start_called_generator(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    callee: Value,
) -> Option<Resumed> {
    // SAFETY: the call's window is registers of the running function, copied before the
    // generator's frame takes them.
    let arguments = unsafe { call_window_in_lane(r, i) };
    start_passed_generator(cx, ip, i, (callee, r.get(Register::from_raw(i.c))), arguments)
}

/// `start_called_generator` over the `passed` values with receiver `this`, which a forwarded or
/// applied call passes (`passed_frame_call_in_lane`). The values are copied before the generator's
/// frame takes them.
#[inline(never)]
pub(crate) fn start_passed_generator(
    cx: *mut LaneContext,
    ip: Ip,
    i: &LaneInstruction,
    (callee, this): (Value, Value),
    passed: &[Value],
) -> Option<Resumed> {
    let vm = unsafe { vm(cx) };
    let returns = i.returns_from_frame();
    if !unsafe { hosts_script_calls_in_lane(cx) } || returns && !returning_call_admitted(cx) {
        return None;
    }
    let (program, function, env) = vm.same_realm_user_target(callee)?;
    // SAFETY: the context's program outlives the lane run.
    let body = unsafe { &*(*cx).code }.function_get(function as usize)?;
    if program != unsafe { (*cx).program }
        || !body.kind.is_generator()
        || body.parameter_end_pc != 0
    {
        return None;
    }
    let arguments = quench_runtime::vm::call_arguments::CallArguments::from_slice(passed);
    let context = CallOrigin::user_function(function, callee);
    match unwound_in_place(cx, ip, |vm, code| {
        vm.call_generator(code, function, env, this, arguments.as_slice(), context)
    }) {
        Ok(value) => Some(native_complete_in_lane(cx, ip, i, Some(value))),
        Err(next) => Some(Resumed::Exit(next)),
    }
}

pub(crate) use quench_runtime::vm::engine_types::WindowPlan;

pub(crate) use quench_runtime::vm::engine_types::SHARED_PLANS;

/// The activation depth a generator resume runs at, or `None` where the stack's limit refuses it.
fn admit_resume_depth(vm: &mut Vm) -> Option<usize> {
    quench_runtime::staged::call_iteration::concrete_admit_resume(
        vm.lane_stack.activation_count(),
        vm.lane_stack.activation_limit.get(),
    )
}

/// The activation of `generator`, a suspended generator the lane admits
/// (`Vm::window_layout`) that `method` steps (`steps_as_generator`), made over its
/// record's register file for the call record at `ip` of the running function, whose registers
/// are `r`: `sent` is the value its `yield` evaluates to, `completion` how its caller takes the
/// step. The window's registers, and for a generator with locals the environment window after
/// them, are the record's own, bound as a call binds a fresh one; the frame's receiver and
/// captures run with it. The registers and record the lane continues at, or `None`, before any
/// effect, where the lane has no room or no view for it. Inlined into each caller, a for-of
/// step's above all (the general step), so a step makes one call. `entering` says whether the
/// frame resumes (its resume stub runs) or raises at its suspension (`Entering::Raises`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn resume_generator_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    generator: Value,
    method: Value,
    sent: Value,
    (completion, payload, entering): (Completion, super::lane_frames::SidePayload, Entering),
) -> Option<Resumed> {
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let (record, suspended) = resumable_generator_frame(vm, generator)?;
    let frame = suspended.window().0;
    let depth = admit_resume_depth(vm)?;
    // SAFETY: the record keeps the frame boxed, and the reference ends with the statement.
    let plan = *unsafe { record_window_plan(vm, code, frame) }?;
    vm.resume_generator_window((generator, record), suspended, method, sent, depth);
    Some(enter_generator_window(
        cx,
        vm,
        (r, ip, depth),
        (generator, completion, payload),
        plan,
        frame,
        entering,
    ))
}

/// The window of the suspended `frame` that `plan` lays out, entered as the lane's activation at
/// `depth` (`push_generator_window`): its locals open first, and the frame enters as `entering` says.
#[inline]
fn enter_generator_window(
    cx: *mut LaneContext,
    vm: &mut Vm,
    (r, ip, depth): (Registers, Ip, usize),
    (generator, completion, payload): (Value, Completion, super::lane_frames::SidePayload),
    plan: WindowPlan,
    frame: *mut FrameRecord,
    entering: Entering,
) -> Resumed {
    if let Some(locals) = plan.locals() {
        open_window_locals(vm, frame, locals);
    }
    // SAFETY: the record keeps the frame boxed, and the reference ends with the statement.
    let entry = generator_entry(plan, unsafe { &*frame });
    // SAFETY: the record keeps the frame, and so its registers, until the activation ends; the
    // window, laid out above, moves the registers no more.
    let (window, pc) = unsafe { ((*frame).registers.as_mut_ptr(), (*frame).pc) };
    push_generator_window(
        cx,
        vm,
        (r, ip, depth),
        GeneratorWindow {
            this: entry.this.to_bits(),
            window: window.addr(),
            function: entry.function,
            generator,
            completion,
            environment: plan.environment,
            record: frame,
        },
        payload,
    );
    // SAFETY: the window holds the suspended registers, which nothing else writes while it runs,
    // and `pc` is where the frame resumes in its function's view.
    unsafe { enter_suspended_in_lane(cx, &entry, window, pc, entering) }
}

/// The entry of `plan`'s window over the suspended `frame`: its receiver, registers, function and
/// program, as the frame holds them.
#[inline]
fn generator_entry(plan: WindowPlan, frame: &FrameRecord) -> PreparedEntry {
    let size = frame.registers.len();
    PreparedEntry {
        view: plan.view,
        env: plan.parent,
        capture: plan.capture,
        this: frame.this(),
        registers: size,
        passed: 0,
        argc: 0,
        keeps: false,
        size,
        program: frame.program,
        function: frame.function,
    }
}
/// `generator`'s record and its suspended frame, with the register that takes the value the
/// resume sends, when the frame resumes in this realm and program. The record found is the one
/// `Vm::generator_record_mut` keeps for the next lookups (`LaneStack::last_generator`).
/// SAFETY of the result: the generator's cell keeps its record, and the record its frame, boxed:
/// nothing moves or frees either before the resume.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn resumable_generator_frame(
    vm: &mut Vm,
    generator: Value,
) -> Option<(*mut GeneratorRecord, Gen<generator_state::Suspended>)> {
    let (realm, active) = (vm.realm.globals, vm.active.program);
    let record = vm.generator_record_mut(generator)?;
    let suspended = record.suspended_frame()?;
    // SAFETY: the record keeps the frame boxed.
    let resumable = record.realm == realm && unsafe { (*suspended.window().0).program } == active;
    resumable.then_some((std::ptr::from_mut(record), suspended))
}

/// Lays `frame`'s environment window after its registers (`FrameRecord::open_environment_window`).
/// A frame holding implicit bindings keeps them in its record until a closure makes the window's
/// environment, which takes them over (`Activation::take_record_bindings`). An environment the
/// frame made already is written through the window's stores without the barrier a heap write
/// takes, so it joins the remembered set once, as a capture store's target does
/// (`Vm::target_capture`).
pub(crate) fn open_window_locals(vm: &mut Vm, frame: *mut FrameRecord, locals: WindowLocals) {
    // SAFETY: the record owns the box, which nothing moves or drops until the run ends.
    let frame = unsafe { &mut *frame };
    if locals.own_slots.is_some() {
        vm.write_barrier(frame.env);
    }
    frame.open_environment_window(locals.captured, locals.own_slots);
}

/// What the activation of a resumed generator runs (`generator_activation`): its frame's
/// receiver and window, its function, the generator, how its caller takes the step, whether its window
/// carries an environment (`ScriptActivation::environment`) and the record it runs over.
struct GeneratorWindow {
    this: u64,
    window: usize,
    function: u32,
    generator: Value,
    completion: Completion,
    environment: bool,
    record: *mut FrameRecord,
}

/// Pushes `window`'s activation as the lane's innermost, at `depth` below the call record at `ip` of
/// the running function with registers `r`, and resumes the frame's loops and scope chain as its own.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn push_generator_window(
    cx: *mut LaneContext,
    vm: &mut Vm,
    (r, ip, depth): (Registers, Ip, usize),
    window: GeneratorWindow,
    payload: super::lane_frames::SidePayload,
) {
    let (frame, environment) = (window.record, window.environment);
    let activation = generator_activation(cx, r, ip, window);
    // SAFETY: the caller's limit check leaves room for the activation, and the frame's loops and
    // scope chain resume as the new activation's (`LaneStack::iterators`, `LaneStack::with_objects`).
    unsafe {
        vm.lane_stack.push_generator_activation(activation);
        // A sided completion's payload rides in its side record, which goes on with the push:
        // a walk of the stack (`record_window_owner` below) reads a side for each sided record.
        if !matches!(payload, super::lane_frames::SidePayload::None) {
            vm.lane_stack.attach_payload(payload);
        }
        vm.lane_stack
            .restore_iterators(depth, &mut (*frame).active_iterators);
        vm.lane_stack.restore_with_objects(depth, &mut *frame);
        // Only an environment window holds an `arguments` object that rides it.
        if environment {
            vm.record_window_owner(&*(*cx).code, depth);
        }
    }
}

/// The activation of `window`'s generator for the call record at `ip`, made by the running
/// function with registers `r`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn generator_activation(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    window: GeneratorWindow,
) -> Activation {
    // SAFETY: the running lane's context, which nothing else accesses.
    let mut activation = Activation::of_parts(
        window.function,
        ip,
        unsafe { (*cx).base },
        r,
        unsafe { (*cx).program },
        ActivationKind::Script(ScriptActivation {
            callee: window.generator,
            argc: 0,
            completion: window.completion,
            forwards: false,
            kept: 0,
            environment: window.environment,
            record: window.record,
        }),
    );
    activation.this = window.this;
    activation.window = window.window;
    activation
}
