//! dispatch_fast: baked polymorphic prototype arms.
#![allow(unused_imports)]
use super::*;
use super::quickening::FieldSite;
use quench_edge::ShapeId;
use quench_runtime::vm::Rests;

/// Most arms a polymorphic record bakes: one per receiver layout it has met, as the hint table's arms were.
const BAKED_ARMS: usize = 4;

/// The bits of a record's `mode` that hold the arm span's count; the bits below hold its start index.
const ARM_COUNT_SHIFT: u32 = u32::BITS;

/// Moves the held record at `ip`, which met a second receiver layout, to the polymorphic row (`POLYMORPHIC_SITE`),
/// whose arms hold one baked answer per layout (`bake_arm`): its baked answer is retired first (`FieldSite::retire_baked_hint`), and `value`, the prototype's answer for `object`, is its first arm.
#[cold]
#[inline(never)]
pub(super) fn widen_to_arms(
    cx: *mut LaneContext,
    vm: &mut Vm,
    ip: Ip,
    object: Value,
    value: Value,
    rests: Rests,
) {
    crate::dispatch_fast::quickening::field_site_at(cx, ip).retire_baked_hint();
    requicken(
        cx,
        ip,
        lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, POLYMORPHIC_SITE, false),
        crate::dispatch_fast::rewrite::Why::WIDEN,
    );
    bake_arm(cx, vm, ip, object, value, rests);
}

/// The prototype's answer for `object` at a polymorphic record whose site keeps no polymorphic entries (one
/// widened from a held or inherited read, `widen_to_arms`): the site's holder entry, else the inherited entry
/// past the immediate prototype, baked as the record's arm for `object`'s layout.
#[cold]
#[inline(never)]
fn prototype_arm(cx: *mut LaneContext, ip: Ip, object: Value) -> Option<Value> {
    // SAFETY: `cx`'s code and `ip` outlive the running lane activation.
    let code = unsafe { &*(*cx).code };
    let i = unsafe { &*ip };
    let vm = unsafe { vm(cx) };
    if let Some(value) = holder_entry(cx, ip, object) {
        if let Some(rests) = vm.holder_rests(object) {
            bake_arm(cx, vm, ip, object, value, rests);
        }
        return Some(value);
    }
    let (value, entry) = vm.inherited_field_entry_hit(code, object, i.c)?;
    if let Some(rests) = vm.inherited_rests(entry) {
        bake_arm(cx, vm, ip, object, value, rests);
    }
    Some(value)
}

/// The polymorphic read of `object` by the `GetField` record at `ip` (`FieldPlan::Hinted`,
/// `POLYMORPHIC_SITE`): a baked arm of the record whose layout is the receiver's (`baked_arm_hit`), else the
/// site's inline entries, own or of the immediate prototype (`hinted_polymorphic_field_hit`). An own hit becomes
/// the record's hint; a prototype's hit is baked as an arm (`bake_arm`).
#[inline]
pub(super) fn polymorphic_entry(cx: *mut LaneContext, ip: Ip, object: Value) -> Option<Value> {
    use quench_runtime::vm::object::PolymorphicHit;
    // SAFETY: the context's program outlives the lane run; `ip` is a live `GetField` record.
    let code = unsafe { &*(*cx).code };
    let vm = unsafe { vm(cx) };
    if let Some(value) = baked_arm_hit(cx, vm, ip, object) {
        return Some(value);
    }
    let i = unsafe { &*ip };
    let Some((value, hit)) = vm.hinted_polymorphic_field_hit(code, object, i.c, i.field_hint())
    else {
        return prototype_arm(cx, ip, object);
    };
    match hit {
        PolymorphicHit::Own { .. } => {
            if !holds_arms(i)
                && let Some(hint) = hit.hint()
            {
                first_layout_hint(cx, ip, i, hint);
            }
        }
        PolymorphicHit::Holder(_) => {
            if let Some(rests) = vm.holder_rests(object) {
                bake_arm(cx, vm, ip, object, value, rests);
            }
        }
        PolymorphicHit::Hint => {}
    }
    Some(value)
}

/// Whether the record holds baked arms (`ARMS_HINT`), which its mode's span names.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn holds_arms(i: &LaneInstruction) -> bool {
    // SAFETY: the view writes `field` for every `GetField` record, the only records whose handlers read it.
    (unsafe { i.operand.field.shape }) == ShapeId::from_raw(ARMS_HINT)
}

