//! The running leaf's activation: a leaf's direct calls are refused while it is pending, and the
//! activation its call makes is materialized before anything observes activations.
use super::*;
use crate::dispatch_fast::lane_stack_storage::LaneStackOps1 as _;
use crate::ext_traits::*;

/// Refuses the direct calls of a lane body or region about to run in `registers` where the running leaf owns them: a
/// leaf's activation is pending (`script_call_leaf_prove_miss`, `enter_cell_body_in_lane`), and a direct row's push would put
/// the callee's frame (and, at a leaf's unmoved top, its window over the leaf's registers) below the activation the
/// leaf makes on a leave, which then resumes the wrong frame. Zeroing the plain depth limit makes every direct row
/// refuse to its helper row, which makes the leaf's activation first (`in_innermost_frame`). Called after the run's
/// stack words are bound, which set the limit.
#[unsafe(export_name = "quench_lane_refuse_direct_calls_in_leaf")]
pub(crate) fn refuse_direct_calls_in_leaf(lane_context: *mut (), registers: *mut Value) {
    let cx = lane_context.cast::<LaneContext>();
    // SAFETY: a lane body's context is the running lane's, which nothing else accesses.
    if cx.is_null()
        || unsafe { (*cx).leaf.call }.is_null()
        || unsafe { (*cx).registers.0 } != registers
    {
        return;
    }
    // The body runs in the leaf only where no activation owns `registers` yet: a body's call made from inside the
    // leaf pushed the callee's activation on its own window, which the context names while the leaf stays set.
    let stack = &unsafe { vm(cx) }.lane_stack;
    if stack
        .top_frame()
        .is_some_and(|frame| frame.window == registers.addr())
    {
        return;
    }
    stack.frames_changed();
}
const _: [fn(*mut (), *mut Value); 2] = [refuse_direct_calls_in_leaf, crate::compiled::lane_interface::refuse_direct_calls_in_leaf];

/// Make the running leaf (`LaneContext::leaf`) the activation its call would have pushed
/// (`enter_window_in_lane`), before anything observes activations: their materialization
/// (`Vm::materialize_lane_exit`) at the lane's exit, a getter's activation. Its registers, records and PC stay where
/// they are, so a handler may make it anywhere in its record.
#[cold]
#[inline(never)]
pub(in crate::dispatch_fast) fn materialize_leaf_in_lane(cx: *mut LaneContext) {
    // SAFETY: the running lane's context.
    let leaf = unsafe { std::mem::replace(&mut (*cx).leaf, NO_LEAF_CALL) };
    let vm = unsafe { vm(cx) };
    // SAFETY: the leaf's target stays in its cache while it runs, and its call record
    // belongs to the caller's live view.
    let (target, call) = unsafe { (&*leaf.target, &*leaf.call) };
    let form = leaf.form;
    let stack: &mut LaneStack = &mut vm.lane_stack;
    // SAFETY: the leaf's window starts at the stack's length, within its capacity
    // (`script_call_leaf_prove_miss`).
    let window = unsafe { (*cx).registers.0 };
    unsafe {
        stack
            .values
            .set_top(window.add(usize::from(target.registers) + lane_values::CONTEXT))
    };
    push_leaf_activation(cx, stack, &leaf, target, window);
    let this = bind_leaf_receiver(vm, target, call, form, leaf.caller_registers);
    // The context words the form left to its caller, by the staged row on machine words.
    quench_runtime::staged::call_leaf::materialize_leaf_context(
        &mut read_stage(cx),
        window.expose_provenance() as u64,
        form,
        this,
        target.env.to_bits(),
        target.capture.expose_provenance() as u64,
    );
}

/// Pushes the activation the leaf's call makes over `window` (`LaneStack::push_activation`): its target's function
/// and callee, the leaf's call record, argument count and caller, and the completion its caller program implies.
fn push_leaf_activation(
    cx: *mut LaneContext,
    stack: &mut LaneStack,
    leaf: &LeafCall,
    target: &ScriptCallTarget,
    window: *mut Value,
) {
    let activation = Activation::of_parts(
        target.function,
        leaf.call,
        leaf.caller_base,
        leaf.caller_registers,
        leaf.caller_program.unwrap_or(unsafe { (*cx).program }),
        ActivationKind::Script(ScriptActivation {
            callee: target.callee,
            argc: leaf.argc,
            completion: if leaf.caller_program.is_some() {
                Completion::Cross
            } else {
                Completion::Plain
            },
            forwards: false,
            kept: 0,
            environment: false,
            record: std::ptr::null_mut(),
        }),
    );
    // SAFETY: the call proved room for the activation (`activation_room_in_lane`).
    unsafe { stack.push_activation(activation, window) };
}

/// The receiver the leaf's call binds directly where its form binds none yet (`direct_call_this_in_lane`), noted for
/// the lane's `this` rows. `None` where the form binds it.
fn bind_leaf_receiver(
    vm: &mut Vm,
    target: &ScriptCallTarget,
    call: &LaneInstruction,
    form: LeafForm,
    caller_registers: Registers,
) -> Option<u64> {
    // The receiver the call proved it binds directly (`script_call_leaf_prove_miss`), from the
    // caller's registers, which the leaf does not write, for a form that binds none yet.
    let this = (!leaf_binds_this(form)).then(|| {
        direct_call_this_in_lane(vm, target, caller_registers.get(Register::from_raw(call.c)))
            .expect("the leaf's call proved its receiver's binding")
            .to_bits()
    })?;
    note_lane_this(vm, Value::from_bits(this), || unsafe {
        (*target.view).this_rows
    });
    Some(this)
}
