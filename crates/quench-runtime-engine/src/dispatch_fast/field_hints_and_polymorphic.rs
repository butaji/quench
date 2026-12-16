//! dispatch_fast: field hints and polymorphic.
#![allow(unused_imports)]
use super::*;
use quench_edge::ShapeId;
use super::quickening::{FieldSite, PROGRAM_TEXT};
use quench_runtime::vm::Rests;

/// Makes the own field entry `entry` the hint of the field read/store record at `ip`
/// (`LaneInstruction::field_hint`). A held loop header's `call_link` names its site
/// (`header_site_in_lane`), and such a record keeps no hint: an empty hint's link is
/// `NO_CALL_LINK`, a held one's shape a recorded one.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn set_field_hint(cx: *mut LaneContext, ip: Ip, entry: quench_runtime::vm::FieldCache) {
    set_record_hint(cx, ip, ShapeId::from_raw(entry.receiver), entry.staged_slot());
}

/// Makes inherited entry `index` the hint of the `GetField` record at `ip`
/// (`Vm::hinted_inherited_field_hit`), where `call_link` can name it. It rests on the holder's
/// shape its constant was read under (`Vm::inherited_hint_dependency`), or on the program text
/// where its answer is an absent name.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn set_inherited_hint(cx: *mut LaneContext, ip: Ip, index: u32) {
    if let Ok(index) = u16::try_from(index)
        && index != NO_CALL_LINK
    {
        // SAFETY: the context's VM outlives the lane run.
        let vm = unsafe { &*(*cx).vm };
        let dependency = vm.inherited_hint_dependency(index).unwrap_or(PROGRAM_TEXT);
        set_target_hint(cx, ip, ShapeId::from_raw(INHERITED_HINT), index, dependency);
    }
}

/// Makes the prototype's answer `hold` keeps (`Vm::hold_holder_hint`, `Vm::hold_primitive_hint`)
/// the hint of the `GetField` record at `ip`, in place of the one it holds, which `hold` takes.
/// Out of line, so the reads that keep their hint keep their registers.
#[cold]
#[inline(never)]
pub(super) fn set_prototype_hint(cx: *mut LaneContext, ip: Ip, refresh: LaneRow, hold: impl FnOnce(Option<u16>) -> Option<u16>) {
    // SAFETY: `ip` is a `GetField` record of a live view.
    let i = unsafe { &*ip };
    // A record baked over `refresh` (`bake_hint_answer`) still names its hint by its link: its refresh replaces that
    // hint in place, so the site's fact keeps its index and the hint table does not grow per retirement.
    let baked = crate::dispatch_fast::quickening::field_site_at(cx, ip)
        .baked_over()
        .is_some_and(|unheld| unheld.kind() == refresh.kind());
    let owned = (baked || unsafe { i.operand.field.shape } == ShapeId::from_raw(HOLDER_HINT)).then(|| i.call_link.get());
    if let Some(index) = hold(owned) {
        // SAFETY: the context's VM outlives the lane run.
        let vm = unsafe { &*(*cx).vm };
        if let Some(dependency) = vm.holder_hint_dependency(index) {
            set_target_hint(cx, ip, ShapeId::from_raw(HOLDER_HINT), index, dependency);
        }
    }
}

/// Writes a field record's layout hint, `shape` and `link`. The site's fact rests on the receiver's shape (`Dep::shape`), which the
/// registry retires with it. A hint whose site refuses the fact is not written; the record keeps
/// its generic hint.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn set_record_hint(cx: *mut LaneContext, ip: Ip, shape: ShapeId, link: u16) {
    write_hint(cx, ip, shape, link, |site| site.publish_shape(shape));
}

/// Writes a field record's target hint (an entry of a hint table), `shape` and `link`. Its site's fact rests on `dependency`: the prototype shape the hint read through (`Dep::prototype`), and
/// the record subscribes to it, so a write to that shape resets the record's hint at the write (`RecordHint`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn set_target_hint(cx: *mut LaneContext, ip: Ip, shape: ShapeId, link: u16, dependency: quench_rows::Dep) {
    write_hint(cx, ip, shape, link, |site| {
        site.publish_target(u32::from(link), dependency) && site.subscribe_hint(dependency)
    });
}