/// The span of `LaneView::baked_arms` the record's mode names, while it holds arms.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn arms_span(i: &LaneInstruction) -> Option<std::ops::Range<usize>> {
    if !holds_arms(i) {
        return None;
    }
    let start = i.mode as u32 as usize;
    let count = (i.mode >> ARM_COUNT_SHIFT) as u32 as usize;
    Some(start..start + count)
}

/// The arm of the polymorphic record at `ip` for the receiver of `object`'s layout: its baked answer, compared with
/// each arm of the record's span. No hint table is read.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn baked_arm_hit(cx: *mut LaneContext, vm: &Vm, ip: Ip, object: Value) -> Option<Value> {
    // SAFETY: `ip` is a live `GetField` record.
    let span = arms_span(unsafe { &*ip })?;
    let layout = vm.receiver_layout_hint(object)?;
    let arms = crate::dispatch_fast::quickening::field_site_at(cx, ip)
        .view()?
        .baked_arms
        .borrow();
    arms.get(span)?
        .iter()
        .find(|arm| arm.0 == layout.raw())
        .map(|arm| Value::from_bits(arm.1))
}

/// The arms the polymorphic record at `ip` holds, copied out, so a new arm can join them in the table.
fn held_arms(view: &quench_runtime::vm::engine_types::LaneView, ip: Ip) -> Vec<(u32, u64)> {
    // SAFETY: `ip` is a live `GetField` record of `view`.
    let span = arms_span(unsafe { &*ip });
    span.and_then(|span| view.baked_arms.borrow().get(span).map(<[_]>::to_vec))
        .unwrap_or_default()
}

/// Bakes the prototype's answer `value` of `object` as an arm of the polymorphic record at `ip` (`baked_arm_hit`): the
/// arm is the receiver's layout with the answer, and the prototype's shape its dependency (`Dep::prototype`), whose
/// retirement resets the record to its polymorphic row, and `rests`, the fact the answer rests on (`Vm::holder_rests`,
/// `Vm::inherited_rests`). The record keeps its other arms; past `BAKED_ARMS` it keeps none.
#[cold]
#[inline(never)]
fn bake_arm(
    cx: *mut LaneContext,
    vm: &mut Vm,
    ip: Ip,
    object: Value,
    value: Value,
    rests: Rests,
) {
    let Some((layout, shape)) = vm.arm_holder(object) else {
        return;
    };
    let site = crate::dispatch_fast::quickening::field_site_at(cx, ip);
    let Some(view) = site.view() else { return };
    let Some(arms) = arms_with(view, ip, layout.raw(), value.to_bits()) else {
        return;
    };
    let dependency = quench_rows::Dep::prototype(shape.raw());
    if !(site.publish_target(view.baked_arms.borrow().len() as u32, dependency)
        && site.subscribe_rests(vm, rests)
        && site.bake_hint(
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, POLYMORPHIC_SITE, false),
        ))
    {
        return;
    }
    write_arms(ip, view, arms);
}

/// The arms `ip` holds once the arm of `layout` is `value`: the held arms but `layout`'s own, then
/// that arm. `None` past `BAKED_ARMS`, which keeps none.
fn arms_with(
    view: &quench_runtime::vm::engine_types::LaneView,
    ip: Ip,
    layout: u32,
    value: u64,
) -> Option<Vec<(u32, u64)>> {
    let mut arms: Vec<(u32, u64)> = held_arms(view, ip)
        .into_iter()
        .filter(|arm| arm.0 != layout)
        .collect();
    arms.push((layout, value));
    (arms.len() <= BAKED_ARMS).then_some(arms)
}

/// Appends `arms` to `view`'s baked table and names their span in the `GetField` record at `ip`,
/// the record's word written only after the span it names is in place.
fn write_arms(
    ip: Ip,
    view: &quench_runtime::vm::engine_types::LaneView,
    arms: Vec<(u32, u64)>,
) {
    let mut table = view.baked_arms.borrow_mut();
    let Ok(start) = u32::try_from(table.len()) else {
        return;
    };
    let count = arms.len() as u64;
    table.extend(arms);
    drop(table);
    // SAFETY: as `requicken`; the span is written before the shape that names it.
    unsafe {
        (*ip.cast_mut()).mode = u64::from(start) | (count << ARM_COUNT_SHIFT);
        (*ip.cast_mut()).operand.field.shape = ShapeId::from_raw(ARMS_HINT);
    }
}
