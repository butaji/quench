//! Values a lane frame makes in its own run: allocations, element definitions, names and deletions.

use super::*;

/// The value `allocation` makes in the lane context `cx` (a `*mut LaneContext`): it
/// allocates and runs no guest code, so a frame's own run makes it as the general loop does;
/// `None` where the general path must.
///
/// # Safety
/// `cx` is the running lane's context and `r` its register file. Called directly by a literal row's frame
/// (`LiteralFrame`), and through `LaneHost::allocate`, a constant function pointer in the inlined frame a
/// row builds, so the call inlines and each handler keeps only its allocation's arm.
#[inline(always)]
pub(crate) unsafe fn allocation_in_lane(
    cx: *mut (),
    r: Registers,
    allocation: Allocation,
) -> Option<Value> {
    let cx = cx.cast::<LaneContext>();
    let vm_ref = unsafe { vm(cx) };
    match allocation {
        Allocation::Empty => Some(new_object_in_lane(vm_ref)),
        Allocation::Array { length, numbers, one_based } => {
            Some(new_hole_array_in_lane(vm_ref, length as usize, numbers, one_based))
        }
        Allocation::ArrayOf { elements, one_based } => {
            Some(literal_array_value_in_lane(vm_ref, r, elements, one_based))
        }
        Allocation::RegExp { site, callee } => regexp_allocation(cx, r, site, callee),
        Allocation::ConstArray { constant, count } => const_array_value_in_lane(cx, constant, count),
        _ => unsafe { lane_object_allocation(cx, r, allocation) },
    }
}

/// The object, closure, template and concatenation allocations of `allocation_in_lane`'s other arms.
#[inline(always)]
unsafe fn lane_object_allocation(
    cx: *mut LaneContext,
    r: Registers,
    allocation: Allocation,
) -> Option<Value> {
    match allocation {
        Allocation::ObjectPair {
            site,
            first,
            second,
        } => Some(object_pair_in_lane(cx, r, site, [first, second])),
        Allocation::ObjectLiteral { site, window } => {
            Some(object_literal_value_in_lane(cx, r, site, window))
        }
        Allocation::Closure { function } => closure_value_of_in_lane(cx, function),
        Allocation::Template { template } => template_value_in_lane(cx, template),
        Allocation::Concat { window } => concat_value_in_lane(cx, r, window),
        _ => None,
    }
}

/// A regexp literal of `site`: its fresh object, or, with a `callee` register, the argument form that
/// `regexp_argument_value_in_lane` reads from the callee's value.
#[inline(always)]
fn regexp_allocation(
    cx: *mut LaneContext,
    r: Registers,
    site: u32,
    callee: Option<Register>,
) -> Option<Value> {
    match callee {
        None => regexp_literal_value_in_lane(cx, site),
        Some(callee) => regexp_argument_value_in_lane(cx, r.get(callee), site),
    }
}

/// `DefineArrayElement` of `value` at `index` into the literal array `array` in the lane context `cx`'s
/// own run (`Vm::define_literal_element`); false where the general path must define it.
///
/// # Safety
/// `cx` is the running lane's context (`LiteralFrame::define_element`).
#[inline(always)]
pub(super) unsafe fn define_element_in_lane(
    cx: *mut LaneContext,
    array: u64,
    index: u32,
    value: u64,
) -> bool {
    let vm = unsafe { vm(cx) };
    vm.define_literal_element(
        Value::from_bits(array),
        index as usize,
        Value::from_bits(value),
    )
}

/// The count of the values the running function kept and the first of them: a keeping
/// activation's, after its registers (`ScriptActivation::kept`), or a frame's
/// `original_arguments`, which a frame keeps whole; `None` in any other activation.
///
/// # Safety
/// `cx` is the running lane's context. The values stay put for the row's step.
#[inline(always)]
pub(super) unsafe fn kept_values(cx: *mut ()) -> Option<(u16, *const Value)> {
    let cx = cx.cast::<LaneContext>();
    // A running leaf's registers are neither its caller's frame's nor the innermost
    // activation's, which is its caller's.
    if !unsafe { (*cx).leaf.call }.is_null() {
        return None;
    }
    let vm = unsafe { vm(cx) };
    let registers = unsafe { (*cx).registers };
    if registers.env().is_deleted() {
        // Only the frame's own registers: a body entered beside it runs with none of its own.
        let frame = &vm.frames[unsafe { (*cx).frame() }];
        if !std::ptr::eq(frame.registers.as_ptr(), registers.0.cast_const()) {
            return None;
        }
        let kept = &frame.original_arguments;
        return Some((u16::try_from(kept.len()).ok()?, kept.as_ptr()));
    }
    let activation = vm.lane_stack.top_frame()?;
    let script = activation.script().filter(|script| script.forwards)?;
    // SAFETY: the activation's window holds its registers, then its kept values.
    Some((
        script.argc,
        unsafe { activation.window_ptr().add(usize::from(script.kept)) }.cast_const(),
    ))
}

