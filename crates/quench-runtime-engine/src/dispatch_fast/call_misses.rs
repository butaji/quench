//! Call misses: the slow paths of function, native and spread calls.

use super::row_outcome::resolve_native_call_miss;
use super::*;
use quench_runtime::staged::call_activation::{step_activation_of, step_entry_of};
use quench_runtime::vm::call_arguments::INLINE_ARGUMENTS;

/// The staged activation of a linked call's binding (`passed_linked_binding_in_lane`): a plain
/// push's entry, or a gathering window's activation. `None` where the window declines.
#[inline(always)]
fn linked_step(cx: *mut LaneContext, call: LinkedCall<'_>) -> Option<(Registers, Ip)> {
    let stage = &mut read_stage(cx);
    match call {
        LinkedCall::Plain(mut entry, argc) => Some(step_entry_of(stage, &mut entry, (argc, ()))),
        LinkedCall::Window(mut call) => step_activation_of(stage, &mut call, ()).ok(),
    }
}

/// Compose a trailing pack with a returning array call. The array cannot
/// escape the frame. Only commit once the linked entry accepts the window.
pub(super) fn forward_return_window(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
) -> Option<Resumed> {
    if i.returns_from_frame() || inlined_views::may_be_inlined(ip) {
        return None;
    }
    // SAFETY: the running non-returning call owns this register window and
    // has a successor in the same (non-inlined) view.
    let (args, pc) = unsafe { (call_window_in_lane(r, i), record_pc(cx, ip)) };
    let callee = r.get(Register::from_raw(i.b));
    let passed = unsafe { vm(cx) }.borrowed_return_window(callee, args)?;
    let body = running_body_in_lane(cx);
    let next = body.widened(*body.code.get(pc + 1)?);
    let site = quench_runtime::staged::GatheredCall::applied_from(next, Register::from_raw(i.a))?;
    if !site.returns {
        return None;
    }
    let successor = following(ip);
    // SAFETY: the successor was decoded as an array call above. Check the
    // live operands before using its link and completion for the activation.
    let consumer = unsafe { &*successor };
    if (consumer.a, consumer.b, consumer.c) != (next.a(), next.b(), next.c()) {
        return None;
    }
    let count = u16::try_from(passed.len()).ok()?;
    let mut slot = None;
    let call = passed_linked_binding_in_lane(
        cx, (r, successor), consumer, (passed.as_ptr(), count, count), &mut slot,
    )?;
    let (registers, base) = linked_step(cx, call)?;
    Some(Resumed::At(registers, base, Carried::script(cx)))
}

miss_projection! {
    /// `new Array(...values)` of an intrinsic `Array`, which allocates without running guest
    /// code: the array of the values passed, or for one Number argument the array of that
    /// length (`Vm::array_of_length`), with the callee's own `prototype`. An invalid length,
    /// and any other construction, take the general path.
    #[inline(never)]
    pub(super) fn native_construct_miss<>(cx, r, ip, i, view) chain [
        resume native_construct_resumed(cx, r, ip, i, view)
    ]
}

/// `native_construct_miss` of a user function: the forwarded parent's construction, or the receiver
/// a super construction allocates, else the frame's own construct.
fn user_construct_resumed(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    callee: Value,
    view: Carried,
) -> Resumed {
    let vm = unsafe { vm(cx) };
    if let Some(parent) = super_forwarded_parent_in_lane(vm, callee) {
        return construct_forwarded_parent_in_lane(cx, r, ip, i, callee, parent);
    }
    if let Some(this) = super_construction(cx, r, i, callee) {
        // Allocating the receiver can make a collection due.
        note_allocation(vm);
        if i.returns_from_frame() {
            return return_constructed_in_lane(cx, ip, this);
        }
        r.set(Register::from_raw(i.a), this);
        return Resumed::At(r, following(ip), Carried::script_in(cx, view));
    }
    Resumed::Exit(exit(cx, LaneExit::At((ip) as usize)))
}

