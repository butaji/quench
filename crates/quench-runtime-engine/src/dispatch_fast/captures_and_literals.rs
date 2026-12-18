//! dispatch_fast: captures and literals.
#![allow(unused_imports)]
use super::*;

/// The wide record of a superinstruction's second and fourth parts (`literal_value_in_lane`).
const WIDE_SECOND: usize = 2;
const WIDE_OBJECT: usize = 3;

/// A capture of a root environment's global var or global lexical
/// (`Vm::plain_projected_root_binding`), which a script's functions read for its top-level
/// `var`s, and in an eval script's context its `let`s and `const`s: the capture's environment
/// as the general path finds it, from the frame or from the activation's environment.
#[inline(never)]
pub(super) fn projected_capture(cx: *mut LaneContext, depth: u16, slot: u16) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    let env = unsafe { (*cx).registers }.env();
    let env = if env.is_deleted() {
        vm.owner_capture_env(VarOwner::Frame(unsafe { (*cx).frame() }), depth)?
    } else {
        vm.environment_capture_env(env, false, depth)?
    };
    vm.plain_projected_root_binding(env, slot)
}

/// The running lane activation's depth-0 capture slots, as a frameless call of it takes them
/// (`Vm::target_capture`): the dense slots of the environment its captures start at
/// (`capture_origin`), tagged `CAPTURE_STORES`, the barrier taken once, where that environment
/// admits every direct store, a fact of its function (`environment_admits_every_direct_store`).
#[inline(never)]
pub(super) fn own_capture_in_lane(cx: *mut LaneContext) -> Option<*const usize> {
    let target = lane_reads::capture_origin(cx)?;
    // SAFETY: the context's program outlives the lane run.
    let (code, program) = unsafe { (&*(*cx).code, (*cx).program) };
    let capture = unsafe { vm(cx) }.target_capture(code, program, target);
    (!capture.is_null()).then_some(capture)
}

/// The slots a depth-0 capture store writes where the activation's register holds its captures
/// untagged or not at all (a frame run's reads take them untagged, `frame_capture_at_root`): found
/// once (`own_capture_in_lane`) and held tagged in `registers` for the run's later stores. `None`
/// where they admit no direct store, which the general step decides.
#[cold]
#[inline(never)]
pub(crate) fn admit_own_capture_stores(registers: Registers) -> Option<*const usize> {
    let capture = own_capture_in_lane(context_in_lane())?;
    let slots = capture_stores(capture)?;
    registers.set_capture(capture);
    Some(slots)
}

/// Resolve an owned or shared lane capture without guest code, refreshing the dense cache.
/// OSR entry and the LoadCapture slow lane use the same binding and TDZ guards.
#[inline(never)]
pub(super) fn capture_read_value(cx: *mut LaneContext, depth: u16, slot: u16) -> Option<Value> {
    read_capture_value::<false>(cx, depth, slot)
}

/// `capture_read_value`, with `PLAIN` also a root projection's plain read
/// (`Vm::plain_capture`), for a `LoadCapture` record, which takes the value however held.
#[cfg_attr(not(quench_unoptimized), inline(always))]
/// Whether a capture of `depth` in the running activation's environment settles on a root binding
/// (the root `walked_capture_slots` reports), which a record's root row answers (`FLAG_ROOT`).
pub(super) fn capture_settles_on_root(cx: *mut LaneContext, depth: u16) -> bool {
    let vm = unsafe { vm(cx) };
    let env = unsafe { (*cx).registers }.env();
    !env.is_deleted()
        && vm
            .walked_capture_slots(env, false, depth)
            .is_some_and(|(_, root)| root.is_some())
}

