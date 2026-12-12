//! Call misses: the slow paths of function, native and spread calls.

use quench_runtime::vm::call_arguments::INLINE_ARGUMENTS;
use super::*;
use quench_runtime::staged::Concrete;
use quench_runtime::staged::call_activation::{step_activation_of, step_entry_of};

/// The staged activation of a linked call's binding (`passed_linked_binding_in_lane`): a plain
/// push's entry, or a gathering window's activation. `None` where the window declines.
#[inline(always)]
fn linked_step(call: LinkedCall<'_>) -> Option<(Registers, Ip)> {
    let stage = &mut Concrete::new(std::ptr::null());
    match call {
        LinkedCall::Plain(mut entry, argc) => Some(step_entry_of(stage, &mut entry, (argc, ()))),
        LinkedCall::Window(mut call) => step_activation_of(stage, &mut call, ()).ok(),
    }
}

script_handler! {
    /// `new Array(...values)` of an intrinsic `Array`, which allocates without running guest
    /// code: the array of the values passed, or for one Number argument the array of that
    /// length (`Vm::array_of_length`), with the callee's own `prototype`. An invalid length,
    /// and any other construction, take the general path.
    #[inline(never)]
    pub(super) fn native_construct_miss<>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        let callee = r.get(i.b);
        let returns = i.a & quench_runtime::bytecode::RETURN_REGISTER != 0;
        match vm.function_record(callee) {
            Some(FunctionRecord { kind: FunctionKind::User(..), .. }) => {
                if let Some(parent) = super_forwarded_parent_in_lane(vm, callee) {
                    resume!(cx, construct_forwarded_parent_in_lane(cx, r, ip, i, callee, parent));
                }
                if let Some(this) = super_construction(cx, r, i, callee) {
                    // Allocating the receiver can make a collection due.
                    note_allocation(vm);
                    if returns {
                        resume!(cx, return_constructed_in_lane(cx, ip, this))
                    }
                    r.set(i.a, this);
                    next!(cx, r, following(ip), Carried::script_in(cx, view))
                }
                return frame_construct_in_lane(cx, r, ip, i);
            }
            Some(FunctionRecord { kind: FunctionKind::Native(native), .. })
                if native.constructs_from_lane() && !returns =>
            {
                let argc = usize::from(ImmediateLayout::argument_count(i.imm()));
                // SAFETY: the construction's window is registers of the running function.
                let args = unsafe { std::slice::from_raw_parts(r.0.add(usize::from(i.c)), argc) };
                // The construction ran from the innermost frame, whose registers are the lane's.
                resume!(cx, native_complete_in_lane(cx, ip, i, construct_native_in_lane(cx, ip, callee, callee, args)))
            }
            _ => {}
        }
        if returns && !vm.lane_stack.has_frames() {
            return exit(ip);
        }
        let argc = usize::from(ImmediateLayout::argument_count(i.imm()));
        // SAFETY: the construction's window is registers of the running function.
        let args = unsafe { std::slice::from_raw_parts(r.0.add(usize::from(i.c)), argc) };
        let Some(array) = vm.intrinsic_array_construction(callee, args) else {
            return exit(ip);
        };
        note_allocation(vm);
        resume!(cx, native_complete_in_lane(cx, ip, i, Some(array)))
    }
}

script_handler! {
    /// A call that forwards without an observable step of its own (`Vm::forwarded_call`):
    /// `f.call(thisArg, ...args)`, a bound function without bound arguments, or an
    /// uncurried builtin (`uncurryThis(f)(thisArg, ...args)`). A frameless target's
    /// activation is the one `script_call_prove_miss` makes, and a native runs as
    /// `native_call_miss` runs it, with the forwarded receiver and arguments. Any other
    /// takes the general path.
    #[inline(never)]
    pub(super) fn function_call_miss<>(cx, r, ip, i, view) {
        // SAFETY: the call's window is registers of the running function, which the
        // activation or native call copies before anything can move them.
        let window = unsafe { call_window_in_lane(r, i) };
        let (callee, receiver, args) = match forwarded_callee_in_lane(cx, r, ip, i, window) {
            Ok(forwarded) => forwarded,
            Err(resumed) => resume!(cx, resumed),
        };
        let mut resolved = None;
        let (target, this) = match forwarded_binding_in_lane(cx, (r, ip), i, (callee, receiver), args, &mut resolved) {
            Ok(bound) => bound,
            Err(resumed) => resume!(cx, resumed),
        };
        match activate_passed_in_lane(cx, r, ip, target, args, this) {
            Ok((registers, base)) => next!(cx, registers, base, Carried::script(cx)),
            Err(next) => next,
        }
    }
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
    let linked = vm.script_call_holds(link, r.get(i.c))
        && matches!(
            vm.function_record(r.get(i.b)),
            Some(FunctionRecord {
                kind: FunctionKind::Native(Native::FunctionCall),
                ..
            })
        );
    if !linked {
        return None;
    }
    if unsafe { (*cx).tiers_run } {
        note_forwarded_in_lane(vm, i, r.get(i.b), r.get(i.c));
    }
    let (receiver, args) = window
        .split_first()
        .map_or((Value::UNDEFINED, &[][..]), |(first, rest)| (*first, rest));
    Some(Ok((r.get(i.c), receiver, args)))
}