/// `native_construct_miss` past the user function case: the native construction in the lane, or the
/// intrinsic `Array` construction, else the general path's exit.
fn native_construct_resumed(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
) -> Resumed {
    let vm = unsafe { vm(cx) };
    let callee = r.get(Register::from_raw(i.b));
    let returns = i.returns_from_frame();
    match vm.function_record(callee).map(FunctionRecord::kind) {
        Some(FunctionKind::User(..)) => return user_construct_resumed(cx, r, ip, i, callee, view),
        Some(FunctionKind::Native(native)) if native.constructs_from_lane() && !returns => {
            let argc = usize::from(ImmediateLayout::argument_count(i.imm()));
            // SAFETY: the construction's window is registers of the running function.
            let args = unsafe { std::slice::from_raw_parts(r.0.add(usize::from(i.c)), argc) };
            // The construction ran from the innermost frame, whose registers are the lane's.
            return native_complete_in_lane(
                cx,
                ip,
                i,
                construct_native_in_lane(cx, ip, callee, callee, args),
            );
        }
        _ => {}
    }
    if returns && !vm.lane_stack.has_frames() {
        return Resumed::Exit(exit(cx, LaneExit::At((ip) as usize)));
    }
    let argc = usize::from(ImmediateLayout::argument_count(i.imm()));
    // SAFETY: the construction's window is registers of the running function.
    let args = unsafe { std::slice::from_raw_parts(r.0.add(usize::from(i.c)), argc) };
    let Some(array) = vm.intrinsic_array_construction(callee, args) else {
        return Resumed::Exit(exit(cx, LaneExit::At((ip) as usize)));
    };
    note_allocation(vm);
    native_complete_in_lane(cx, ip, i, Some(array))
}

miss_projection! {
    /// A call that forwards without an observable step of its own (`Vm::forwarded_call`):
    /// `f.call(thisArg, ...args)`, a bound function without bound arguments, or an
    /// uncurried builtin (`uncurryThis(f)(thisArg, ...args)`). A frameless target's
    /// activation is the one `script_call_prove_miss` makes, and a native runs as
    /// `native_call_miss` runs it, with the forwarded receiver and arguments. Any other
    /// takes the general path.
    #[inline(never)]
    pub(super) fn function_call_miss<>(cx, r, ip, i, view) chain [
        resume function_call_resumed(cx, r, ip, i)
    ]
}

/// `function_call_miss` past its record: the forwarded callee's activation, or the outcome of the
/// call made instead.
fn function_call_resumed(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
) -> Resumed {
    // SAFETY: the call's window is registers of the running function, which the
    // activation or native call copies before anything can move them.
    let window = unsafe { call_window_in_lane(r, i) };
    let (callee, receiver, args) = match forwarded_callee_in_lane(cx, r, ip, i, window) {
        Ok(forwarded) => forwarded,
        Err(resumed) => return resumed,
    };
    let mut resolved = None;
    let (target, this) =
        match forwarded_binding_in_lane(cx, (r, ip), i, (callee, receiver), args, &mut resolved) {
            Ok(bound) => bound,
            Err(resumed) => return resumed,
        };
    Resumed::of_activation(
        activate_passed_in_lane(cx, r, ip, target, args, this),
        Carried::script(cx),
    )
}

/// A forwarded call's frameless callee, receiver and arguments, or the outcome of a call made
/// instead (`Err`).
type ForwardedCallee<'w> = Result<(Value, Value, &'w [Value]), Resumed>;

/// The frameless callee, receiver and arguments `function_call_miss` forwards to: a `call` the site
/// linked, the bound function the lane last called, or `Vm::forwarded_call`'s walk.
#[inline(never)]
fn forwarded_callee_in_lane<'w>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    window: &'w [Value],
) -> ForwardedCallee<'w> {
    // SAFETY: a call record's operand is `call`.
    let link = unsafe { (*ip).operand.call.memo } as usize;
    linked_callee_in_lane(cx, r, i, link, window)
        .or_else(|| remembered_callee_in_lane(cx, r, ip, i, link, window))
        .unwrap_or_else(|| walked_callee_in_lane(cx, r, ip, i, window))
}