pub(super) fn read_capture_value<const PLAIN: bool>(
    cx: *mut LaneContext,
    depth: u16,
    slot: u16,
) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    let env = unsafe { (*cx).registers }.env();

    if env.is_deleted() {
        let frame = unsafe { (*cx).frame() };
        let value = if PLAIN {
            vm.cached_plain_capture(frame, depth, slot)
        } else {
            vm.cached_direct_capture(frame, depth, slot)
        };
        if depth == 0 {
            frame_capture_at_root(cx, frame);
        }
        value
    } else {
        // A frameless activation's function has no environment of its own.
        let (slots, root) = vm.walked_capture_slots(env, false, depth)?;
        if depth == 0
            && root.is_none()
            && let Some(dense) = vm.heap_reads().dense_environment_storage(slots)
        {
            unsafe { (*cx).registers.set_capture(dense) };
        }
        if PLAIN {
            vm.plain_capture(slots, root, slot)
        } else {
            vm.owned_capture(slots, root, slot)
        }
    }
}

/// The running lane activation's dense capture slots, the view a lane body's reads take
/// (`EnvironmentRuns::native_storage_view`), and whether they admit every direct store
/// (`capture_stores`): a frame run finds them as its first store does (`admit_own_capture_stores`).
/// Where `stores` (the caller stores a capture), a frame run whose reads found the slots
/// untagged (`frame_capture_at_root`, which tags none: most runs store nothing) finds them
/// again as that store does, so slots that admit every store come back tagged.
///
/// # Safety
/// `context` is the running lane's context.
#[unsafe(export_name = "quench_lane_context_captures")]
pub(crate) unsafe fn context_captures(
    context: usize,
    stores: bool,
) -> Option<((*const Value, usize), bool)> {
    let cx = context as *mut LaneContext;
    unsafe {
        let capture = (*cx).registers.capture();
        if (capture_reads(capture).is_null() || (stores && capture_stores(capture).is_none()))
            && (*cx).registers.env().is_deleted()
            && let Some(found) = own_capture_in_lane(cx)
        {
            (*cx).registers.set_capture(found);
        }
        // SAFETY: the context's slots stay live while the lane runs, which collects nothing.
        let (view, admits) = capture_view((*cx).registers.capture());
        Some((view?, admits))
    }
}
const _: [unsafe fn(usize, bool) -> Option<((*const Value, usize), bool)>; 2] = [context_captures, crate::compiled::lane_interface::context_captures];

/// The running lane activation's receiver (`this_in_lane`), which a loop region it runs reads as a
/// lane body does: a frameless activation's own, not the VM frame's beneath it; `DELETED` where
/// it has none.
///
/// # Safety
/// `context` is the running lane's context.
#[unsafe(export_name = "quench_lane_context_this_in_lane")]
pub(crate) unsafe fn context_this_in_lane(context: usize) -> Value {
    let cx = context as *mut LaneContext;
    unsafe { this_in_lane(cx, (*cx).registers) }.unwrap_or(Value::DELETED)
}
const _: [unsafe fn(usize) -> Value; 2] = [context_this_in_lane, crate::compiled::lane_interface::context_this_in_lane];

/// The object a callee-argument regexp literal record of literal `site`, whose call's callee
/// is `callee`, makes in a frame's own lane run: the general loop's
/// (`Vm::regexp_literal_argument_of`), keyed by the frame. `None` inside a lane activation,
/// which the general path makes it for, and where the site raises, which `Vm::lane_raised`
/// reports at the record.
#[inline(never)]
pub(super) fn regexp_argument_value_in_lane(
    cx: *mut LaneContext,
    callee: Value,
    site: u32,
) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    if vm.lane_stack.has_frames() || !unsafe { (*cx).has_frame() } {
        return None;
    }
    // SAFETY: the context's program outlives the lane run.
    let (code, program, frame) = unsafe { (&*(*cx).code, (*cx).program, (*cx).frame()) };
    let result = vm.regexp_literal_argument_of(code, program, frame, site as usize, callee);
    note_allocation(vm);
    match result {
        Ok(value) => Some(value),
        Err(error) => {
            vm.lane.completion.raise(error);
            None
        }
    }
}

