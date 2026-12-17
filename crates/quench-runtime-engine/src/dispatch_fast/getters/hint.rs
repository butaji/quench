//! Where a `GetField` site takes its getter hint: the own field the getter returns.

use super::*;
use quench_runtime::vm::Rests;

/// Makes the own field `slot` of `base`, which the record's getter returns, the hint of the
/// `GetField` record at `ip`, in place of the one it holds; whether the record holds it.
pub(crate) fn set_getter_hint(cx: *mut LaneContext, vm: &mut Vm, ip: Ip, site: usize, atom: Atom, base: Value, slot: u16) -> bool {
    if crate::dispatch_fast::quickening::field_site_at(cx, ip)
        .view()
        .is_none()
    {
        return false;
    }
    let Some((rests, index, dependency)) = getter_hint_entry(vm, ip, site, atom, base) else {
        return false;
    };
    set_target_hint(cx, ip, quench_edge::ShapeId::from_raw(GETTER_HINT), index, dependency);
    let refresh = lane_row!(row_get_field_getter_refresh);
    bake_hint_answer(cx, ip, quench_edge::ShapeId::from_raw(GETTER_HINT), index, vm.receiver_layout_hint(base), rests, u64::from(slot), refresh)
}

/// The hold of the getter hint for `base` at the `GetField` record `ip`: the receiver's rests, the
/// hint's link and the dependency it holds (`hold_getter_hint`).
fn getter_hint_entry(vm: &mut Vm, ip: Ip, site: usize, atom: Atom, base: Value) -> Option<(Rests, u16, quench_rows::Dep)> {
    // SAFETY: `ip` is a `GetField` record of a live view.
    let i = unsafe { &*ip };
    let owned = (unsafe { i.operand.field.shape } == quench_edge::ShapeId::from_raw(GETTER_HINT)).then(|| i.call_link.get());
    let rests = vm.accessor_rests(base, atom, site)?;
    let index = vm.hold_getter_hint(owned, base, NO_CALL_LINK)?;
    let dependency = vm.getter_hint_dependency(index)?;
    Some((rests, index, dependency))
}