/// Whether `receiver` already holds its constructor's run of constant fields
/// (`Vm::constant_fields_held`): one cache entry of site `site` and the receiver's shape, read in
/// the lane context `cx`; it allocates nothing and runs no guest code.
///
/// # Safety
/// `cx` is the running lane's context. Called through `LaneHost::constant_fields`, a constant
/// function pointer in the frame a names row builds (`row_frame`), so the call inlines.
#[inline(always)]
pub(super) unsafe fn constant_fields_value(cx: *mut (), receiver: Value, site: u16) -> bool {
    unsafe { vm(cx.cast::<LaneContext>()) }.constant_fields_held(receiver, site)
}

/// The value of `atom` under `read` in the lane context `cx`, which allocates nothing and runs
/// no guest code; `None` where the binding does not answer it (a native no first run recorded,
/// an intrinsic name the VM cannot evaluate, a hint the global object's shape no longer fits).
///
/// # Safety
/// `cx` is the running lane's context. Called through `LaneHost::read_name`, a constant
/// function pointer in the inlined frame `row_frame` builds for a by-name load, so the call inlines.
#[inline(always)]
pub(super) unsafe fn name_value_in_lane(cx: *mut (), read: NameRead, atom: u32) -> Option<Value> {
    let vm = unsafe { vm(cx.cast::<LaneContext>()) };
    match read {
        NameRead::Native => {
            let native = vm.native.intrinsics.get(atom as usize).copied().flatten()?;
            Some(vm.native_value(native))
        }
        NameRead::Intrinsic => vm.intrinsic_name_value(atom),
        NameRead::Field(hint) => vm.global_field_hint_hit(hint),
        NameRead::Lexical(hint) => vm.global_lexical_at(atom, hint.slot),
    }
}

/// The `true` of `delete base[key]` of a string key on an ordinary object, which runs no guest
/// code. A refused deletion (a non-configurable property) has changed nothing and, like any
/// other base or key, is the general path's: strict code makes it an error.
///
/// # Safety
/// `cx` is the running lane's context.
pub(super) unsafe fn delete_value_in_lane(cx: *mut (), base: Value, key: Value) -> Option<Value> {
    let cx = cx.cast::<LaneContext>();
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let plain = base.direct_object_index().is_some()
        && vm.heap_reads().string(key).is_some()
        && vm
            .object_data(base)
            .is_some_and(|data| !data.is_module_namespace() && !data.is_arguments_object());
    (plain
        && vm
            .object_delete_property(code, &[base, key])
            .is_ok_and(|deleted| deleted == Value::TRUE))
    .then_some(Value::TRUE)
}
/// The array of the `count` program constants from `constant` (`Vm::const_array_value`);
/// `None` where the range is outside the program's constants.
#[inline(never)]
pub(super) fn const_array_value_in_lane(
    cx: *mut LaneContext,
    constant: u32,
    count: u16,
) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let value = vm.const_array_value(
        unsafe { (*cx).program },
        constant as usize,
        usize::from(count),
    )?;
    note_allocation(vm);
    Some(value)
}

/// The value of literal template `template` in a frame's own lane run (`Vm::literal_template`);
/// `None` inside a lane activation, whose frame is not the context's, or where it fails.
#[inline(never)]
pub(super) fn template_value_in_lane(cx: *mut LaneContext, template: u32) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    if vm.lane_stack.has_frames() {
        return None;
    }
    // SAFETY: the context's program outlives the lane run.
    let (code, frame) = unsafe { (&*(*cx).code, (*cx).frame()) };
    let value = vm.literal_template(code, frame, template as usize).ok();
    note_allocation(vm);
    value
}

/// The string of the parts in `window`, each converted without guest code
/// (`Vm::pure_string_concat`); `None` where any part needs the general path.
#[inline(never)]
pub(super) fn concat_value_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    window: RegisterWindow,
) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    let base = usize::from(window.base);
    // SAFETY: the context's program outlives the lane run.
    let value = vm.pure_string_concat(
        unsafe { &*(*cx).code },
        usize::from(window.count),
        |_: &Vm, part: usize| r.get((base + part) as Register),
    )?;
    note_allocation(vm);
    Some(value)
}
