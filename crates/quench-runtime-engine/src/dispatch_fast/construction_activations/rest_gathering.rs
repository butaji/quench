//! Rest-parameter activations: a rest body's activation gathers the values past its fixed parameters,
//! into the rest array or kept past its registers as a rest view.
use super::*;

/// The plain activation (`push_passed_in_lane`) of a rest body of the running program that keeps
/// nothing (`TARGET_GATHERS_KEEPING` clear), passed the `argc` values at `passed` (its window
/// of `r`, or the elements of the array a spread call passes): the fixed parameters copied as
/// any call's are, and the rest parameter's register the array of the values past them, read
/// in place, or `undefined` for a rest view that keeps the values after its registers.
#[inline(always)]
pub(crate) fn activate_gathering_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    passed: *const Value,
    argc: u16,
    this: Value,
) -> Result<(Registers, Ip), Ip> {
    let vm = unsafe { vm(cx) };
    // SAFETY: `ip` is a record of the running view.
    let returns = unsafe { (*ip).a } & quench_runtime::bytecode::RETURN_REGISTER != 0;
    if (returns && !returning_call_admitted(cx)) || vm.call_stack.with_scope_entered {
        return Err(exit(ip));
    }
    let view = target.forms & TARGET_REST_VIEW != 0;
    let room = usize::from(target.room) + if view { usize::from(argc) } else { 0 };
    if !quench_runtime::staged::call_keeping::concrete_admits_keeping(
        vm.lanes.lane_stack.activation_count(),
        vm.lanes.lane_stack.activation_limit.get(),
        vm.lanes.lane_stack.values.room(),
        room,
    ) {
        return Err(script_call_frame_in_lane(ip, room));
    }
    if view {
        return Ok(rest_view_activation_in_lane(
            cx, r, ip, target, passed, argc, this,
        ));
    }
    Ok(rest_array_activation_in_lane(
        cx, r, ip, target, passed, argc, this,
    ))
}

/// `activate_gathering_in_lane` of a rest view: every value passed after the registers is kept, as a
/// keeping activation keeps them, and the rest register holds `undefined` (`LaneFrame::rest_view`).
#[inline(never)]
fn rest_view_activation_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    passed: *const Value,
    argc: u16,
    this: Value,
) -> (Registers, Ip) {
    let vm = unsafe { vm(cx) };
    let fixed = target.params - 1;
    let callee_registers = fill_window_in_lane(vm, target, passed, argc.min(fixed));
    callee_registers.set(fixed, Value::UNDEFINED);
    keep_rest_view_values(
        vm,
        callee_registers,
        usize::from(target.registers),
        passed,
        argc,
    );
    enter_window_in_lane::<false, false>(
        cx,
        r,
        ip,
        target,
        callee_registers,
        argc,
        this,
        false,
        None,
        Some(target.registers),
    )
}

/// Keeps the `argc` values at `passed` past the `count` registers of the window `callee_registers`
/// (`keep_passed`), and makes them the top of the lane stack.
fn keep_rest_view_values(
    vm: &mut Vm,
    callee_registers: Registers,
    count: usize,
    passed: *const Value,
    argc: u16,
) {
    // SAFETY: the room `activate_gathering_in_lane` checked holds the kept values past the window.
    unsafe {
        quench_runtime::staged::call_keeping::keep_passed(
            &mut quench_runtime::staged::Concrete::new(std::ptr::null()),
            callee_registers.0.add(count).expose_provenance() as u64,
            passed.expose_provenance() as u64,
            argc,
        );
        vm.lanes.lane_stack.values.set_top(
            callee_registers
                .0
                .add(count + usize::from(argc) + lane_values::CONTEXT),
        );
    }
}

/// `activate_gathering_in_lane` of a rest array: the rest parameter's register holds the array of the
/// values past the fixed parameters, read in place.
#[inline]
fn rest_array_activation_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    passed: *const Value,
    argc: u16,
    this: Value,
) -> (Registers, Ip) {
    let vm = unsafe { vm(cx) };
    let fixed = target.params - 1;
    // The entry, which callers read in place, is copied before the rest array allocates.
    let target = &{ *target };
    let rest = vm.rest_parameter_array(unsafe {
        std::slice::from_raw_parts(
            passed.add(usize::from(fixed.min(argc))),
            usize::from(argc.saturating_sub(fixed)),
        )
    });
    let callee_registers = fill_window_in_lane(vm, target, passed, argc.min(fixed));
    callee_registers.set(fixed, rest);
    enter_window_in_lane::<false, false>(
        cx,
        r,
        ip,
        target,
        callee_registers,
        argc.min(target.params),
        this,
        false,
        None,
        None,
    )
}