/// The closure a `MakeClosure` record makes as the general loop does, in a frame's own lane
/// run of a function with no binding sites outside a module's root: its environment is the
/// frame's, promoted once, and making it allocates and runs no guest code. Any other
/// closure takes the general path; a promotion made first is idempotent.
#[inline(never)]
pub(super) fn closure_value_of_in_lane(cx: *mut LaneContext, id: u32) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    if vm.lane_stack.has_frames() {
        return None;
    }
    // SAFETY: the context's program outlives the lane run.
    let (code, frame) = unsafe { (&*(*cx).code, (*cx).frame()) };
    let function = vm.frames[frame].function;
    if function == quench_runtime::vm::ROOT_FUNCTION_ID
        || !code
            .function_get(function as usize)?
            .binding_sites
            .is_empty()
    {
        return None;
    }
    let env = if code.closure_takes_no_environment(id) {
        Value::NULL
    } else {
        let env = vm.promote_frame_environment(frame);
        // Promotion moves the frame's captured locals into the environment, so a capture
        // slot pointer found before it is not reused.
        unsafe { (*cx).registers.set_capture(std::ptr::null()) };
        env
    };
    let value = vm.closure_value(code, id, env).ok();
    note_allocation(vm);
    value
}

/// The object a `CreateRegExpLiteral` record makes in the lane: its site belongs to the
/// running program, the frame's or an activation's (`LaneContext::program`). A pattern that
/// fails to compile raises at its instruction through `Vm::lane_raised` in a frame's own
/// run; inside a lane activation, `None` leaves it to the general path, which raises the
/// same error from the site's cached record.
#[inline(never)]
pub(super) fn regexp_literal_value_in_lane(cx: *mut LaneContext, site: u32) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let (code, program) = unsafe { (&*(*cx).code, (*cx).program) };
    let result = vm.regexp_literal_of(code, program, site as usize);
    note_allocation(vm);
    match result {
        Ok(value) => Some(value),
        Err(error) => {
            if !vm.lane_stack.has_frames() {
                vm.lane.completion.raise(error);
            }
            None
        }
    }
}

/// The window of property values a `MakeObjectLiteral` record reads.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn literal_window_in_lane(
    i: &LaneInstruction,
) -> quench_runtime::bytecode::RegisterWindow {
    quench_runtime::bytecode::RegisterWindow {
        base: Register::from_raw(i.b),
        count: i.c,
    }
}

/// The object a staged object literal row makes: its site's shape over the window of property
/// values (`Vm::object_site_shape`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn object_literal_value_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    site: u32,
    window: quench_runtime::bytecode::RegisterWindow,
) -> Value {
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let header = vm.object_site_header(unsafe { &*(*cx).code }, site as usize);
    // SAFETY: `fields_fit_in_lane` admitted the window inside the register file, and no
    // other reference into it is live while the object is allocated.
    let properties = unsafe {
        std::slice::from_raw_parts(r.0.add(window.base.index()), usize::from(window.count))
    };
    let value = vm.allocate_literal_object(header, properties);
    note_allocation(vm);
    value
}

/// The array of the values in `elements` (`Vm::literal_array`), out of line as `compiled_new_object`.
#[inline(never)]
pub(super) fn literal_array_value_in_lane(
    vm: &mut Vm,
    r: Registers,
    elements: RegisterList,
    one_based: bool,
) -> Value {
    let registers = elements.registers();
    let value = vm.literal_array_with_origin(registers.len(), one_based, |index| {
        r.get(registers[index])
    });
    note_allocation(vm);
    value
}

/// A fresh array's empty object (`Allocation::Empty`). Out of line: an allocation whose record space is full falls
/// back to a heap slot, which takes the new object by its stack address, a temporary the
/// handler then does not hold.
#[inline(never)]
pub(super) fn new_object_in_lane(vm: &mut Vm) -> Value {
    let value = vm.object();
    note_allocation(vm);
    value
}

/// The `MakeArray` row's array of `length` holes (`Vm::make_array`, a double backing where the
/// literal's annotation declares Number elements), out of line as `compiled_new_object`.
#[inline(never)]
pub(super) fn new_hole_array_in_lane(
    vm: &mut Vm,
    length: usize,
    numbers: bool,
    one_based: bool,
) -> Value {
    let value = vm.make_array_with_origin(length, numbers, one_based);
    note_allocation(vm);
    value
}