/// The one writer of a field record's hint: `publish` publishes the site's fact first, so the registry retires the
/// hint with the assumption it rests on. A refused fact writes nothing.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn write_hint(cx: *mut LaneContext, ip: Ip, shape: ShapeId, link: u16, publish: impl FnOnce(FieldSite) -> bool) {
    let site = crate::dispatch_fast::quickening::field_site_at(cx, ip);
    if publish(site) {
        // SAFETY: as `requicken`; `ip` is a field read/store record of a live view.
        unsafe {
            (*ip.cast_mut()).operand.field.shape = shape;
            (*ip).call_link.set(link);
        }
    }
}

/// Holds `value`, the `holder` prototype's answer a primitive `GetField` record's refresh read, as its hint, and bakes
/// it into the record: `mode` holds the answer's bits and the record takes the `held` row, which reads them with no
/// hint lookup. The hint's prototype dependency resets the hint (`LaneView::reset_field_hint`), which takes the record
/// back to the `refresh` row it was baked over.
#[cold]
#[inline(never)]
pub(super) fn hold_primitive_answer(cx: *mut LaneContext, ip: Ip, i: &LaneInstruction, value: Value, holder: Value, refresh: LaneRow, held: LaneRow) {
    let vm = unsafe { vm(cx) };
    let mut index = None;
    set_prototype_hint(cx, ip, refresh, |owned| {
        index = vm.hold_primitive_hint(owned, Atom::from_raw(i.imm()), holder, value, NO_CALL_LINK);
        index
    });
    let Some(index) = index else { return };
    // SAFETY: `ip` is the primitive record; a write of its hint leaves its link at the index held.
    if i.call_link.get() != index || unsafe { i.operand.field.shape } != ShapeId::from_raw(HOLDER_HINT) {
        return;
    }
    let Some(rests) = vm.primitive_rests(holder) else { return };
    let site = crate::dispatch_fast::quickening::field_site_at(cx, ip);
    if !(site.subscribe_rests(vm, rests) && site.bake_hint(refresh)) {
        return;
    }
    // SAFETY: as `requicken`; the answer is written before the held row that reads it is installed.
    unsafe { (*ip.cast_mut()).mode = value.to_bits() };
    requicken(cx, ip, held, crate::dispatch_fast::rewrite::Why::INSTALL);
}

/// Bakes the answer of the hint `index` the record at `ip` holds (`hold_primitive_answer`'s template) into the
/// record: `layout`, the receiver's layout, becomes the record's own word, which the held row compares, and
/// `answer` its `mode`. The record holds `rests`, the fact its entry rests on, so it retires with that fact and
/// resets to `refresh` (`LaneView::reset_field_hint`). Only a record whose word still holds `marker` and whose link
/// is `index` is baked. `layout` `None` bakes nothing. Whether the record was baked.
#[cold]
#[inline(never)]
pub(super) fn bake_hint_answer(cx: *mut LaneContext, ip: Ip, marker: ShapeId, index: u16, layout: Option<quench_edge::LayoutId>, rests: Rests, answer: u64, refresh: LaneRow) -> bool {
    let Some(layout) = layout else { return false };
    // SAFETY: `ip` is a field record of a live view.
    let i = unsafe { &*ip };
    if unsafe { i.operand.field.shape } != marker || i.call_link.get() != index {
        return false;
    }
    let site = crate::dispatch_fast::quickening::field_site_at(cx, ip);
    // SAFETY: the context's VM outlives the lane run.
    let vm = unsafe { vm(cx) };
    if !(site.subscribe_rests(vm, rests) && site.bake_hint(refresh)) {
        return false;
    }
    // SAFETY: as `requicken`; the answer is written with the layout the held row compares.
    unsafe {
        (*ip.cast_mut()).operand.field.shape = ShapeId::from_raw(layout.raw());
        (*ip.cast_mut()).mode = answer;
    }
    true
}