/// The bound function the lane last called (`LaneStack::callees.bound_call`), its words read once:
/// with bound arguments, their call; without, and with tiers off, its target where the site linked it.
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
    if bound != r.get(i.b) {
        return None;
    }
    if !list.is_undefined() {
        return Some(Err(bound_arguments_call_in_lane(cx, r, ip, i)));
    }
    (vm.script_call_holds(link, target) && !unsafe { (*cx).tiers_run })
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
    }) = vm.forwarded_call(r.get(i.b), r.get(i.c), window)
    else {
        return Err(bound_arguments_call_in_lane(cx, r, ip, i));
    };
    if through_call && unsafe { (*cx).tiers_run } {
        note_forwarded_in_lane(vm, i, r.get(i.b), callee);
    }
    if let Some(FunctionKind::Native(native)) = kind {
        if let Some(value) = in_place_lane_native(cx, native, callee, receiver, args) {
            return Err(native_complete_in_lane(cx, ip, i, Some(value)));
        }
        if i.a & quench_runtime::bytecode::RETURN_REGISTER != 0 && !returning_call_admitted(cx) {
            return Err(Resumed::Exit(exit(ip)));
        }
        let value = non_in_place_native_value_in_lane(cx, ip, i, native, callee, receiver, args);
        return Err(native_complete_in_lane(cx, ip, i, value));
    }
    if matches!(kind, Some(FunctionKind::User(..))) {
        remember_bound_call_in_lane(vm, r.get(i.b));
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
        let vm = unsafe { vm(cx) };
        // The callee's kind, read once: a call changes no function record before it runs.
        let native = match vm.function_record(r.get(i.b)) {
            Some(FunctionRecord {
                kind: FunctionKind::Native(native),
                ..
            }) => *native,
            // A script callee runs by the frame call row.
            _ => match frame_call_row(cx, i) {
                Some(row) => sibling!(cx, row.dispatch(), r, ip, Carried::script_in(cx, view)),
                None => return exit(ip),
            },
        };
        if matches!(native, Native::FunctionCall | Native::FunctionBoundCall) {
            sibling!(cx, function_call_miss, r, ip, Carried::script_in(cx, view))
        }
        if matches!(native, Native::FunctionApply | Native::ReflectApply) {
            sibling!(cx, apply_call_miss, r, ip, Carried::script_in(cx, view))
        }
        if native == Native::ReflectGet {
            sibling!(cx, reflect_get_call_handler().dispatch(), r, ip, Carried::script_in(cx, view))
        }
        if native == Native::AsyncGeneratorNext
            && let Some(resumed) = async_requests::async_generator_next_in_lane(cx, r, ip, i)
        {
            resume!(cx, resumed)
        }
        if native == Native::AsyncGeneratorThrow
            && let Some(resumed) = async_requests::async_generator_throw_in_lane(cx, r, ip, i)
        {
            resume!(cx, resumed)
        }
        if native == Native::WasmExportedFunction
            && let Some(resumed) = lane_wasm_export_frame(cx, r, ip, i)
        {
            resume!(cx, resumed)
        }
        resume!(cx, native_call_value_in_lane(cx, r, ip, i, native).map_or_else(|resumed| resumed, |value| native_complete_in_lane(cx, ip, i, value)))
    }
}

script_handler! {
    /// `native_call_miss` of `Function.prototype.apply` or `Reflect.apply`: the applied
    /// function's activation where its list allows one (`apply_binding_in_lane` and `activate_passed_in_lane`), else the
    /// native's call. Apart, since the activation's result is a stack temporary of the
    /// handler that makes it, whose dispatch then is a call, not a sibling jump.
    #[inline(never)]
    pub(super) fn apply_call_miss<>(cx, r, ip, i, view) {
        let Some(FunctionRecord { kind: FunctionKind::Native(native), .. }) =
            (unsafe { vm(cx) }).function_record(r.get(i.b))
        else {
            unreachable!("native_call_miss routes only a native apply here");
        };
        let native = *native;
        if let Some(bound) = apply_binding_in_lane(cx, (r, ip), i, native) {
            return match bound.map_or_else(|made| made, |call| activate_passed_in_lane(cx, r, ip, &call.target, call.values(), call.this)) {
                Ok((registers, base)) => next!(cx, registers, base, Carried::script_in(cx, view)),
                Err(next) => next,
            };
        }
        resume!(cx, native_call_value_in_lane(cx, r, ip, i, native).map_or_else(|resumed| resumed, |value| native_complete_in_lane(cx, ip, i, value)))
    }
}

