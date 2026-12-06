//! dispatch_fast: prepared entries.
#![allow(unused_imports)]
use super::*;

/// Restores the copy `saved` a native's callback took of the lane's context before it ran
/// (`Vm::native_callback_in_lane`). The copy's array storage proofs predate whatever the
/// callback changed, so they retire.
///
/// # Safety
/// `cx` is the running lane's context, which nothing else accesses.
pub(super) unsafe fn restore_context_in_lane(cx: *mut LaneContext, saved: LaneContext) {
    unsafe {
        std::ptr::write(cx, saved);
        (*cx).proofs.retire();
    }
}

/// The activation of a native's callback of `shape`, for a call with `args` (`entry`): the
/// window filled, the activation pushed (its plain header where the shape has one, which
/// returns through the trampoline, else its record) and the context made the callee's.
/// `None`, which changes nothing, where the lane stack lacks room.
#[inline(always)]
pub(super) fn push_prepared_in_lane(
    cx: *mut LaneContext,
    shape: &PreparedShape,
    entry: &PreparedEntry,
    args: &[Value],
) -> Option<Ip> {
    let window = match &shape.header {
        Some(header) => admit_callback_header(cx, header, shape.room)?,
        None => admit_prepared_in_lane(cx, &shape.activation, shape.room)?,
    };
    // SAFETY: the admission pushed the activation over the window; `args` holds
    // `entry.argc` values.
    Some(unsafe { enter_prepared_in_lane(cx, entry, args, window) })
}

/// Whether the lane stack admits one more activation with `room` values: the callback
/// family's admission row (`staged::call_callback::admit_callback`).
#[inline(always)]
pub(super) fn admits_callback(stack: &LaneStack, room: usize) -> bool {
    quench_runtime::staged::call_callback::concrete_admit_callback(
        stack.activation_count() as u64,
        stack.activation_limit.get() as u64,
        stack.values.room() as u64,
        room as u64,
    )
}

/// `push_prepared_in_lane`'s admission of a record: `activation` pushed over a window at the lane
/// stack's top with `room`, whose address it answers for the entry to fill. `None`, which
/// changes nothing, where the lane stack lacks room.
#[inline(always)]
pub(super) fn admit_prepared_in_lane(
    cx: *mut LaneContext,
    activation: &Activation,
    room: usize,
) -> Option<*mut Value> {
    let stack = &mut unsafe { vm(cx) }.lane_stack;
    if !admits_callback(stack, room) {
        return None;
    }
    // SAFETY: as `push_callback_in_lane`'s.
    let at = stack.values.top();
    // A header with its side record (`Completion::ReturnsToNative` or `ArrayStep`, and the
    // values it keeps), as every script activation of the lane's windows is
    // (one-frame-one-call.md F4 (3)).
    unsafe { stack.push_activation(*activation, at) };
    Some(at)
}

/// `admit_prepared_in_lane` of a callback's plain header (`LaneStack::push_callback_header`).
#[inline(always)]
pub(super) fn admit_callback_header(
    cx: *mut LaneContext,
    header: &CallbackHeader,
    room: usize,
) -> Option<*mut Value> {
    admit_header::<false>(cx, header, room)
}

/// `admit_callback_header` and the array steps' `admit_step_header`, one body: admits the plain
/// activation (`admits_callback`) and pushes its header over the window at the values' top, as a
/// native's callback (`push_callback_header`) or, `STEP`, as an array step's whose entry is pushed
/// (`push_step_header`).
#[inline(always)]
pub(super) fn admit_header<const STEP: bool>(
    cx: *mut LaneContext,
    header: &CallbackHeader,
    room: usize,
) -> Option<*mut Value> {
    let stack = &mut unsafe { vm(cx) }.lane_stack;
    if !admits_callback(stack, room) {
        return None;
    }
    let at = stack.values.top();
    // SAFETY: admitted above; the window starts at the values' top; a step's entry is pushed.
    unsafe {
        if STEP {
            stack.push_step_header(header, at);
        } else {
            stack.push_callback_header(header, at);
        }
    }
    Some(at)
}

/// The activation `entry` enters, whose window starts at `registers`,
/// for a call with `args`: the window filled and the context made the callee's. Its first
/// record.
///
/// # Safety
/// The lane stack's capacity holds the window, and `args` holds `entry.argc` values.
#[inline(always)]
pub(super) unsafe fn enter_prepared_in_lane(
    cx: *mut LaneContext,
    entry: &PreparedEntry,
    args: &[Value],
    registers: *mut Value,
) -> Ip {
    // The callback family's window row (`staged::call_callback::fill_callback`).
    quench_runtime::staged::call_callback::fill_callback(
        &mut quench_runtime::staged::Concrete::new(std::ptr::null()),
        registers.expose_provenance() as u64,
        args.as_ptr().expose_provenance() as u64,
        entry.window(),
    );
    unsafe { enter_filled_in_lane(cx, entry, registers) }
}

/// `enter_prepared_in_lane` of a call passing `values`, written from where the caller holds
/// them (an array step's element, index and array) rather than copied from memory.
///
/// # Safety
/// As `enter_prepared_in_lane`'s, for `entry.argc == N`.
#[inline(always)]
pub(super) unsafe fn enter_prepared_values_in_lane<const N: usize>(
    cx: *mut LaneContext,
    entry: &PreparedEntry,
    values: [Value; N],
    registers: *mut Value,
) -> Ip {
    unsafe {
        let registers = fill_prepared_values_in_lane::<N>(entry, values, registers);
        enter_filled_in_lane(cx, entry, registers)
    }
}

