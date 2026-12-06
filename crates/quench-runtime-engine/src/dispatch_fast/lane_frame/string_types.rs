//! String cases and the lane's type, iterator and naming hosts.

use super::*;

/// The lane context's string-case index for a `StringCaseIndex` row (`case_index_in_lane`): the record's
/// filter, null where the record has none.
#[derive(Clone, Copy)]
pub(super) struct StringCases {
    pub(super) context: *mut (),
    pub(super) filter: *const super::super::string_case_filter::StringCaseFilter,
    pub(super) index: unsafe fn(
        *mut (),
        *const super::super::string_case_filter::StringCaseFilter,
        Value,
        usize,
        usize,
    ) -> u32,
}

/// The `typeof` kind of the heap value `value`, as the VM's `typeof` names it (`Vm::typeof_kind`: an
/// IsHTMLDDA object reads as undefined): the index of its name in `TYPEOF_NAMES`.
///
/// # Safety
/// `cx` is the running lane's context.
pub(super) unsafe fn type_of_in_lane(
    cx: *mut (),
    value: Value,
) -> Option<quench_runtime::staged::value::TypeofKind> {
    let vm = unsafe { vm(cx.cast::<LaneContext>()) };
    let index = quench_runtime::vm::coercion::typeof_name_index(vm.typeof_kind(value));
    Some(quench_runtime::staged::value::TypeofKind::of_index(
        index as u64,
    ))
}

/// The interned `typeof` result string of the name index `name` (`Vm::typeof_names`), which
/// `typeof` yields without allocating.
///
/// # Safety
/// `cx` is the running lane's context.
pub(super) unsafe fn typeof_string_in_lane(cx: *mut (), name: u64) -> Option<Value> {
    let vm = unsafe { vm(cx.cast::<LaneContext>()) };
    vm.atom_state
        .typeof_names
        .get(usize::try_from(name).ok()?)
        .copied()
}

/// SetFunctionName of `function` to the program atom `name` through cache `site`, by the VM's own naming
/// (`Vm::set_function_name`); `None` where it raises.
///
/// # Safety
/// `cx` is the running lane's context.
pub(super) unsafe fn set_function_name_in_lane(
    cx: *mut (),
    function: Value,
    name: u32,
    site: u16,
) -> Option<()> {
    let cx = cx.cast::<LaneContext>();
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    vm.set_function_name(code, function, (name, site)).ok()
}

/// Whether `value` is an object of any kind the VM admits as an iterator result (`Vm::is_object_like`),
/// for `RequireIteratorResult`'s object arm (`LaneFrame::object_like`).
///
/// # Safety
/// `cx` is the running lane's context.
#[inline(always)]
pub(super) unsafe fn object_like_in_lane(cx: *mut (), value: Value) -> bool {
    unsafe { vm(cx.cast::<LaneContext>()) }.is_object_like(value)
}

/// `IteratorCleanupPush` in the running VM frame, as the general loop runs it: the iterator to close if
/// the loop exits abruptly. A frameless activation keeps it on the lane stack (`LaneStack::iterators`),
/// which its frame takes if it materializes.
///
/// # Safety
/// `cx` is the running lane's context.
pub(super) unsafe fn iterator_push_in_lane(cx: *mut (), iterator: Register, done: Register) {
    let cx = cx.cast::<LaneContext>();
    let vm = unsafe { vm(cx) };
    let iterator = quench_runtime::vm::ActiveIterator { iterator, done };
    if let Some(depth) = vm.lanes.lane_stack.activations().len().checked_sub(1) {
        vm.lanes.lane_stack.iterators.push((depth, iterator));
    } else {
        let frame = unsafe { (*cx).frame() };
        vm.call_stack.frames[frame].active_iterators.push(iterator);
    }
}

/// `IteratorCleanupPop` in the running VM frame: the running activation's own entry, the last. `false`
/// where there is none, which the general path raises for.
///
/// # Safety
/// `cx` is the running lane's context.
pub(super) unsafe fn iterator_pop_in_lane(cx: *mut ()) -> bool {
    let cx = cx.cast::<LaneContext>();
    let vm = unsafe { vm(cx) };
    match vm.lanes.lane_stack.activations().len().checked_sub(1) {
        Some(depth) => vm
            .lane_stack
            .iterators
            .pop_if(|(owner, _)| *owner == depth)
            .is_some(),
        None => {
            let frame = unsafe { (*cx).frame() };
            vm.call_stack.frames[frame].active_iterators.pop().is_some()
        }
    }
}