/// Holds `value`, the answer the prototype of `object` gave a monomorphic held read's refresh, as the hint of the
/// record at `ip` and bakes it (`bake_hint_answer`), then returns the record to `held`, the held row that reads the
/// baked answer: a refresh that stayed on the refresh row would re-hold a hint on every read. `refresh` is the row
/// the baked record resets to when the fact its answer rests on changes.
#[cold]
#[inline(never)]
pub(super) fn hold_holder_answer(cx: *mut LaneContext, ip: Ip, i: &LaneInstruction, object: Value, value: Value, refresh: LaneRow, held: LaneRow) {
    let vm = unsafe { vm(cx) };
    if second_layout(vm, i, object) {
        if let Some(rests) = vm.holder_rests(object) {
            widen_to_arms(cx, vm, ip, object, value, rests);
        }
        return;
    }
    let mut index = None;
    set_prototype_hint(cx, ip, refresh, |owned| {
        index = vm.hold_holder_hint(owned, Atom::from_raw(i.imm()), object, value, NO_CALL_LINK);
        index
    });
    if let Some(index) = index
        && let Some(rests) = vm.holder_rests(object)
        && bake_hint_answer(cx, ip, ShapeId::from_raw(HOLDER_HINT), index, vm.receiver_layout_hint(object), rests, value.to_bits(), refresh)
    {
        requicken(cx, ip, held, crate::dispatch_fast::rewrite::Why::INSTALL);
    }
}

/// Whether the held record `i`, baked for one receiver layout, now reads a receiver of another: its word is a
/// layout (below `FIRST_HINT_SHAPE`), not `object`'s. Such a site is polymorphic; re-baking it for each receiver
/// would retire and re-hold its hint on every read.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn second_layout(vm: &Vm, i: &LaneInstruction, object: Value) -> bool {
    // SAFETY: the view writes `field` for every `GetField` record.
    let baked = unsafe { i.operand.field.shape }.raw();
    baked < FIRST_HINT_SHAPE && vm.receiver_layout_hint(object).is_some_and(|layout| layout.raw() != baked)
}

/// Moves the held record at `ip`, which met a second receiver layout, to the polymorphic row (`POLYMORPHIC_SITE`),
/// whose arms hold one baked answer per layout (`bake_arm`): its baked answer is retired first (`FieldSite::retire_baked_hint`), and `value`, the prototype's answer for `object`, is its first arm.
#[cold]
#[inline(never)]
fn widen_to_arms(cx: *mut LaneContext, vm: &mut Vm, ip: Ip, object: Value, value: Value, rests: Rests) {
    crate::dispatch_fast::quickening::field_site_at(cx, ip).retire_baked_hint();
    requicken(cx, ip, lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, POLYMORPHIC_SITE, false), crate::dispatch_fast::rewrite::Why::WIDEN);
    bake_arm(cx, vm, ip, object, value, rests);
}

/// The prototype's answer for `object` at a polymorphic record whose site keeps no polymorphic entries (one
/// widened from a held or inherited read, `widen_to_arms`): the site's holder entry, else the inherited entry
/// past the immediate prototype, baked as the record's arm for `object`'s layout.
#[cold]
#[inline(never)]
fn prototype_arm(cx: *mut LaneContext, ip: Ip, object: Value) -> Option<Value> {
    // SAFETY: as `hashed_entry`.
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

/// The polymorphic read of `object` by the `GetField` record at `ip` (`RETURNING_FIELD_POLYMORPHIC`):
/// its hint, the last own entry that answered it, first, then the site's inline entries, whose own
/// hit becomes the hint; with whether a prototype's entry answered, which no hint holds.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn polymorphic_read(
    cx: *mut LaneContext,
    vm: &mut Vm,
    code: &ResidualProgram,
    ip: Ip,
    object: Value,
) -> Option<(Value, bool)> {
    use quench_runtime::vm::object::PolymorphicHit;
    // SAFETY: `ip` is a `GetField` record of a live view.
    let i = unsafe { &*ip };
    let (value, hit) = vm.hinted_polymorphic_field_hit(code, object, i.c, i.field_hint())?;
    if let Some(hint) = hit.hint() {
        first_layout_hint(cx, ip, i, hint);
    }
    Some((value, matches!(hit, PolymorphicHit::Holder(_))))
}

