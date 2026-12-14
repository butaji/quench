//! dispatch_fast: `new` of user constructors that the lane pushes as frames.
use super::*;

/// `new` of a user constructor that needs a VM frame, made in place as the general loop's
/// in-loop construction makes it (`Vm::inline_construct_target`): lane activations become
/// frames, the receiver is allocated, and the constructor's frame is pushed with the pending
/// construction that substitutes the receiver for a non-object result
/// (`return_script_frame_in_lane`). A derived class constructor is pushed the same way without a
/// receiver (`Vm::inline_derived_construct_target`): its frame binds `this` at `super(...)`, and
/// its pending call applies the derived return rules (`CallCompletion::DerivedConstructor`).
/// Any other construction takes the general path.
#[inline(never)]
pub(in crate::dispatch_fast) fn frame_construct_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
) -> Ip {
    let vm = unsafe { vm(cx) };
    let callee = r.get(i.b);
    let returns = i.returns_from_frame();
    if !construct_admitted(cx, vm, callee, returns) {
        return exit(cx, LaneExit::At((ip) as usize));
    }
    // SAFETY: the lane context is live while its run materializes.
    unsafe { vm.materialize_lane_activations(cx) };
    // The caller is now the innermost frame, its registers the frame's.
    let frame = unsafe { (*cx).frame() };
    let Some(target) = construct_target_in_lane(cx, vm, frame, callee) else {
        return exit(cx, LaneExit::At((ip) as usize));
    };
    push_construction_in_lane(cx, ip, i, frame, callee, target)
}

/// Whether the lane makes the construction of `callee` itself: a user constructor the lane pushes
/// (`construct_pushable`), where the construct and, for a call that completes its caller, the
/// return are admitted.
fn construct_admitted(cx: *mut LaneContext, vm: &mut Vm, callee: Value, returns: bool) -> bool {
    construct_pushable(cx, vm, callee)
        && quench_runtime::staged::call_construct::concrete_admits_construct(
            unsafe { hosts_script_calls_in_lane(cx) },
            unsafe { (*cx).script_constructs },
            vm.call.construct_target.is_some(),
        )
        && (!returns || returning_call_admitted(cx))
}

/// Whether `callee` is a user constructor the lane pushes as a frame: a constructor of the global
/// realm whose program, or another program the lane admits, makes it constructible (ordinary or
/// derived class constructors alike). A constructor of another program is pushed in its own.
fn construct_pushable(cx: *mut LaneContext, vm: &mut Vm, callee: Value) -> bool {
    let admits = |body: &quench_runtime::bytecode::Function| {
        Vm::inline_constructible(body) || Vm::inline_derived_constructible(body)
    };
    match vm.function_record(callee) {
        Some(record) => match record.kind() {
            FunctionKind::User(program, id) => {
                // SAFETY: the context's program outlives the lane run.
                let code = unsafe { &*(*cx).code };
                vm.record_realm(record) == vm.realm.globals
                    && if program == unsafe { (*cx).program } {
                        code.function_get(id as usize).is_some_and(admits)
                    } else {
                        vm.programs.residual(program).is_some_and(|callee_code| {
                            vm.admits_in_lane(program, callee_code)
                                && callee_code.function_get(id as usize).is_some_and(admits)
                        })
                    }
            }
            _ => false,
        },
        _ => false,
    }
}

/// The constructor frame `new` pushes for `callee`, with its receiver and the completion that
/// applies its construction: `Vm::inline_construct_target` first, then
/// `Vm::inline_derived_construct_target`, whose receiver is bound at `super(...)`.
fn construct_target_in_lane(
    cx: *mut LaneContext,
    vm: &mut Vm,
    frame: usize,
    callee: Value,
) -> Option<(ProgramId, u32, Value, Value, CallCompletion)> {
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    match vm.inline_construct_target(code, frame, callee) {
        Some((program, id, env, this)) => {
            Some((program, id, env, this, CallCompletion::Constructor(this)))
        }
        None => {
            vm.inline_derived_construct_target(code, frame, callee)
                .map(|(program, id, env)| {
                    (
                        program,
                        id,
                        env,
                        Value::UNDEFINED,
                        CallCompletion::DerivedConstructor,
                    )
                })
        }
    }
}

/// Pushes the constructor frame of `callee` made by `target`, whose arguments are the construction's
/// window in the caller frame.
fn push_construction_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    i: &LaneInstruction,
    frame: usize,
    callee: Value,
    target: (ProgramId, u32, Value, Value, CallCompletion),
) -> Ip {
    let (program, id, env, this, completion) = target;
    let r = unsafe { (*cx).registers };
    let argc = usize::from(ImmediateLayout::argument_count(i.imm()));
    // SAFETY: the construction's window is registers of the caller frame.
    let arguments = std::ptr::slice_from_raw_parts(unsafe { r.0.add(usize::from(i.c)) }, argc);
    derived_frames::push_construction_frame(
        cx,
        ip,
        i,
        frame,
        (program, id, env),
        (callee, callee),
        (this, completion),
        arguments,
    )
}
