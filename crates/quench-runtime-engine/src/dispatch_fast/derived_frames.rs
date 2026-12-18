//! A derived class constructor's construction in the lane (one-frame-one-call.md F6). Its `new` activates it
//! with `this` uninitialized (`derived_construct_miss`), its `super(...)` activates the parent's construction
//! over the derived activation (`super_construct_in_lane`), and the parent's return binds the derived `this`
//! and binds the derived `this`, then runs the derived class's instance initializer as a lane activation
//! (`run_initializer_in_lane`, `Completion::InitializesThis`), which resumes after the `InitializeThis` record
//! (`initializer_returned_in_lane`). A derived return applies its rules in the lane
//! (`returns_and_completion::return_from_in_lane`). A `super(...)` the lane does not admit takes the general
//! path: a body that is not the innermost lane activation, an initializer whose target does not activate over
//! its registers, a parent the lane does not activate.
use super::*;

script_handler! {
    /// `super(...)` of a derived constructor's activation the lane runs (`super_caller_in_lane`): the
    /// parent's [[Construct]] activated over it with `new.target` the derived constructor
    /// (`activate_super_in_lane`). A base parent's receiver is allocated as `inline_super_receiver` makes
    /// it; a derived parent starts with `this` uninitialized, as its own `new` does. Its return is
    /// `super_constructed_in_lane`. Any other `super(...)` takes the general path.
    #[inline(never)]
    pub(crate) fn super_construct_in_lane<>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        if !super_caller_in_lane(cx, vm, i) {
            return exit(cx, LaneExit::At(ip as usize));
        }
        let Some(new_target) = lane_new_target(vm) else {
            return exit(cx, LaneExit::At(ip as usize));
        };
        let parent = r.get(Register::from_raw(i.b));
        let listed;
        let (arguments, argc) = if ImmediateLayout::construct_array_arguments(i.imm()) {
            let Some(values) = vm.dense_super_arguments(r.get(Register::from_raw(i.c))) else {
                return exit(cx, LaneExit::At(ip as usize));
            };
            listed = values;
            let values = listed.as_slice();
            let Ok(argc) = u16::try_from(values.len()) else {
                return exit(cx, LaneExit::At(ip as usize));
            };
            (ActivationArguments::Kept(values.as_ptr(), values.len()), argc)
        } else {
            (ActivationArguments::Window(Register::from_raw(i.c)), ImmediateLayout::argument_count(i.imm()))
        };
        let Some(target) = super_parent_in_lane(cx, vm, parent, argc) else {
            return exit(cx, LaneExit::At(ip as usize));
        };
        let Some(this) = super_receiver(vm, &target, new_target, parent) else {
            return exit(cx, LaneExit::At(ip as usize));
        };
        match activate_super_in_lane(cx, r, ip, &target, arguments, this) {
            Ok((registers, base)) => next!(cx, registers, base, Carried::script_in(cx, view)),
            Err(next) => next,
        }
    }
}

script_handler! {
    /// `new` of a derived class constructor the lane activates (`script_construct_miss`): its activation
    /// over its registers, `this` uninitialized, which its `super(...)` binds. A target that does not
    /// activate over its registers takes the general path.
    #[inline(never)]
    pub(crate) fn derived_construct_miss<>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        let callee = r.get(Register::from_raw(i.b));
        // A chain whose plan finishes the construction (`super_construction`), as the lane's miss takes it first.
        if let Some(this) = super_construction(cx, r, i, callee) {
            note_allocation(vm);
            if i.returns_from_frame() {
                resume!(cx, return_constructed_in_lane(cx, ip, this))
            }
            r.set(Register::from_raw(i.a), this);
            next!(cx, r, following(ip), Carried::script_in(cx, view))
        }
        let Some(target) = derived_target_in_lane(cx, vm, callee, i) else {
            return exit(cx, LaneExit::At(ip as usize));
        };
        match activate_keeping_in_lane::<true>(
            cx,
            r,
            ip,
            &target,
            ActivationArguments::Window(Register::from_raw(i.c)),
            Value::DELETED,
            true,
            None,
        ) {
            Ok((registers, base)) => next!(cx, registers, base, Carried::script_in(cx, view)),
            Err(next) => next,
        }
    }
}

/// `new.target` of the innermost lane activation or `super(...)` chain: walks past
/// `Completion::SuperConstructs` frames to the enclosing `Constructs` or `CrossConstructs`
/// frame's `callee`.
pub(super) fn lane_new_target(vm: &Vm) -> Option<Value> {
    for frame in vm.lane_stack.frames_innermost() {
        let script = frame.script()?;
        match script.completion {
            Completion::Constructs | Completion::CrossConstructs => return Some(script.callee),
            Completion::SuperConstructs => continue,
            _ => return None,
        }
    }
    None
}

