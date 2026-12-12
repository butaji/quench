//! Calls whose arguments come from a list: applied calls and spread calls.
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::vm::call_arguments::INLINE_ARGUMENTS;

/// The argument list of a `Reflect.apply`-style call, its third argument (`apply_binding_in_lane`).
const ARRAYLIKE_ARGUMENT: usize = 2;
use super::*;

/// The values a listed call passes: copied out of the list (a forwarded or frame call may change it),
/// or the list's first `.1` elements, held where the heap keeps them.
pub(crate) enum Listed<'a> {
    Copied(smallvec::SmallVec<[Value; INLINE_ARGUMENTS]>),
    Held(std::borrow::Cow<'a, [Value]>, usize),
}

/// The activation a listed call binds: `target`'s, with receiver `this` and the listed values
/// (`activate_passed_in_lane`).
pub(crate) struct ListedActivation<'a> {
    pub(crate) target: ScriptCallTarget,
    values: Listed<'a>,
    pub(crate) this: Value,
}

impl ListedActivation<'_> {
    pub(crate) fn values(&self) -> &[Value] {
        match &self.values {
            Listed::Copied(values) => values,
            Listed::Held(held, length) => &held[..*length],
        }
    }
}

/// A listed call's binding: its activation, or the outcome of a call its binding made instead (a
/// frame call, or a leave).
pub(crate) type ListedCall<'a> = Result<ListedActivation<'a>, Result<(Registers, Ip), Ip>>;

/// `f.apply(thisArg, list)` (`native` `FunctionApply`, `f` the receiver) or
/// `Reflect.apply(f, thisArg, list)` (`ReflectApply`) of a frameless `f` and a list that is a
/// dense array without holes, or absent for `apply`: the binding of `f`'s activation with the
/// list's elements, which CreateListFromArrayLike reads as its own data elements and the
/// activation copies before anything runs. `None` for any other call, which the native makes.
#[inline(never)]
pub(crate) fn apply_binding_in_lane<'a>(
    cx: *mut LaneContext,
    (r, ip): (Registers, Ip),
    i: &LaneInstruction,
    native: Native,
) -> Option<ListedCall<'a>> {
    // SAFETY: the call's window is registers of the running function.
    let args = unsafe { call_window_in_lane(r, i) };
    let argument = |index: usize| args.get(index).copied().unwrap_or(Value::UNDEFINED);
    let (callee, receiver, list) = match native {
        Native::FunctionApply => (r.get(i.c), argument(0), argument(1)),
        _ => (argument(0), argument(1), *args.get(ARRAYLIKE_ARGUMENT)?),
    };
    let absent = native == Native::FunctionApply && (list.is_undefined() || list.is_null());
    let listed = if absent {
        None
    } else {
        Some(unsafe { vm(cx) }.dense_list_length(list)?)
    };
    list_binding_in_lane(cx, (r, ip), i, (callee, receiver), list, listed)
}

/// The binding of `callee`'s activation with `receiver` and the elements of `list`, a dense
/// array without holes whose first `listed` stored elements are the arguments
/// (`Vm::dense_list_length`; none when `None`), for an applied call or a spread call
/// (`CallArray`), whose argument array the call's spread evaluation built; `None` for any other list.
#[inline(never)]
pub(crate) fn list_binding_in_lane<'a>(
    cx: *mut LaneContext,
    (r, ip): (Registers, Ip),
    i: &LaneInstruction,
    (callee, receiver): (Value, Value),
    list: Value,
    listed: Option<usize>,
) -> Option<ListedCall<'a>> {
    let vm = unsafe { vm(cx) };
    let length = listed.unwrap_or(0);
    if forwards_list(vm, callee) {
        let elements = listed_arguments(vm, list, length);
        return forwarded_list_binding_in_lane(cx, (r, ip), i, (callee, receiver), elements);
    }
    // The site's memo slot links the callee's target (`forwarded_target_in_lane`).
    let mut resolved = None;
    let Some(target) = forwarded_target_in_lane(cx, ip, callee, length, &mut resolved).copied()
    else {
        let elements = listed_arguments(vm, list, length);
        return Some(Err(Err(frame_list_call_in_lane(
            cx,
            (r, ip),
            i,
            (callee, receiver),
            &elements,
        ))));
    };
    resolved_list_binding_in_lane(cx, ip, target, receiver, list, listed)
}

/// Whether `callee` forwards the list it is applied to: a bound function or `Function.prototype.call`,
/// which `Vm::forwarded_call` names the function of.
fn forwards_list(vm: &Vm, callee: Value) -> bool {
    matches!(
        vm.function_record(callee),
        Some(FunctionRecord {
            kind: FunctionKind::Native(Native::FunctionBoundCall | Native::FunctionCall),
            ..
        })
    )
}

/// The first `length` elements of the dense array `list`, copied out: a forwarded or a frame call
/// may change the list, so its elements are read before the callee runs.
fn listed_arguments(
    vm: &Vm,
    list: Value,
    length: usize,
) -> smallvec::SmallVec<[Value; INLINE_ARGUMENTS]> {
    vm.heap_reads()
        .array_elements(list)
        .map_or_else(smallvec::SmallVec::new, |elements| {
            elements.range(0..length).collect()
        })
}

/// The frame call of `callee` with `receiver` and the listed `elements` (`passed_frame_call_in_lane`),
/// as the general loop makes it.
fn frame_list_call_in_lane(
    cx: *mut LaneContext,
    (r, ip): (Registers, Ip),
    i: &LaneInstruction,
    (callee, receiver): (Value, Value),
    elements: &[Value],
) -> Ip {
    passed_frame_call_in_lane(
        cx,
        r,
        ip,
        i,
        callee,
        receiver,
        FrameCallArguments::List(elements),
    )
    .into_loop()
}