/// The object of literal `site`'s shape holding registers `first` and `second` (`Vm::object_pair`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn object_pair_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    site: u32,
    [first, second]: [u16; 2],
) -> Value {
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let value = vm.object_pair(
        unsafe { &*(*cx).code },
        site as usize,
        r.get(Register::from_raw(first)),
        r.get(Register::from_raw(second)),
    );
    note_allocation(vm);
    value
}

/// The four records of superinstruction `index` of the running lane's program, which a
/// `SuperConstArrayObject2` record names (`Operation::decode_literal_with`); `None` past the table.
///
/// # Safety
/// `cx` is the running lane's context.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) unsafe fn super_parts_in_lane(
    cx: *mut LaneContext,
    index: usize,
) -> Option<[WideInstruction; 4]> {
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    code.superinstructions.get(index).map(|site| site.wide)
}

/// A `SuperConstArrayObject2` record's object: a copy of the constant array, the two
/// fused `Binary` results, and the literal holding them, with each part's result in its
/// register as the general path leaves it. `None` before any guest code could run: an
/// operation on an object, or one that throws. The hand body a returning pair's staged row
/// (`returning_row`) misses to (`returning_miss`); a non-returning pair's miss is the general step.
///
/// Out of line: its general binary result returns through a stack slot, which would cost a
/// handler inlining it the tail call to the next record.
///
/// # Safety
/// `cx` is the running lane's context and `r` its registers.
#[inline(never)]
pub(super) unsafe fn literal_value_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    i: &LaneInstruction,
) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let parts = &code.superinstructions.get(i.imm() as usize)?.wide;
    let [array, first, second, object] =
        [parts[0], parts[1], parts[WIDE_SECOND], parts[WIDE_OBJECT]];
    const_array_in_lane(cx, vm, r, array)?;
    fused_binary_parts_in_lane(cx, vm, r, code, [first, second])?;
    let value = vm.object_pair(
        code,
        object.object_site_index(),
        r.get(object.register_b()),
        r.get(object.register_c()),
    );
    note_allocation(vm);
    Some(value)
}

/// The array of the constant elements `array` names, set in its result register
/// (`literal_value_in_lane`); `None` where the program has no such constant run.
fn const_array_in_lane(
    cx: *mut LaneContext,
    vm: &mut Vm,
    r: Registers,
    array: WideInstruction,
) -> Option<()> {
    let start = array.constant_index();
    let array_value = vm.const_array_object(
        unsafe { (*cx).program },
        start,
        usize::from(array.element_count()),
    )?;
    r.set(array.result_register(), array_value);
    Some(())
}

/// The two fused `Binary` parts of a `SuperConstArrayObject2` record, each result in its register
/// (`literal_value_in_lane`); `None` where an operand is an object or the operation throws.
fn fused_binary_parts_in_lane(
    cx: *mut LaneContext,
    vm: &mut Vm,
    r: Registers,
    code: &ResidualProgram,
    parts: [WideInstruction; 2],
) -> Option<()> {
    for part in parts {
        let left = operand_value_in_lane(cx, r, part.operand_b().0)?;
        let right = operand_value_in_lane(cx, r, part.operand_c().0)?;
        if vm.is_object_like(left) || vm.is_object_like(right) {
            return None;
        }
        let value = vm.binary(code, part.binary_operator(), left, right).ok()?;
        r.set(part.result_register(), value);
    }
    Some(())
}

/// Collects live closure capture values at `LoadCapture` sites (`base_pc + offset`).
/// Caller must not hold an active `&mut Vm` borrow because `capture_read_value` accesses VM state.
pub(crate) fn collect_capture_values(
    cx: *mut LaneContext,
    base_pc: usize,
    instructions: impl Iterator<Item = WideInstruction>,
) -> Vec<(usize, Value)> {
    use quench_runtime::staged::{meaning, meaning_facts};
    instructions
        .enumerate()
        .filter_map(|(offset, instruction)| {
            let (depth, slot) =
                meaning_facts::capture_read_location(meaning::decoded(instruction).as_ref())?;
            let value = capture_read_value(cx, depth, slot)?;
            Some((base_pc + offset, value))
        })
        .collect()
}