/// Whether the running derived activation is one a `super(...)` binds `this` of in place: the
/// innermost activation, a `new` (`Constructs`, `CrossConstructs`) or enclosing `super(...)`
/// (`SuperConstructs`) of a derived class constructor whose instance initializer (if any) activates,
/// whose body runs and whose `this` is still uninitialized, whose arrows read no implicit binding,
/// and whose `super(...)` does not return from the frame.
#[inline]
fn super_caller_in_lane(
    cx: *mut LaneContext,
    vm: &mut Vm,
    i: &LaneInstruction,
) -> bool {
    let Some(top) = vm.lane_stack.top_frame() else {
        return false;
    };
    // SAFETY: the context's program is the running one, which outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let Some(function) = code.function_get(top.function() as usize) else {
        return false;
    };
    // SAFETY: the running lane's context.
    let registers = unsafe { (*cx).registers };
    registers.0 == top.window_ptr()
        && matches!(
            top.completion(),
            Some(
                Completion::Constructs
                    | Completion::CrossConstructs
                    | Completion::SuperConstructs
            )
        )
        && function.kind.derived()
        && !function.makes_arrows_reading_implicit_bindings(code)
        && registers.this().is_deleted()
        && !i.returns_from_frame()
        && initializer_admitted(cx, vm, function, registers.env())
}

/// Whether the lane may run the instance initializer of `function`, a derived constructor whose `super(...)` binds
/// `this` in an activation over the environment `env`: it has none, or its target activates over its registers.
fn initializer_admitted(
    cx: *mut LaneContext,
    vm: &mut Vm,
    function: &quench_runtime::bytecode::Function,
    env: Value,
) -> bool {
    function
        .instance_initializer()
        .is_none_or(|initializer| initializer_target_in_lane(cx, vm, initializer, env).is_some())
}

/// The target of the instance initializer `function` of the running program, over the environment `env` of its
/// derived constructor, when it activates over its registers with no environment (`activation_form`) and its arrows
/// read no implicit binding, as the constructor's own do not (`super_caller_in_lane`).
fn initializer_target_in_lane(
    cx: *mut LaneContext,
    vm: &mut Vm,
    function: u32,
    env: Value,
) -> Option<ScriptCallTarget> {
    // SAFETY: the context's program is the running one, which outlives the lane run.
    let (code, program) = unsafe { (&*(*cx).code, (*cx).program) };
    let target = vm.initializer_target(code, program, function, env)?;
    let body = code.function_get(function as usize)?;
    let form = super::body_calls::activation_form(&target, 0)?;
    (!form.environment && !body.makes_arrows_reading_implicit_bindings(code)).then_some(target)
}

/// The instance initializer and its environment of the derived activation a `super(...)` has just bound `this` of
/// (the running `top_frame`, after the parent's return); `None` where its constructor has none.
fn initializer_after_super(cx: *mut LaneContext, vm: &Vm) -> Option<(u32, Value)> {
    let function = vm.lane_stack.top_frame()?.function();
    // SAFETY: the context's program is the running one, which outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let initializer = code
        .function_get(function as usize)?
        .instance_initializer()?;
    // SAFETY: the running lane's context.
    Some((initializer, unsafe { (*cx).registers }.env()))
}

/// Runs the instance initializer `function`, over environment `env`, of the derived activation whose `super(...)` bound
/// its `this`: a lane activation on that `this`, completing as `Completion::InitializesThis`, whose return resumes after
/// the `InitializeThis` record `after` (`initializer_returned_in_lane`). The admission (`super_caller_in_lane`) proved
/// that its target activates, so no other target reaches the general path here.
fn run_initializer_in_lane(cx: *mut LaneContext, after: Ip, function: u32, env: Value) -> Resumed {
    let vm = unsafe { vm(cx) };
    let Some(target) = initializer_target_in_lane(cx, vm, function, env) else {
        return Resumed::Exit(exit(cx, LaneExit::At(after as usize)));
    };
    // SAFETY: the running lane's context.
    let registers = unsafe { (*cx).registers };
    match activate_initializer_in_lane(cx, registers, after, &target, registers.this()) {
        Ok(next) => resumed_script(cx, next),
        Err(next) => Resumed::Exit(next),
    }
}

/// The return of an instance initializer `run_initializer_in_lane` activated (`Completion::InitializesThis`): its value
/// is discarded, and the derived activation it ran for resumes after the `InitializeThis` record it ran at.
#[inline(never)]
pub(crate) fn initializer_returned_in_lane(cx: *mut LaneContext) -> Option<Resumed> {
    let vm = unsafe { vm(cx) };
    let frame = vm.lane_stack.pop_activation()?;
    let (memory, _) = restore_caller_in_lane(cx, &frame);
    Some(resume_at_in_lane(
        &frame,
        memory,
        following(frame.call()),
        None,
    ))
}

/// The receiver `super(...)` gives the parent `target`: `this` uninitialized for a derived parent, which binds its
/// own, else the base parent's receiver over `new_target`'s prototype (`inline_super_receiver`).
fn super_receiver(
    vm: &mut Vm,
    target: &ScriptCallTarget,
    new_target: Value,
    parent: Value,
) -> Option<Value> {
    if target.derives() {
        return Some(Value::DELETED);
    }
    let this = vm.inline_super_receiver(new_target, parent)?;
    // Allocating the receiver can make a collection due.
    note_allocation(vm);
    Some(this)
}

