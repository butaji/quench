//! The receiver-binding leaf getter: a getter run as a leaf call in the lane's window.

use super::*;

/// A receiver-binding leaf getter `target` (`THIS_LEAF`, `CONTEXT_LEAF`) run as a leaf call with no
/// values, the read record at `ip` its call: its return writes the record's `a` and resumes at
/// `following(ip)`, as the plain return does (the other forms rebind `this` from the record's `c`, a
/// `GetField`'s site). `None` where the cache does not hold the target's entry in place (the leaf names
/// its cache entry, which must stay put while it runs).
///
/// # Safety
/// `cx` is the running lane's context, with no leaf running; `target` passed the frame's plain
/// admission (running program, no `with` scope, room by `plain_room`); `this` is its binding.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) unsafe fn leaf_getter(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    this: Value,
) -> Option<(Registers, Ip)> {
    let vm = unsafe { vm(cx) };
    debug_assert!(
        unsafe { (*cx).leaf.call }.is_null(),
        "a getter's read materializes a running leaf first"
    );
    let form = target.entry.leaf_form();
    // SAFETY: as `Vm::script_call_entry`; read in place before anything touches the cache, and
    // nothing in the leaf resolves a target or collects.
    let entry = unsafe { &*vm.script_call_entry(target.callee)? };
    if entry.entry != target.entry
        || entry.function != target.function
        || !std::ptr::eq(entry.view, target.view)
    {
        return None;
    }
    Some(unsafe { enter_getter_leaf(cx, vm, r, ip, entry, form, this) })
}

/// `leaf_getter`'s leaf call of the cached `entry` in the window at the top of the lane's stack, the
/// read record at `ip` its call.
///
/// # Safety
/// As `leaf_getter`'s: `plain_room` proved the admitted room, which the stack's length covers only once
/// the leaf is materialized; no collection runs before.
#[inline]
unsafe fn enter_getter_leaf(
    cx: *mut LaneContext,
    vm: &mut Vm,
    r: Registers,
    ip: Ip,
    entry: &ScriptCallTarget,
    form: LeafForm,
    this: Value,
) -> (Registers, Ip) {
    unsafe {
        let window = Registers(vm.lane_stack.values.top());
        lane_enter_leaf(
            cx,
            AdmittedWindow::of(entry, std::ptr::null(), 0),
            window,
            LeafEntryArgs {
                call: ip,
                caller: r,
                target: entry,
                form,
                argc: 0,
                this,
                caller_program: None,
                checked: false,
            },
        )
    }
}
