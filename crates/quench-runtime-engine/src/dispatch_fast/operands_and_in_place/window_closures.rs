//! dispatch_fast: the window closures a lane makes over its running environment (`window_closure_into`).
use super::*;
use crate::dispatch_fast::lane_frames::ActivationView;

/// `ScopeReads::closure` of a window whose names do not resolve through its scope
/// (`FLAG_WINDOW_CLOSURE`): the closure over the running environment, as `window_closure_value_in_lane` makes it.
///
/// # Safety
/// As `lane_frame::ScopeReads`: `cx` is the running lane's context, `r` its register file.
pub(in crate::dispatch_fast) unsafe fn window_closure_into(
    cx: *mut LaneContext,
    r: Registers,
    _ip: Ip,
    function: u32,
    registers: Register,
) -> Option<Value> {
    if unsafe { (*cx).registers }.env().is_deleted() {
        return closure_value_of_in_lane(cx, function);
    }
    window_closure_value_in_lane(cx, r, function, registers)
}

/// `window_closure_into`'s closure of `function` over the running environment
/// activation's environment, whose window starts at register `registers`. Out of line, as
/// `compiled_new_object`: making the closure takes stack temporaries.
#[inline(never)]
pub(in crate::dispatch_fast) fn window_closure_value_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    function: u32,
    registers: Register,
) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    // The innermost read where it is: a plain header's eval record is its side record's
    // (one-frame-one-call.md F4 (3)).
    let activation = vm.lane_stack.top_frame()?;
    let owner = activation.function();
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let parent = unsafe { (*cx).registers }.env();
    if let Some(value) = unwindowed_closure(vm, cx, code, function, owner) {
        return value;
    }
    // SAFETY: the running environment activation's window, whose function is the
    // innermost activation's and whose environment's parent is the context's.
    let window =
        |vm: &mut Vm| unsafe { activation_window(vm, cx, r, registers, activation, code, parent) };
    let value = closure_over_window(vm, cx, code, function, owner, parent, window);
    note_allocation(vm);
    value
}

/// The closure of `function` over the window `window` makes, from its recorded template where it has one
/// (`window_closure_value_in_lane`); the `parent` environment and `owner` are the activation's.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn closure_over_window(
    vm: &mut Vm,
    cx: *mut LaneContext,
    code: &ResidualProgram,
    function: u32,
    owner: u32,
    parent: Value,
    window: impl FnOnce(&mut Vm) -> Value,
) -> Option<Value> {
    match vm.closure_template_in_lane(function) {
        // A recorded closure is made from its template once: over another environment where
        // it reads nothing of this activation's (`Vm::maker_free_environment`), so the
        // activation needs none of its own for it, else over the activation's. A template
        // bypasses `Vm::closure`'s recording, so a closure that must be findable is recorded here.
        Some(template) => {
            let env = match vm.maker_free_environment(&template, parent, owner) {
                Some(env) => env,
                None => window(vm),
            };
            let value = vm.closure_of_template(template, env);
            // SAFETY: the context's program outlives the lane run.
            vm.record_lane_closure(code, unsafe { (*cx).program }, function, value);
            Some(value)
        }
        None => {
            let environment = window(vm);
            vm.closure_value(code, function, environment).ok()
        }
    }
}

/// The closure of `function` that makes no window, `Some` of its value: none for a module's hoisted
/// declaration, which the interpreter returns, and the closure over no environment for a function that
/// reads nothing of its environment. `None` for any closure that takes its window.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn unwindowed_closure(
    vm: &mut Vm,
    cx: *mut LaneContext,
    code: &ResidualProgram,
    function: u32,
    owner: u32,
) -> Option<Option<Value>> {
    // A module's hoisted declaration is its instance's closure, which the interpreter returns.
    if owner == quench_runtime::vm::ROOT_FUNCTION_ID
        && vm.is_module_function(unsafe { (*cx).program }, function)
    {
        return Some(None);
    }
    // A closure that reads nothing of its environment takes none, so the window is not made.
    if !code.closure_takes_no_environment(function) {
        return None;
    }
    let value = vm.closure_value(code, function, Value::NULL).ok();
    note_allocation(vm);
    Some(value)
}

/// The window of the running environment activation `activation`, whose window starts `registers` into the
/// register file `r`, over the environment `parent` (`window_environment`).
///
/// # Safety
/// `cx` is the running lane's context and `r` its register file, which the activation's window lies in.
unsafe fn activation_window(
    vm: &mut Vm,
    cx: *mut LaneContext,
    r: Registers,
    registers: Register,
    activation: ActivationView,
    code: &ResidualProgram,
    parent: Value,
) -> Value {
    let owner = activation.function();
    let bindings = activation.take_record_bindings();
    unsafe {
        window_environment(
            vm,
            code,
            r.0.add(registers.index()),
            owner,
            parent,
            (*cx).program,
            r.this(),
            Some(bindings),
        )
    }
}