/// The parent constructor a `super(...)` of `argc` values activates over the derived activation: the target its
/// construction resolves (`construct_target_in_lane`), of the running program, which constructs over an activation
/// of its registers (no environment), and whose body reads no bindings beside `this`.
fn super_parent_in_lane(
    cx: *mut LaneContext,
    vm: &mut Vm,
    parent: Value,
    argc: u16,
) -> Option<ScriptCallTarget> {
    let target = super::body_calls::construct_target_in_lane(cx, vm, parent)?;
    // SAFETY: the context's program is the running one, which outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let body = code.function_get(target.function as usize)?;
    (target.program() == unsafe { (*cx).program }
        && target.constructs()
        && !target.constructs_in_environment()
        && super::body_calls::activation_form(&target, argc).is_some_and(|form| !form.environment)
        && (target.derives() || !body.construct_reads_bindings_beside_new_target(code)))
    .then_some(target)
}

/// The target `new` of a derived class constructor activates over its registers, the lane's `derived_construct_miss`.
fn derived_target_in_lane(
    cx: *mut LaneContext,
    vm: &mut Vm,
    callee: Value,
    i: &LaneInstruction,
) -> Option<ScriptCallTarget> {
    let target = super::body_calls::construct_target_in_lane(cx, vm, callee)?;
    let argc = ImmediateLayout::argument_count(i.imm());
    (target.derives()
        && target.constructs()
        && !target.constructs_in_environment()
        && super::body_calls::activation_form(&target, argc).is_some_and(|form| !form.environment))
    .then_some(target)
}

/// The return of a parent constructor a `super(...)` of the lane's derived activation activated
/// (`Completion::SuperConstructs`): its value is the object it returns, else its receiver, which the derived
/// activation (the caller) takes as its `this` and as the `super(...)` result. The `SuperCallCheck` before the
/// call and the `InitializeThis` after it were made by `super_caller_in_lane`'s admission and this return, so the
/// caller resumes after them. A derived parent's return applies the derived rules first; one that throws takes the
/// general path (`None`, which changes nothing).
#[inline(never)]
pub(crate) fn super_constructed_in_lane(cx: *mut LaneContext, value: Value) -> Option<Resumed> {
    let vm = unsafe { vm(cx) };
    let top = vm.lane_stack.top_frame()?;
    if is_derived_construct(cx, &top) && !derived_return_completes(cx, vm, value) {
        return None;
    }
    let value = constructed_return::<true>(cx, vm, value);
    let call = top.call();
    let frame = vm.lane_stack.pop_activation()?;
    restore_caller_in_lane(cx, &frame);
    // SAFETY: the call record belongs to the caller's live view.
    let destination = quench_runtime::bytecode::Register::from_raw(unsafe { (*call).a } & quench_runtime::bytecode::REGISTER_MASK);
    let registers = unsafe { (*cx).registers };
    registers.set(destination, value);
    registers.set_this(value);
    note_lane_this(vm, value, || true);
    let check = following(call);
    // SAFETY: the record after `SuperCallCheck` is `InitializeThis` where the call binds `this`.
    let after = following(check);
    if unsafe { (*after).handler() } != lane_row!(bind_this_in_frame).handler() {
        return Some(resumed_script(cx, (registers, after)));
    }
    let next = following(after);
    match initializer_after_super(cx, vm) {
        Some((initializer, env)) => Some(run_initializer_in_lane(cx, after, initializer, env)),
        None => Some(resumed_script(cx, (registers, next))),
    }
}

/// `bind_this_in_frame`'s binding of `this`, or the general path's `exit` while a frame is active.
fn bind_this_step(cx: *mut LaneContext, r: Registers, ip: Ip, view: Carried) -> Resumed {
    let vm = unsafe { vm(cx) };
    if vm.lane_stack.has_frames() {
        return Resumed::Exit(exit(cx, LaneExit::At((ip) as usize)));
    }
    let stepped = general_step(cx, r, ip, view);
    if let Resumed::At(r, ..) = stepped {
        // SAFETY: the running lane's context.
        let this = vm
            .current_this(unsafe { (*cx).frame() })
            .unwrap_or(Value::DELETED);
        crate::dispatch_fast::note_lane_this(vm, this, || true);
        r.set_this(this);
    }
    stepped
}

miss_projection! {
    /// `InitializeThis` (the catalog's `binds_this`): `super(...)` binding `this` in the frame the
    /// lane runs, by the record's own row (`general_step`, `Vm::initialize_this_binding`: the binding
    /// stored, the frames that resolve it refreshed, the instance initializer run, whose throw the
    /// general path raises). The binding is initialized for good then, so the frame fixes it
    /// (`Vm::current_this`) and it becomes the lane's `this` word, as the frame's next entry would
    /// set it (`Vm::frame_lane_this`): the stores to `this` after `super(...)` read the receiver
    /// from the word. Beside frameless activations, whose binding no frame holds, it takes the
    /// general path.
    #[inline(never)]
    pub(crate) fn bind_this_in_frame<>(cx, r, ip, i, view)
        chain [ resume bind_this_step(cx, r, ip, view) ]
}