/// Most arms a polymorphic record bakes: one per receiver layout it has met, as the hint table's arms were.
const BAKED_ARMS: usize = 4;

/// The bits of a record's `mode` that hold the arm span's count; the bits below hold its start index.
const ARM_COUNT_SHIFT: u32 = u32::BITS;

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
    let Some((value, hit)) = vm.hinted_polymorphic_field_hit(code, object, i.c, i.field_hint()) else {
        return prototype_arm(cx, ip, object);
    };
    match hit {
        PolymorphicHit::Own { .. } => {
            if !holds_arms(i) && let Some(hint) = hit.hint() {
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

/// The own hit `hint` becomes the polymorphic record's hint where it holds none yet. The hint only moves monotonely: a
/// hit of another layout is the site's inline entries' to answer, so receivers that alternate layouts never rewrite
/// the record, nor republish its fact, per read.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn first_layout_hint(cx: *mut LaneContext, ip: Ip, i: &LaneInstruction, hint: quench_runtime::vm::FieldCache) {
    if i.field_hint().receiver == quench_runtime::vm::NO_FIELD_RECEIVER {
        set_field_hint(cx, ip, hint);
    }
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
    let arms = crate::dispatch_fast::quickening::field_site_at(cx, ip).view()?.baked_arms.borrow();
    arms.get(span)?.iter().find(|arm| arm.0 == layout.raw()).map(|arm| Value::from_bits(arm.1))
}

/// The arms the polymorphic record at `ip` holds, copied out, so a new arm can join them in the table.
fn held_arms(view: &quench_runtime::vm::engine_types::LaneView, ip: Ip) -> Vec<(u32, u64)> {
    // SAFETY: `ip` is a live `GetField` record of `view`.
    let span = arms_span(unsafe { &*ip });
    span.and_then(|span| view.baked_arms.borrow().get(span).map(<[_]>::to_vec)).unwrap_or_default()
}

/// Bakes the prototype's answer `value` of `object` as an arm of the polymorphic record at `ip` (`baked_arm_hit`): the
/// arm is the receiver's layout with the answer, and the prototype's shape its dependency (`Dep::prototype`), whose
/// retirement resets the record to its polymorphic row, and `rests`, the fact the answer rests on (`Vm::holder_rests`,
/// `Vm::inherited_rests`). The record keeps its other arms; past `BAKED_ARMS` it keeps none.
#[cold]
#[inline(never)]
fn bake_arm(cx: *mut LaneContext, vm: &mut Vm, ip: Ip, object: Value, value: Value, rests: Rests) {
    let Some((layout, shape)) = vm.arm_holder(object) else { return };
    let site = crate::dispatch_fast::quickening::field_site_at(cx, ip);
    let Some(view) = site.view() else { return };
    let Some(arms) = arms_with(view, ip, layout.raw(), value.to_bits()) else { return };
    let dependency = quench_rows::Dep::prototype(shape.raw());
    if !(site.publish_target(view.baked_arms.borrow().len() as u32, dependency)
        && site.subscribe_rests(vm, rests)
        && site.bake_hint(lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, POLYMORPHIC_SITE, false)))
    {
        return;
    }
    write_arms(ip, view, arms);
}

/// The arms `ip` holds once the arm of `layout` is `value`: the held arms but `layout`'s own, then
/// that arm. `None` past `BAKED_ARMS`, which keeps none.
fn arms_with(view: &quench_runtime::vm::engine_types::LaneView, ip: Ip, layout: u32, value: u64) -> Option<Vec<(u32, u64)>> {
    let mut arms: Vec<(u32, u64)> = held_arms(view, ip).into_iter().filter(|arm| arm.0 != layout).collect();
    arms.push((layout, value));
    (arms.len() <= BAKED_ARMS).then_some(arms)
}

/// Appends `arms` to `view`'s baked table and names their span in the `GetField` record at `ip`,
/// the record's word written only after the span it names is in place.
fn write_arms(ip: Ip, view: &quench_runtime::vm::engine_types::LaneView, arms: Vec<(u32, u64)>) {
    let mut table = view.baked_arms.borrow_mut();
    let Ok(start) = u32::try_from(table.len()) else { return };
    let count = arms.len() as u64;
    table.extend(arms);
    drop(table);
    // SAFETY: as `requicken`; the span is written before the shape that names it.
    unsafe {
        (*ip.cast_mut()).mode = u64::from(start) | (count << ARM_COUNT_SHIFT);
        (*ip.cast_mut()).operand.field.shape = ShapeId::from_raw(ARMS_HINT);
    }
}

/// The hashed entries of the `GetField` record at `ip` (`HASHED_SITE`): the site's hashed entries
/// past the inline ones, own or of the immediate prototype (`Vm::polymorphic_field_hit`), as an AST
/// walk reads `type` of a node of any of dozens of shapes. Any other read takes `lane_get_field`.
pub(super) fn hashed_entry(cx: *mut LaneContext, ip: Ip, object: Value) -> Option<Value> {
    // SAFETY: the context's program outlives the lane run; `ip` is a live `GetField` record.
    let code = unsafe { &*(*cx).code };
    let i = unsafe { &*ip };
    unsafe { vm(cx) }.polymorphic_field_hit(code, object, i.c)
}

/// The site's primary holder entry of `object` (`HOLDER_SITE`): a direct object's record
/// (`Vm::primary_holder_field_hit`), else a receiver any heap cell holds, such as a function whose
/// prototype holds the method (`Vm::cell_holder_field_hit`), as `f.apply`. Holds no hint.
pub(super) fn holder_entry(cx: *mut LaneContext, ip: Ip, object: Value) -> Option<Value> {
    // SAFETY: as `hashed_entry`.
    let code = unsafe { &*(*cx).code };
    let i = unsafe { &*ip };
    let vm = unsafe { vm(cx) };
    if object.direct_object_index().is_some() {
        vm.primary_holder_field_hit(code, object, i.c)
    } else {
        vm.cell_holder_field_hit(code, object, i.c)
    }
}

/// The initial and retired state of a read through the inherited chain.
pub(super) const fn inherited_walk_row() -> LaneRow {
    lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, INHERITED_WALK_SITE, false)
}

