//! The fast answer of a `Names` row's call-out, by the protocol step it names.

use super::*;
use quench_runtime::staged::protocol_classes::ClassStep;
use quench_runtime::staged::protocol_literals::LiteralStep;

/// The fast answer of a `Names` row's protocol step over its operands (`[first, second]`, the registers the
/// step names in order): the VM's fast arm of the step, which runs no guest code and allocates at most what
/// the general step would. `None` where the general step decides it.
///
/// # Safety
/// `cx` is the running lane's context. Called through `LaneFrame::names`, a constant function pointer
/// in the inlined frame `row_frame` builds, so the call inlines.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) unsafe fn fast_protocol_step(
    cx: *mut LaneContext,
    step: Protocol,
    [first, second]: [Option<Value>; 2],
) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    fast_protocol_arm(cx, vm, step, first, second)
}

/// The fast arm of a protocol step over the operands `first` and `second`.
#[inline]
fn fast_protocol_arm(
    cx: *mut LaneContext,
    vm: &mut Vm,
    step: Protocol,
    first: Option<Value>,
    second: Option<Value>,
) -> Option<Value> {
    match step {
        // A built-in iterator whose chain lacks `return` closes with `undefined`.
        Protocol::IteratorClose => vm
            .iterator_close_absent(second?)
            .then_some(Value::UNDEFINED),
        // The intrinsic values iterator of an array whose iteration is intact, made without looking
        // up or calling `@@iterator`.
        Protocol::GetIterator => fast_get_iterator(vm, second),
        // The loop's state over the snapshot of an object whose keys the for-in memo lists.
        Protocol::ForInStart => fast_for_in_start(vm, second),
        Protocol::Literal(step) => fast_literal_step(cx, vm, step, first, second),
        // `SetFunctionNameKey` (`Vm::set_function_name_key`): the function named by a key, which runs no guest
        // code (a string or symbol key names it; any other key names nothing, as the VM's helper does).
        Protocol::Class(ClassStep::SetFunctionNameKey { prefix }) => {
            fast_set_function_name(vm, first, second, prefix)
        }
        Protocol::Class(ClassStep::DefineComputedField { key }) => {
            fast_define_computed_field(cx, vm, key, first, second)
        }
        Protocol::Class(ClassStep::DefineField { atom, site }) => {
            fast_define_field(cx, vm, (atom, site), first, second)
        }
        // A spread onto the literal's array with no elisions before it, from a source whose
        // iteration runs no guest code: the append defines no register, so its value is unused.
        Protocol::AppendArray {
            length: 0,
            spread: true,
        } => fast_spread_append(vm, first, second),
        _ => None,
    }
}

/// The fast answer of a literal step: a template object's cache or load of the running frame, and the copy of
/// data properties.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn fast_literal_step(
    cx: *mut LaneContext,
    vm: &mut Vm,
    step: LiteralStep,
    first: Option<Value>,
    second: Option<Value>,
) -> Option<Value> {
    match step {
        // A template object's cache of the running frame (`Vm::cache_template_object`, `load_template_object`),
        // keyed as the VM keys it. A frameless activation beside the lane leaves the step to the general path.
        LiteralStep::CacheTemplate { site } => {
            let frame = template_frame(cx, vm)?;
            Some(vm.cache_template_object(frame, site, first?))
        }
        LiteralStep::LoadTemplate { site } => {
            let frame = template_frame(cx, vm)?;
            Some(vm.load_template_object(frame, site))
        }
        // `CopyDataProperties` (`Vm::copy_plain_data_properties`): a plain copy runs no guest code and cannot
        // throw; a copy it declines leaves to the row's miss, which takes the general step. The exclusions are
        // the running frame's registers, so a keeping activation beside the lane leaves the copy to its miss.
        LiteralStep::CopyDataProperties { exclusions } => {
            fast_copy_data_properties(cx, vm, exclusions, first, second)
        }
        _ => None,
    }
}

/// `SetFunctionNameKey` of the function `first` by the key `second` under `prefix`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn fast_set_function_name(
    vm: &mut Vm,
    first: Option<Value>,
    second: Option<Value>,
    prefix: u32,
) -> Option<Value> {
    let (function, key) = (first?, second?);
    vm.set_function_name_key(function, key, prefix);
    note_allocation(vm);
    Some(Value::UNDEFINED)
}

/// The spread of `second` onto the array `first`, when its iteration is intact in place.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn fast_spread_append(vm: &mut Vm, first: Option<Value>, second: Option<Value>) -> Option<Value> {
    let (array, source) = (first?, second?);
    if !vm.spread_intact_in_place(array, source) {
        return None;
    }
    note_allocation(vm);
    Some(Value::UNDEFINED)
}

/// The intrinsic values iterator of the array `source`, while its iteration is intact.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn fast_get_iterator(vm: &mut Vm, source: Option<Value>) -> Option<Value> {
    let source = source?;
    if !vm.array_iteration_intact(source) {
        return None;
    }
    let iterator = vm.array_iterator_of(
        quench_runtime::tier_surface::IteratorKind::ArrayValues,
        source,
    );
    note_allocation(vm);
    Some(iterator)
}