script_handler! {
    /// A spread call (`CallArray`), whose window holds the argument array the spread built: the callee's
    /// activation with its elements, as an applied call's (`list_binding_in_lane`); any other call takes the
    /// general path. The general step would make the call through the VM's frame entry.
    #[inline(never)]
    pub(crate) fn call_array_miss<>(cx, r, ip, i, view) {
        let list = r.get(ImmediateLayout::call_window_base(i.imm()));
        let Some(length) = (unsafe { vm(cx) }).dense_list_length(list) else {
            return exit(ip);
        };
        if let Some(resumed) =
            list_calls::spread_native_call_in_lane(cx, ip, i, r.get(i.b), r.get(i.c), list)
        {
            resume!(cx, resumed)
        }
        let Some(bound) = list_binding_in_lane(cx, (r, ip), i, (r.get(i.b), r.get(i.c)), list, Some(length)) else {
            return exit(ip);
        };
        match bound.map_or_else(|made| made, |call| activate_passed_in_lane(cx, r, ip, &call.target, call.values(), call.this)) {
            Ok((registers, base)) => next!(cx, registers, base, Carried::script_in(cx, view)),
            Err(next) => next,
        }
    }
}

script_handler! {
    /// A call of one spread (`CallSpread`), whose window holds the iterable: an intact array
    /// (`Vm::array_iteration_intact`) of present own data elements (`present_dense_elements`)
    /// passes them, which iterating it would yield and the activation copies, as a spread call's argument array
    /// (`list_binding_in_lane`); any other iterable takes the general path, which builds it.
    #[inline(never)]
    pub(crate) fn call_spread_miss<>(cx, r, ip, i, view) {
        let list = r.get(ImmediateLayout::call_window_base(i.imm()));
        let Some(length) = (unsafe { vm(cx) }).intact_spread_length(list) else {
            if let Some(resumed) = list_calls::spread_set_native_call_in_lane(cx, ip, i, r.get(i.b), r.get(i.c), list) {
                resume!(cx, resumed)
            }
            return exit(ip);
        };
        let (mut decoded, mut slot) = ([Value::UNDEFINED; INLINE_ARGUMENTS], None);
        if let Some(call) = spread_linked_binding_in_lane(cx, (r, ip), i, (list, length), &mut decoded, &mut slot)
            && let Some((registers, base)) = linked_step(call)
        {
            next!(cx, registers, base, Carried::script_in(cx, view))
        }
        if let Some(resumed) = spread_native_call_in_lane(cx, ip, i, r.get(i.b), r.get(i.c), list) {
            resume!(cx, resumed)
        }
        let Some(bound) = list_binding_in_lane(cx, (r, ip), i, (r.get(i.b), r.get(i.c)), list, Some(length)) else {
            return exit(ip);
        };
        match bound.map_or_else(|made| made, |call| activate_passed_in_lane(cx, r, ip, &call.target, call.values(), call.this)) {
            Ok((registers, base)) => next!(cx, registers, base, Carried::script_in(cx, view)),
            Err(next) => next,
        }
    }
}


script_handler! {
    /// `CallRest`: the spread of a rest parameter kept as a view. Its window holds the rest
    /// register; `undefined` there means the keeping activation's entry kept the values passed,
    /// which, while array iteration is intact, a linked callee takes in place
    /// (`passed_linked_binding_in_lane`) with no array made. Otherwise the rest array they make is
    /// put in the window and the call is `call_spread_miss`'s, an array spread as any.
    #[inline(never)]
    pub(super) fn call_rest_miss<>(cx, r, ip, i, view) {
        let window = ImmediateLayout::call_window_base(i.imm());
        if r.get(window) == Value::UNDEFINED
            && let Some((argc, function)) = unsafe { keeping_activation_in_lane(cx) }
        {
            let vm = unsafe { vm(cx) };
            let body = unsafe { &*(*cx).code }.function(function as usize);
            let fixed = body.params - 1;
            let count = argc.saturating_sub(fixed);
            // SAFETY: the keeping activation keeps its `argc` values after its registers.
            let kept = unsafe { r.0.add(usize::from(body.registers) + usize::from(fixed)).cast_const() };
            let mut slot = None;
            if vm.fresh_array_iteration_intact()
                && let Some(call) = passed_linked_binding_in_lane(cx, (r, ip), i, (kept, count, count), &mut slot)
                && let Some((registers, base)) = linked_step(call)
            {
                next!(cx, registers, base, Carried::script_in(cx, view))
            }
            let rest = vm.rest_parameter_array(unsafe { std::slice::from_raw_parts(kept, usize::from(count)) });
            r.set(window, rest);
        }
        sibling!(cx, call_spread_miss, r, ip, view)
    }
}