/// `f.call(thisArg, ...args)` of a callee the site linked (`forwarded_target_in_lane`): the
/// forwarding is one step, so its activation needs no walk of `forwarded_call`.
fn linked_callee_in_lane<'w>(
    cx: *mut LaneContext,
    r: Registers,
    i: &LaneInstruction,
    link: usize,
    window: &'w [Value],
) -> Option<ForwardedCallee<'w>> {
    let vm = unsafe { vm(cx) };
    let linked = vm.script_call_holds(link, r.get(Register::from_raw(i.c)))
        && matches!(
            vm.function_record(r.get(Register::from_raw(i.b))),
            Some(record) if matches!(record.kind(), FunctionKind::Native(Native::FunctionCall))
        );
    if !linked {
        return None;
    }
    note_forwarded_in_lane(
        vm,
        i,
        r.get(Register::from_raw(i.b)),
        r.get(Register::from_raw(i.c)),
    );
    let (receiver, args) = window
        .split_first()
        .map_or((Value::UNDEFINED, &[][..]), |(first, rest)| (*first, rest));
    Some(Ok((r.get(Register::from_raw(i.c)), receiver, args)))
}

/// The bound function the lane last called (`LaneStack::callees.bound_call`), its words read once:
/// with bound arguments, their call; without, its target where the site linked it.
fn remembered_callee_in_lane<'w>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    link: usize,
    window: &'w [Value],
) -> Option<ForwardedCallee<'w>> {
    let vm = unsafe { vm(cx) };
    let (bound, target, this, list) = vm.lane_stack.callees.bound_call?;
    if bound != r.get(Register::from_raw(i.b)) {
        return None;
    }
    if !list.is_undefined() {
        return Some(Err(bound_arguments_call_in_lane(cx, r, ip, i)));
    }
    vm.script_call_holds(link, target)
        .then_some(Ok((target, this, window)))
}

/// `Vm::forwarded_call`'s walk of the callee: a native it reaches is called in place, a bound
/// function with bound arguments takes their call.
fn walked_callee_in_lane<'w>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    window: &'w [Value],
) -> ForwardedCallee<'w> {
    let vm = unsafe { vm(cx) };
    let Some(quench_runtime::vm::function::Forwarded {
        callee,
        receiver,
        args,
        kind,
        through_call,
    }) = vm.forwarded_call(
        r.get(Register::from_raw(i.b)),
        r.get(Register::from_raw(i.c)),
        window,
    )
    else {
        return Err(bound_arguments_call_in_lane(cx, r, ip, i));
    };
    if through_call {
        note_forwarded_in_lane(vm, i, r.get(Register::from_raw(i.b)), callee);
    }
    if let Some(FunctionKind::Native(native)) = kind {
        if i.returns_from_frame() && !returning_call_admitted(cx) {
            return Err(Resumed::Exit(exit(cx, LaneExit::At((ip) as usize))));
        }
        let value = native_value_in_lane(cx, ip, i, native, callee, receiver, args);
        return Err(native_complete_in_lane(cx, ip, i, value));
    }
    if matches!(kind, Some(FunctionKind::User(..))) {
        remember_bound_call_in_lane(vm, r.get(Register::from_raw(i.b)));
    }
    Ok((callee, receiver, args))
}

/// The values a frame call passes its callee (`push_frame_call_in_lane`).
#[derive(Clone, Copy)]
pub(super) enum FrameCallArguments<'a> {
    /// The call window's values past its first `skip` (a forwarded call's own arguments),
    /// read again once the caller is a frame.
    Window(usize),
    /// Values the caller copied out, as an applied list's elements.
    List(&'a [Value]),
}

script_handler! {
    /// A `Call` of `Array.prototype.push` or `pop` on a dense array (`Vm::array_push_dense`,
    /// `Vm::array_pop_dense`), which completes without calling out or allocating cells, or
    /// of a string method that runs no guest code (`Vm::pure_string_method_call`), or of a
    /// native the running frame calls in place (`call_native_in_lane`); out of line, so script
    /// calls keep their code. Any other call takes the general path.
    #[inline(never)]
    pub(super) fn native_call_miss<>(cx, r, ip, i, view) {
        finish_row!(cx, r, ip, i, Carried::script_in(cx, view), resolve_native_call_miss(cx, r, ip, i));
    }
}

