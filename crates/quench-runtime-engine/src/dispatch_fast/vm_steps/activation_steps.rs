//! The steps of a lane body whose record needs a frame or the activation's window: a step that makes
//! the activations frames (`frames_step_in`), a local, capture or name step over the window (`owner_step_in`,
//! `owner_record_step`), and the dispatch between those and the value steps (`activation_step_in`).
use super::*;

/// The record `record` at `call_pc`, a step that needs the frame its function runs in (`Op::steps_in_body`: the scope,
/// name, field, literal and class steps, and a call form that binds `this` or runs `eval`), of an activation that has
/// none (a native callee, a lane callee): the lane's activations become the frames the interpreter would have run
/// (`Vm::materialize_deferred_lane`), the step is made on the innermost as the general loop makes it, and the body
/// leaves for the general path past the record (`LANE_CALL_LEFT`), which resumes in those frames. A record that returned
/// its result is returned from its frame there (`frame_return`), and an error the step raised is stashed for
/// the general path to raise at the record (`in_place_in_lane`). `LANE_CALL_MISSED` where the record is no such step.
///
/// # Safety
/// As `body_general_step`; `record` is the record at `call_pc` of the innermost activation's function.
unsafe fn frames_step_in(cx: *mut LaneContext, call_pc: u64, record: WideInstruction) -> u64 {
    use crate::compiled::LANE_CALL_MISSED;
    let instruction = record.without_return();
    if !(instruction.op().steps_in_body() || instruction.op().makes_script_call()) {
        return LANE_CALL_MISSED;
    }
    let (base, pc) = unsafe { ((*cx).base, call_pc as usize) };
    let ip = unsafe { base.add(pc) };
    let made = in_place_in_lane(cx, ip, |vm, code| {
        vm.materialize_deferred_lane();
        let frame = vm.frames.len() - 1;
        vm.frames[frame].pc = pc;
        vm.frames[frame].pc_is_resume = false;
        let mut next = pc + 1;
        vm.step(code, frame, instruction, &mut next, false)?;
        Ok((
            next,
            record
                .returns_from_frame()
                .then(|| vm.read(frame, instruction.result_register())),
        ))
    });
    let resume = match made {
        Some((_, Some(value))) => frame_return(unsafe { vm(cx) }, ip, value),
        Some((next, None)) => exit(cx, LaneExit::At((unsafe { base.add(next) }) as usize)),
        None => exit(cx, LaneExit::At((ip) as usize)),
    };
    left_at(cx, resume, Value::UNDEFINED)
}

/// The status of a step whose operation raised at the record `ip` (`in_place_in_lane`), made over the
/// registers `before`: `LANE_CALL_MISSED`, the body leaving at the record, where the activation it ran in is
/// still the lane's; else the raise made the activations frames, native frames of callees a body or region
/// entered included, and the body leaves for the innermost frame's record (`LANE_CALL_LEFT`), which runs it
/// again from there. A leave at the record of an activation that is no longer the lane's would resume its
/// PC in the caller's records.
#[unsafe(export_name = "quench_lane_raised_step_status")]
pub(crate) fn raised_step_status(cx: *mut LaneContext, before: Registers, ip: Ip) -> u64 {
    // SAFETY: the running lane's context.
    if unsafe { (*cx).registers }.0 == before.0 {
        return crate::compiled::LANE_CALL_MISSED;
    }
    // SAFETY: as above.
    left_at(cx, ip, Value::UNDEFINED)
}
const _: [fn(*mut LaneContext, Registers, Ip) -> u64; 2] = [raised_step_status, crate::compiled::lane_interface::raised_step_status];

/// The record `record` at `call_pc` (`Op::steps_on_owner`: a local, capture or name step) of an activation that
/// has no frame, made over the activation's window as the general loop makes it over a frame (`Vm::owner_step` over the
/// running window, `Vm::running_owner`): `LANE_CALL_COMPLETED` with its effects in the window, so the body goes on
/// in place. Guest code the step ran (a getter or a proxy trap of a `with` object or the global object) made the
/// activations frames, which finish the step: the body leaves for the general path past the record
/// (`LANE_CALL_LEFT`), as `frames_step_in` does. `LANE_CALL_MISSED` where it raised: the error is stashed for
/// the general path to raise at the record (`in_place_in_lane`).
///
/// # Safety
/// As `frames_step_in`.
unsafe fn owner_step_in(cx: *mut LaneContext, call_pc: u64, record: WideInstruction) -> u64 {
    use crate::compiled::{LANE_CALL_COMPLETED, LANE_CALL_MISSED};
    let instruction = record.without_return();
    let (base, pc) = unsafe { ((*cx).base, call_pc as usize) };
    let ip = unsafe { base.add(pc) };
    let made = in_place_in_lane(cx, ip, |vm, code| {
        let owner = vm.running_owner();
        vm.owner_step(code, owner, instruction, pc + 1)?;
        // The activations stayed the lane's while the step made no frame of them.
        Ok(vm.lane.deferred.is_none().then(|| {
            record
                .returns_from_frame()
                .then(|| vm.read(vm.frames.len() - 1, instruction.result_register()))
        }))
    });
    match made {
        None => LANE_CALL_MISSED,
        Some(None) => LANE_CALL_COMPLETED,
        Some(Some(returned)) => {
            let resume = match returned {
                Some(value) => frame_return(unsafe { vm(cx) }, ip, value),
                None => exit(cx, LaneExit::At((unsafe { base.add(pc + 1) }) as usize)),
            };
            left_at(cx, resume, Value::UNDEFINED)
        }
    }
}