/// `list_binding_in_lane` of a list-forwarding callee (`forwards_list`) over its `elements`.
fn forwarded_list_binding_in_lane<'a>(
    cx: *mut LaneContext,
    (r, ip): (Registers, Ip),
    i: &LaneInstruction,
    (callee, receiver): (Value, Value),
    elements: smallvec::SmallVec<[Value; INLINE_ARGUMENTS]>,
) -> Option<ListedCall<'a>> {
    use super::function::Forwarded;
    let vm = unsafe { vm(cx) };
    let Forwarded {
        callee: target,
        receiver,
        args,
        kind,
        ..
    } = vm.forwarded_call(callee, receiver, elements)?;
    if !matches!(kind, Some(FunctionKind::User(..))) {
        return None;
    }
    let Some(activated) = passed_target_in_lane(cx, target, args.len()) else {
        return Some(Err(Err(frame_list_call_in_lane(
            cx,
            (r, ip),
            i,
            (target, receiver),
            &args,
        ))));
    };
    let Some(this) = call_this_in_lane(vm, &activated, receiver) else {
        return Some(Err(Err(exit(ip))));
    };
    Some(Ok(ListedActivation {
        target: activated,
        values: Listed::Copied(args),
        this,
    }))
}

/// `list_binding_in_lane` of the resolved callee `target`: its activation with `receiver` and the
/// first `listed` elements of `list`, read after the resolution, which runs no guest code but may allocate.
fn resolved_list_binding_in_lane<'a>(
    cx: *mut LaneContext,
    ip: Ip,
    target: ScriptCallTarget,
    receiver: Value,
    list: Value,
    listed: Option<usize>,
) -> Option<ListedCall<'a>> {
    let vm = unsafe { vm(cx) };
    let Some(this) = call_this_in_lane(vm, &target, receiver) else {
        return Some(Err(Err(exit(ip))));
    };
    let values = match listed {
        Some(length) => Listed::Held(vm.heap_reads().array_elements(list)?.values_cow(), length),
        None => Listed::Held(std::borrow::Cow::Borrowed(&[][..]), 0),
    };
    Some(Ok(ListedActivation {
        target,
        values,
        this,
    }))
}

/// `call_spread_miss` of a native other than a forwarding one or `eval`: the native's call
/// in place with the array's elements, copied out first, as a forwarded call passes its
/// values (`native_value_in_lane`). A lane call record carries no eval flag (`call_fits_in_lane`),
/// so one whose result is unused (`ImmediateLayout::call_result_used_in_lane`) is made too: the
/// value goes to its dead register. `None` for any other callee.
#[inline(never)]
pub(crate) fn spread_native_call_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    i: &LaneInstruction,
    callee: Value,
    receiver: Value,
    list: Value,
) -> Option<Resumed> {
    let vm = unsafe { vm(cx) };
    let native = spread_native_in_lane(vm, callee)?;
    let args = vm
        .heap_reads()
        .array_elements(list)?
        .iter()
        .collect::<smallvec::SmallVec<[Value; INLINE_ARGUMENTS]>>();
    if let Some(value) = in_place_lane_native(cx, native, callee, receiver, &args) {
        return Some(native_complete_in_lane(cx, ip, i, Some(value)));
    }
    if i.a & quench_runtime::bytecode::RETURN_REGISTER != 0 && !returning_call_admitted(cx) {
        return Some(Resumed::Exit(exit(ip)));
    }
    let value = non_in_place_native_value_in_lane(cx, ip, i, native, callee, receiver, &args);
    Some(native_complete_in_lane(cx, ip, i, value))
}

/// The native `spread_native_call_in_lane` calls in place: any but a forwarding one or `eval`.
#[inline(always)]
fn spread_native_in_lane(vm: &Vm, callee: Value) -> Option<Native> {
    let FunctionKind::Native(native) = vm.function_record(callee)?.kind else {
        return None;
    };
    (!matches!(
        native,
        Native::FunctionCall
            | Native::FunctionBoundCall
            | Native::FunctionApply
            | Native::ReflectApply
            | Native::Eval
    ))
    .then_some(native)
}

/// `spread_native_call_in_lane` of a spread of a Set that iterates intact
/// (`Vm::intact_iteration_kind`), as Vue's effect trigger spreads a dependency's Set into
/// `push`: its live values, which iterating it yields and no step's code can change, copied
/// out first. `None` for any other spread or callee, which the general path makes.
#[inline(never)]
pub(crate) fn spread_set_native_call_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    i: &LaneInstruction,
    callee: Value,
    receiver: Value,
    list: Value,
) -> Option<Resumed> {
    let vm = unsafe { vm(cx) };
    if !vm.heap_reads().is_set(list) {
        return None;
    }
    let native = spread_native_in_lane(vm, callee)?;
    if vm.intact_iteration_kind(list) != Some(quench_runtime::vm::iterators::IterationSource::Set) {
        return None;
    }
    if i.a & quench_runtime::bytecode::RETURN_REGISTER != 0 && !returning_call_admitted(cx) {
        return Some(Resumed::Exit(exit(ip)));
    }
    let args: smallvec::SmallVec<[Value; INLINE_ARGUMENTS]> =
        vm.heap_reads().set_entries(list)?.iter().collect();
    let value = native_value_in_lane(cx, ip, i, native, callee, receiver, &args);
    Some(native_complete_in_lane(cx, ip, i, value))
}
