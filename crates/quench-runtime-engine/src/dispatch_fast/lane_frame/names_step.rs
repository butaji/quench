//! The fast answer of a `Names` row's call-out, by the protocol step it names.

use super::*;

/// The fast answer of a `Names` row's iteration or for-in call-out over its operands (`[first, second]`,
/// the registers the call names in order): the VM's fast arm of the step, which runs no guest code and
/// allocates at most what the general step would. `None` where the general step decides it.
///
/// # Safety
/// `cx` is the running lane's context. Called through `LaneFrame::names`, a constant function pointer
/// in the inlined frame `row_frame` builds, so the call inlines.
#[inline(always)]
pub(super) unsafe fn fast_names_step(
    cx: *mut (),
    call: CallOut,
    [first, second]: [Option<Value>; 2],
) -> Option<Value> {
    use quench_runtime::staged::protocol_classes::ClassStep;
    let vm = unsafe { vm(cx.cast::<LaneContext>()) };
    match call {
        // A built-in iterator whose chain lacks `return` closes with `undefined`.
        CallOut::Protocol {
            step: Protocol::IteratorClose,
            ..
        } => vm
            .iterator_close_absent(second?)
            .then_some(Value::UNDEFINED),
        // The intrinsic values iterator of an array whose iteration is intact, made without looking
        // up or calling `@@iterator`.
        CallOut::Protocol {
            step: Protocol::GetIterator,
            ..
        } => {
            let source = second?;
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
        // The loop's state over the snapshot of an object whose keys the for-in memo lists.
        CallOut::Protocol {
            step: Protocol::ForInStart,
            ..
        } => {
            let source = second?;
            let keys = vm.listed_for_in_keys(source)?;
            let state = vm.for_in_state_in_lane(source, keys);
            // A state may be allocated; a due collection runs at the lane's next safepoint.
            note_allocation(vm);
            Some(state)
        }
        // The next key of a listed snapshot, `Value::DELETED` once none is left (which takes the exit).
        CallOut::ForInNext { .. } => vm
            .for_in_step_listed(second?)
            .map(|key| key.unwrap_or(Value::DELETED)),
        // ToPropertyKey of a primitive: the VM's conversion, which runs no guest code for one. An object's
        // conversion calls its `toString` or `valueOf`, so the general step makes it.
        CallOut::PropertyKey { .. } => {
            let source = second?;
            if vm.is_object_like(source) {
                return None;
            }
            // SAFETY: the context's program outlives the lane run.
            let program = unsafe { &*(*cx.cast::<LaneContext>()).code };
            let key = vm.to_property_key(program, source).ok()?;
            note_allocation(vm);
            Some(key)
        }
        // A template object's cache of the running frame (`Vm::cache_template_object`, `load_template_object`),
        // keyed as the VM keys it. A frameless activation beside the lane leaves the step to the general path.
        CallOut::Protocol {
            step:
                Protocol::Literal(
                    quench_runtime::staged::protocol_literals::LiteralStep::CacheTemplate { site },
                ),
            ..
        } => {
            let frame = unsafe { (*cx.cast::<LaneContext>()).frame() };
            if vm.lane_stack.has_frames() || frame >= vm.frames.len() {
                return None;
            }
            Some(vm.cache_template_object(frame, site, first?))
        }
        CallOut::Protocol {
            step:
                Protocol::Literal(
                    quench_runtime::staged::protocol_literals::LiteralStep::LoadTemplate { site },
                ),
            ..
        } => {
            let frame = unsafe { (*cx.cast::<LaneContext>()).frame() };
            if vm.lane_stack.has_frames() || frame >= vm.frames.len() {
                return None;
            }
            Some(vm.load_template_object(frame, site))
        }
        // `SetFunctionNameKey` (`Vm::set_function_name_key`): the function named by a key, which runs no guest
        // code (a string or symbol key names it; any other key names nothing, as the VM's helper does).
        CallOut::Protocol {
            step: Protocol::Class(ClassStep::SetFunctionNameKey { prefix }),
            ..
        } => {
            let (function, key) = (first?, second?);
            vm.set_function_name_key(function, key, prefix);
            note_allocation(vm);
            Some(Value::UNDEFINED)
        }
        // `DefineComputedField` (`Vm::define_class_field` of the key's conversion): a primitive key converts
        // without guest code, and an object key's `toString` or `valueOf` runs guest code, so it takes the
        // general step. A proxy target's define runs its trap, and a keeping activation beside the lane
        // holds registers that are not the frame's, so both leave to the general step too.
        CallOut::Protocol {
            step: Protocol::Class(ClassStep::DefineComputedField { key: key_register }),
            ..
        } => {
            if vm.lane_stack.has_frames() {
                return None;
            }
            let (value, object) = (first?, second?);
            if vm.proxy_parts(object).is_some() {
                return None;
            }
            // SAFETY: the context's program outlives the lane run, and its registers are the running frame's.
            let (program, source) = unsafe {
                let context = cx.cast::<LaneContext>();
                (&*(*context).code, (*context).registers.get(key_register))
            };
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
        // `CopyDataProperties` (`Vm::copy_plain_data_properties`): a plain copy runs no guest code and cannot
        // throw; a copy it declines leaves to the row's miss, which takes the general step. The exclusions are
        // the running frame's registers, so a keeping activation beside the lane leaves the copy to its miss.
        CallOut::Protocol {
            step:
                Protocol::Literal(
                    quench_runtime::staged::protocol_literals::LiteralStep::CopyDataProperties {
                        exclusions,
                    },
                ),
            ..
        } => {
            if vm.lane_stack.has_frames() {
                return None;
            }
            let (target, source) = (first?, second?);
            // SAFETY: as for `DefineComputedField`.
            let exclusions = unsafe { (*cx.cast::<LaneContext>()).registers }.get(exclusions);
            if !vm.copy_plain_data_properties(target, source, exclusions) {
                return None;
            }
            note_allocation(vm);
            Some(Value::UNDEFINED)
        }
        // A spread onto the literal's array with no elisions before it, from a source whose
        // iteration runs no guest code: the append defines no register, so its value is unused.
        CallOut::Protocol {
            step:
                Protocol::AppendArray {
                    length: 0,
                    spread: true,
                },
            ..
        } => {
            let (array, source) = (first?, second?);
            if !vm.spread_intact_in_place(array, source) {
                return None;
            }
            note_allocation(vm);
            Some(Value::UNDEFINED)
        }
        _ => None,
    }
}
