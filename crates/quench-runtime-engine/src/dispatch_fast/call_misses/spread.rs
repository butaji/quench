//! Spread and rest calls: the argument list a call passes is an array, a spread of it, or the
//! rest parameter kept as a view, and each is activated in place when its callee takes it.

use super::*;
use quench_runtime::vm::call_arguments::INLINE_ARGUMENTS;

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
        passed_linked_binding_in_lane(cx, (r, ip), i, PassedValues::Spread(list, length, &mut decoded), &mut slot)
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
    pub(in crate::dispatch_fast) fn call_rest_miss<>(cx, r, ip, i, view) chain [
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
    let body = unsafe { &*(*cx).code }.function(function as usize);
    let fixed = body.params - 1;
    let count = argc.saturating_sub(fixed);
    // SAFETY: the keeping activation keeps its `argc` values after its registers.
    let values = unsafe {
        let kept = r.0.add(usize::from(body.registers) + usize::from(fixed));
        std::slice::from_raw_parts(kept, usize::from(count))
    };
    let mut slot = None;
    if unsafe { vm(cx) }.fresh_array_iteration_intact()
        && let Some(call) =
            passed_linked_binding_in_lane(cx, (r, ip), i, PassedValues::Window(values), &mut slot)
        && let Some((registers, base)) = linked_step(cx, call)
    {
        return Some(Resumed::At(registers, base, Carried::script_in(cx, view)));
    }
    let rest = unsafe { vm(cx) }.rest_parameter_array(values);
    r.set(window, rest);
    None
}