/// The for-in state over the listed keys of `source`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn fast_for_in_start(vm: &mut Vm, source: Option<Value>) -> Option<Value> {
    let source = source?;
    let keys = vm.listed_for_in_keys(source)?;
    let state = vm.for_in_state_in_lane(source, keys);
    // A state may be allocated; a due collection runs at the lane's next safepoint.
    note_allocation(vm);
    Some(state)
}

/// The running frame a template object is cached in, where the lane has no frames of its own.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn template_frame(cx: *mut LaneContext, vm: &Vm) -> Option<usize> {
    // SAFETY: the context is the running lane's, live for the row's step.
    let frame = unsafe { (*cx).frame() };
    (!vm.lane_stack.has_frames() && frame < vm.frames.len()).then_some(frame)
}

/// `DefineComputedField` of `value` under the property key of the register `key_register`
/// (`Vm::define_class_field` of the key's conversion). A primitive key converts without guest code, and an
/// object key's `toString` or `valueOf` runs guest code, so it takes the general step. A proxy target's define
/// runs its trap, and a keeping activation beside the lane holds registers that are not the frame's, so both
/// leave to the general step too.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn fast_define_computed_field(
    cx: *mut LaneContext,
    vm: &mut Vm,
    key_register: Register,
    first: Option<Value>,
    second: Option<Value>,
) -> Option<Value> {
    if vm.lane_stack.has_frames() {
        return None;
    }
    let (value, object) = (first?, second?);
    if vm.proxy_parts(object).is_some() {
        return None;
    }
    // SAFETY: the context's program outlives the lane run, and its registers are the running frame's.
    let (program, source) = unsafe { (&*(*cx).code, (*cx).registers.get(key_register)) };
    if vm.is_object_like(source) {
        return None;
    }
    let source = vm.to_property_key(program, source).ok()?;
    let key = if let Some(atom) = vm.string_key_atom(source) {
        quench_runtime::vm::PropertyKey::string(atom)
    } else if vm.heap_reads().is_symbol(source) {
        quench_runtime::vm::PropertyKey::symbol(source)
    } else {
        return None;
    };
    vm.define_class_field(program, object, key, value).ok()?;
    note_allocation(vm);
    Some(Value::UNDEFINED)
}

/// `DefineField` of `atom` on `second` with `first` (`Vm::define_field_cached`), in a lane activation
/// too: its immediates and the running function name everything the define reads, so no frame
/// materializes for it (each class field a constructor defined left the lane, ~7K instructions).
/// A proxy's define runs its trap, and a define that throws leaves, both to the general step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn fast_define_field(
    cx: *mut LaneContext,
    vm: &mut Vm,
    (atom, site): (Atom, u16),
    first: Option<Value>,
    second: Option<Value>,
) -> Option<Value> {
    let (value, object) = (first?, second?);
    if vm.proxy_parts(object).is_some() {
        return None;
    }
    let function = super::super::running_function_in_lane(cx);
    // SAFETY: the context's program outlives the lane run.
    let program = unsafe { &*(*cx).code };
    vm.define_field_cached(program, object, atom, value, site, function).ok()?;
    note_allocation(vm);
    Some(Value::UNDEFINED)
}

/// `CopyDataProperties` of `source` into `target`, except the keys of the `exclusions` register.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn fast_copy_data_properties(
    cx: *mut LaneContext,
    vm: &mut Vm,
    exclusions: Register,
    first: Option<Value>,
    second: Option<Value>,
) -> Option<Value> {
    if vm.lane_stack.has_frames() {
        return None;
    }
    let (target, source) = (first?, second?);
    // SAFETY: as for `fast_define_computed_field`.
    let exclusions = unsafe { (*cx).registers }.get(exclusions);
    if !vm.copy_plain_data_properties(target, source, exclusions) {
        return None;
    }
    note_allocation(vm);
    Some(Value::UNDEFINED)
}

/// The next key of the for-in state `state` where its snapshot is listed, `Value::DELETED` once none is
/// left (which takes the exit); any other state is the general step's.
///
/// # Safety
/// `cx` is the running lane's context.
#[inline]
pub(super) unsafe fn listed_for_in_next(cx: *mut LaneContext, state: Value) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    vm.for_in_step_listed(state)
        .map(|key| key.unwrap_or(Value::DELETED))
}

/// `ToPropertyKey` of the primitive `source`, which the VM converts without guest code. An object's
/// conversion calls its `toString` or `valueOf`, so the general step makes it.
///
/// # Safety
/// `cx` is the running lane's context.
#[inline]
pub(super) unsafe fn primitive_property_key(cx: *mut LaneContext, source: Value) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    if vm.is_object_like(source) {
        return None;
    }
    // SAFETY: the context's program outlives the lane run.
    let program = unsafe { &*(*cx).code };
    let key = vm.to_property_key(program, source).ok()?;
    note_allocation(vm);
    Some(key)
}