/// The inherited entry of `object` walked past its immediate prototype (`INHERITED_WALK_SITE`): the
/// entry that answers is the record's inherited hint, and its answer is baked into the record, which
/// holds the entry's fact (`Vm::inherited_rests`) as the entry does, and moves to the inherited row that reads the
/// baked answer; a receiver of a second layout widens the record to arms (`widen_to_arms`).
pub(super) fn inherited_entry(cx: *mut LaneContext, ip: Ip, object: Value) -> Option<Value> {
    // SAFETY: as `hashed_entry`.
    let code = unsafe { &*(*cx).code };
    let i = unsafe { &*ip };
    let vm = unsafe { vm(cx) };
    let (value, entry) = vm.inherited_field_entry_hit(code, object, i.c)?;
    let rests = vm.inherited_rests(entry);
    if let Some(rests) = rests && second_layout(vm, i, object) {
        widen_to_arms(cx, vm, ip, object, value, rests);
        return Some(value);
    }
    set_inherited_hint(cx, ip, entry);
    let refresh = inherited_walk_row();
    let base = quench_runtime::bytecode::FieldBase(i.b);
    if let Some(rests) = rests
        && let Ok(index) = u16::try_from(entry)
        && bake_hint_answer(cx, ip, ShapeId::from_raw(INHERITED_HINT), index, vm.receiver_layout_hint(object), rests, value.to_bits(), refresh)
    {
        let held = super::field_tier_rows::single_tier_row(FieldSiteTier::Inherited, base, refresh);
        requicken(cx, ip, held, crate::dispatch_fast::rewrite::Why::INSTALL);
    }
    Some(value)
}