miss_projection! {
    /// `native_call_miss` of `Function.prototype.apply` or `Reflect.apply`: the applied
    /// function's activation where its list allows one (`apply_binding_in_lane` and `activate_passed_in_lane`), else the
    /// native's call. Apart, since the activation's result is a stack temporary of the
    /// handler that makes it, whose dispatch then is a call, not a sibling jump.
    #[inline(never)]
    pub(super) fn apply_call_miss<>(cx, r, ip, i, view) chain [
        resume apply_call_resumed(cx, r, ip, i, view)
    ]
}

/// `apply_call_miss` past its checks: the applied function's activation, else the native's call.
fn apply_call_resumed(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
) -> Resumed {
    let Some(FunctionKind::Native(native)) = (unsafe { vm(cx) })
        .function_record(r.get(Register::from_raw(i.b)))
        .map(FunctionRecord::kind)
    else {
        unreachable!("native_call_miss routes only a native apply here");
    };
    if let Some(bound) = apply_binding_in_lane(cx, (r, ip), i, native) {
        let activated = bound.map_or_else(
            |made| made,
            |call| activate_passed_in_lane(cx, r, ip, &call.target, call.values(), call.this),
        );
        return Resumed::of_activation(activated, Carried::script_in(cx, view));
    }
    native_call_value_in_lane(cx, r, ip, i, native).map_or_else(
        |resumed| resumed,
        |value| native_complete_in_lane(cx, ip, i, value),
    )
}

miss_projection! {
    /// A spread call (`CallArray`), whose window holds the argument array the spread built: the callee's
    /// activation with its elements, as an applied call's (`list_binding_in_lane`); any other call takes the
    /// general path. The general step would make the call through the VM's frame entry.
    #[inline(never)]
    pub(crate) fn call_array_miss<>(cx, r, ip, i, view) chain [
        let list = r.get(ImmediateLayout::call_window_base(i.imm()));
        let Some(length) = (unsafe { vm(cx) }).dense_list_length(list), else exit;
        let Some(bound) = list_binding_in_lane(cx, (r, ip), i, (r.get(Register::from_raw(i.b)), r.get(Register::from_raw(i.c))), list, Some(length)), else exit;
        resume Resumed::of_activation(bound.map_or_else(|made| made, |call| activate_passed_in_lane(cx, r, ip, &call.target, call.values(), call.this)), Carried::script_in(cx, view))
    ]
}

miss_projection! {
    /// A call of one spread (`CallSpread`), whose window holds the iterable: an intact array
    /// (`Vm::array_iteration_intact`) of present own data elements (`present_dense_elements`)
    /// passes them, which iterating it would yield and the activation copies, as a spread call's argument array
    /// (`list_binding_in_lane`); any other iterable takes the general path, which builds it.
    #[inline(never)]
    pub(crate) fn call_spread_miss<>(cx, r, ip, i, view) chain [
        resume call_spread_resumed(cx, r, ip, i, view)
    ]
}

/// `call_spread_miss` past its iterable: the elements passed in place where the linked callee takes
/// them, else the native's call, else the activation of the spread's array.
fn call_spread_resumed(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
) -> Resumed {
    let list = r.get(ImmediateLayout::call_window_base(i.imm()));
    let Some(length) = (unsafe { vm(cx) }).intact_spread_length(list) else {
        return spread_without_intact_iteration(cx, r, ip, i, list);
    };
    if let Some(resumed) = spread_linked_or_native(cx, r, ip, i, view, list, length) {
        return resumed;
    }
    spread_bound_in_lane(cx, r, ip, i, view, list, length)
}