/// `enter_prepared_values_in_lane` of the activation that returned from the window it holds,
/// at the lane stack's top, entered again for its next call (`step_array_iteration_in_place_in_lane`):
/// its return left the context its own and the stack's length past its window, so only the
/// window is filled again.
///
/// # Safety
/// As `enter_prepared_values_in_lane`'s, for the innermost activation, whose window `entry`
/// entered at `registers` and whose return the context still holds.
#[inline(always)]
pub(super) unsafe fn reenter_prepared_values_in_lane<const N: usize>(
    cx: *mut LaneContext,
    entry: &PreparedEntry,
    values: [Value; N],
    registers: *mut Value,
) -> Ip {
    unsafe {
        let registers = fill_prepared_values_in_lane::<N>(entry, values, registers);
        // A capture walk inside the returned run may have cached the closure's dense slots in the
        // window's capture word (`capture_read_value`): the same environment's, which the entry
        // passes as it passed it before.
        Registers(registers).set_capture(entry.capture);
        debug_assert!(
            (*cx).registers.0 == registers
                && (*cx).base == (*entry.view).records()
                && Registers(registers).this() == entry.this
                && Registers(registers).env() == entry.env
                && Registers(registers).capture() == entry.capture
                && vm(cx)
                    .lane_stack
                    .top_frame()
                    .is_some_and(|frame| frame.window_ptr() == registers),
            "a returning activation's context is its own"
        );
        let vm = vm(cx);
        vm.program_state
            .programs
            .record_js_jit_lane_entry(entry.program, entry.function);
        // SAFETY: the program store keeps a derived view alive with its program.
        (*entry.view).start()
    }
}

/// The window of an activation of `entry` at `registers` filled for a call
/// passing `values` (`enter_prepared_values_in_lane`): its registers.
///
/// # Safety
/// As `enter_prepared_values_in_lane`'s.
#[inline(always)]
pub(super) unsafe fn fill_prepared_values_in_lane<const N: usize>(
    entry: &PreparedEntry,
    values: [Value; N],
    registers: *mut Value,
) -> *mut Value {
    // The callback family's window row of held words (`staged::call_callback::fill_callback_words`).
    quench_runtime::staged::call_callback::fill_callback_words(
        &mut quench_runtime::staged::Concrete::new(std::ptr::null()),
        registers.expose_provenance() as u64,
        values.map(Value::to_bits),
        entry.window(),
    );
    registers
}

/// The activation `entry` enters whose window, at `registers`, is filled: the context made the callee's. Its first record.
///
/// # Safety
/// As `enter_prepared_in_lane`'s; the window's values are written.
#[inline(always)]
pub(super) unsafe fn enter_filled_in_lane(
    cx: *mut LaneContext,
    entry: &PreparedEntry,
    registers: *mut Value,
) -> Ip {
    let vm = unsafe { vm(cx) };
    unsafe {
        vm.lanes
            .lane_stack
            .values
            .set_top(registers.add(entry.size + lane_values::CONTEXT))
    };
    install_entry_in_lane(cx, entry, registers);
    vm.program_state
        .programs
        .record_js_jit_lane_entry(entry.program, entry.function);
    // SAFETY: the program store keeps a derived view alive with its program.
    unsafe { (*entry.view).start() }
}

/// The context made `entry`'s callee's, running over the window at `registers`, wherever it lies.
#[inline(always)]
pub(super) fn install_entry_in_lane(
    cx: *mut LaneContext,
    entry: &PreparedEntry,
    registers: *mut Value,
) {
    // SAFETY: the program store keeps a derived view alive with its program.
    unsafe {
        (*cx).registers = Registers(registers);
        (*cx).base = (*entry.view).records();
    }
    // The callback family's context row (`staged::call_callback::install_callback`).
    let context = entry.context();
    // SAFETY: the running lane's context; the program store keeps the view alive.
    note_lane_this(
        unsafe { vm(cx) },
        Value::from_bits(context.this),
        || unsafe { (*entry.view).this_rows },
    );
    quench_runtime::staged::call_callback::install_callback(
        &mut quench_runtime::staged::Concrete::new(std::ptr::null()),
        registers.expose_provenance() as u64,
        context,
    );
}

/// The activation of a suspended frame (`generator_windows`) enters its window at `registers`,
/// a register file of its own that no lane stack holds, at the record of `pc`, where the frame
/// resumes: the context made the callee's.
///
/// # Safety
/// `registers` holds the callee's registers, which nothing else writes while it runs, and `pc`
/// is a record of its view.
#[inline(always)]
pub(super) unsafe fn enter_suspended_in_lane(
    cx: *mut LaneContext,
    entry: &PreparedEntry,
    registers: *mut Value,
    pc: usize,
) -> Ip {
    install_entry_in_lane(cx, entry, registers);
    // SAFETY: the program store keeps a derived view alive with its program.
    unsafe { (*entry.view).records().add(pc) }
}

/// Counts a leave of a lane body at a place its body had not named before on the field sites of
/// the instruction there (`Vm::note_field_leave`): a place counts once per body.
pub(super) fn note_leave_in_lane(
    cx: *mut LaneContext,
    function: u32,
    (inlined, pc): (Option<u32>, usize),
) {
    let function = inlined.unwrap_or(function);
    // SAFETY: the running lane's VM and program.
    unsafe { vm(cx).note_field_leave(&*(*cx).code, function, pc) };
}