/// Makes a no-environment closure for a plain lane activation without materializing frames (`closure_step_in`).
///
/// # Safety
/// `cx` is the running lane's context with at least one lane activation on `lane_stack`.
unsafe fn plain_closure_value(cx: *mut LaneContext, function: u32) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let owner = vm.lane_stack.top_frame()?.function();
    let module = owner == quench_runtime::vm::ROOT_FUNCTION_ID
        && vm.is_module_function(unsafe { (*cx).program }, function);
    if module || !code.closure_takes_no_environment(function) {
        return None;
    }
    let value = vm.closure_value(code, function, Value::NULL).ok()?;
    note_allocation(vm);
    Some(value)
}

/// Makes the closure `MakeClosure` names without materializing a frame (`activation_step_in`):
/// over its window for an environment activation, else with no environment when `closure_takes_no_environment`.
///
/// # Safety
/// As `activation_step_in`.
unsafe fn closure_step_in(
    cx: *mut LaneContext,
    body: &Function,
    record: WideInstruction,
) -> Option<u64> {
    let function =
        quench_runtime::staged::meaning_facts::made_closure_function(record.without_return())?;
    if record.result_flags() != 0 || record.returns_from_frame() || body.has_dynamic_scope_access()
    {
        return None;
    }
    let r = unsafe { (*cx).registers };
    let value = if r.env().is_deleted() {
        unsafe { plain_closure_value(cx, function) }?
    } else {
        let vm = unsafe { vm(cx) };
        if !vm
            .lane_stack
            .top_frame()
            .and_then(|activation| activation.script())
            .is_some_and(|script| script.environment)
        {
            return None;
        }
        crate::dispatch_fast::operands_and_in_place::window_closure_value_in_lane(
            cx,
            r,
            function,
            Register::from_raw(body.registers),
        )?
    };
    r.set(record.result_register(), value);
    Some(crate::compiled::LANE_CALL_COMPLETED)
}

/// The step of the record at `call_pc` of the innermost lane activation: over its window where it is
/// a local, capture or name step (`owner_step_in`), over its operand values where it is a value step
/// (`value_steps`), else in the frames the activations become (`frames_step_in`).
///
/// # Safety
/// As `body_general_step`.
pub(super) unsafe fn activation_step_in(cx: *mut LaneContext, call_pc: u64) -> u64 {
    let body = running_body_in_lane(cx);
    let record = body.widened(body.code[call_pc as usize]);
    if record.without_return().op().steps_on_owner() {
        unsafe { owner_step_in(cx, call_pc, record) }
    } else {
        unsafe { closure_step_in(cx, body, record) }
            .or_else(|| unsafe { super::super::value_steps::activation_value_step(cx, call_pc, record) })
            .unwrap_or_else(|| unsafe { frames_step_in(cx, call_pc, record) })
    }
}

/// The owner step of the record at `call_pc` of the running lane's body, the step `owner_step` makes:
/// over the activation's window where the activations have frames (`owner_step_in`), else the frame's
/// (`Vm::owner_step`).
///
/// # Safety
/// As `body_general_step`.
pub(super) unsafe fn owner_record_step(cx: *mut LaneContext, call_pc: u64) -> u64 {
    use crate::compiled::{LANE_CALL_COMPLETED, LANE_CALL_MISSED};
    let body = running_body_in_lane(cx);
    let record = body.widened(body.code[call_pc as usize]);
    if !record.without_return().op().steps_on_owner() {
        return LANE_CALL_MISSED;
    }
    if unsafe { vm(cx) }.lane_stack.has_frames() {
        return unsafe { owner_step_in(cx, call_pc, record) };
    }
    in_place_in_lane(
        cx,
        unsafe { (*cx).base.add(call_pc as usize) },
        |vm, code| {
            vm.owner_step(
                code,
                VarOwner::Frame(unsafe { (*cx).frame() }),
                record.without_return(),
                call_pc as usize + 1,
            )
        },
    )
    .map_or(LANE_CALL_MISSED, |()| LANE_CALL_COMPLETED)
}