/// `call_spread_resumed` where array iteration is not intact: the native's call over the list, else an exit.
fn spread_without_intact_iteration(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    list: Value,
) -> Resumed {
    if let Some(resumed) = list_calls::spread_set_native_call_in_lane(
        cx,
        ip,
        i,
        r.get(Register::from_raw(i.b)),
        r.get(Register::from_raw(i.c)),
        list,
    ) {
        return resumed;
    }
    Resumed::Exit(exit(cx, LaneExit::At((ip) as usize)))
}

/// `call_spread_resumed` where array iteration is intact: the elements passed in place to a linked
/// callee, else the native's call over them.
fn spread_linked_or_native(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
    list: Value,
    length: usize,
) -> Option<Resumed> {
    let mut decoded = [Value::UNDEFINED; INLINE_ARGUMENTS];
    let mut slot = None;
    if let Some(call) =
        spread_linked_binding_in_lane(cx, (r, ip), i, (list, length), &mut decoded, &mut slot)
        && let Some((registers, base)) = linked_step(cx, call)
    {
        return Some(Resumed::At(registers, base, Carried::script_in(cx, view)));
    }
    spread_native_call_in_lane(
        cx,
        ip,
        i,
        r.get(Register::from_raw(i.b)),
        r.get(Register::from_raw(i.c)),
        list,
    )
}

/// `call_spread_resumed` past a linked callee and a native: the list's binding activates its callee,
/// or exits where the list binds to none.
fn spread_bound_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
    list: Value,
    length: usize,
) -> Resumed {
    let Some(bound) = list_binding_in_lane(
        cx,
        (r, ip),
        i,
        (
            r.get(Register::from_raw(i.b)),
            r.get(Register::from_raw(i.c)),
        ),
        list,
        Some(length),
    ) else {
        return Resumed::Exit(exit(cx, LaneExit::At((ip) as usize)));
    };
    Resumed::of_activation(
        bound.map_or_else(
            |made| made,
            |call| activate_passed_in_lane(cx, r, ip, &call.target, call.values(), call.this),
        ),
        Carried::script_in(cx, view),
    )
}

miss_projection! {
    @raw
    /// `CallRest`: the spread of a rest parameter kept as a view. Its window holds the rest
    /// register; `undefined` there means the keeping activation's entry kept the values passed,
    /// which, while array iteration is intact, a linked callee takes in place
    /// (`passed_linked_binding_in_lane`) with no array made. Otherwise the rest array they make is
    /// put in the window and the call is `call_spread_miss`'s, an array spread as any.
    #[inline(never)]
    pub(super) fn call_rest_miss<>(cx, r, ip, i, view) chain [
        let Some(resumed) = call_rest_resumed(cx, r, ip, i, view), else sibling!(call_spread_miss);
        resume resumed
    ]
}

/// `call_rest_miss` past its window's rest register: the linked callee's activation over the values
/// the keeping activation kept, where array iteration is intact, else the rest array put in the window
/// (`None`, so the spread call takes it).
fn call_rest_resumed(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
) -> Option<Resumed> {
    let window = ImmediateLayout::call_window_base(i.imm());
    if r.get(window) != Value::UNDEFINED {
        return None;
    }
    let (argc, function) = unsafe { keeping_activation_in_lane(cx) }?;
    let vm = unsafe { vm(cx) };
    let body = unsafe { &*(*cx).code }.function(function as usize);
    let fixed = body.params - 1;
    let count = argc.saturating_sub(fixed);
    // SAFETY: the keeping activation keeps its `argc` values after its registers.
    let kept = unsafe {
        r.0.add(usize::from(body.registers) + usize::from(fixed))
            .cast_const()
    };
    let mut slot = None;
    if vm.fresh_array_iteration_intact()
        && let Some(call) =
            passed_linked_binding_in_lane(cx, (r, ip), i, (kept, count, count), &mut slot)
        && let Some((registers, base)) = linked_step(cx, call)
    {
        return Some(Resumed::At(registers, base, Carried::script_in(cx, view)));
    }
    let rest =
        vm.rest_parameter_array(unsafe { std::slice::from_raw_parts(kept, usize::from(count)) });
    r.set(window, rest);
    None
}
