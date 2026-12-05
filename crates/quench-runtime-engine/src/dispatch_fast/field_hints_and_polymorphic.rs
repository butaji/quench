//! dispatch_fast: field hints and polymorphic.
#![allow(unused_imports)]
use super::*;

/// The arms a polymorphic holder hint keeps, each a 16-bit field of the record's `mode` (`hold_holder_arm`).
const HOLDER_ARMS: u32 = 4;
const ARM_BITS: u32 = 16;
const ARM_MASK: u64 = 0xffff;

/// Makes the own field entry `entry` the hint of the field read/store record at `ip`
/// (`LaneInstruction::field_hint`). A held loop header's `call_link` names its site
/// (`header_site_in_lane`), and such a record keeps no hint: an empty hint's link is
/// `NO_CALL_LINK`, a held one's shape a recorded one.
#[inline(always)]
pub(super) fn set_field_hint(ip: Ip, entry: quench_runtime::vm::FieldCache) {
    set_record_hint(ip, entry.receiver, entry.slot);
}

/// Makes inherited entry `index` the hint of the `GetField` record at `ip`
/// (`Vm::hinted_inherited_field_hit`), where `call_link` can name it.
#[inline(always)]
pub(super) fn set_inherited_hint(ip: Ip, index: u32) {
    if let Ok(index) = u16::try_from(index)
        && index != NO_CALL_LINK
    {
        set_record_hint(ip, INHERITED_HINT, index);
    }
}

/// Makes the prototype's answer `hold` keeps (`Vm::hold_holder_hint`, `Vm::hold_string_hint`)
/// the hint of the `GetField` record at `ip`, in place of the one it holds, which `hold` takes.
/// Out of line, so the reads that keep their hint keep their registers.
#[cold]
#[inline(never)]
pub(super) fn set_prototype_hint(ip: Ip, hold: impl FnOnce(Option<u16>) -> Option<u16>) {
    if holds_loop_site(ip) {
        return;
    }
    // SAFETY: `ip` is a `GetField` record of a live view.
    let i = unsafe { &*ip };
    let owned = (unsafe { i.operand.field.shape } == HOLDER_HINT).then(|| i.call_link.get());
    if let Some(index) = hold(owned) {
        set_record_hint(ip, HOLDER_HINT, index);
    }
}

/// Writes a field record's hint, `shape` and `link`, unless it is a held loop header
/// (`holds_loop_site`).
#[inline(always)]
pub(super) fn set_record_hint(ip: Ip, shape: u32, link: u16) {
    if !holds_loop_site(ip) {
        // SAFETY: as `requicken`; `ip` is a field read/store record of a live view.
        unsafe {
            (*ip.cast_mut()).operand.field.shape = shape;
            (*ip).call_link.set(link);
        }
    }
}

/// Whether the field record at `ip` is a held loop header's, whose `call_link` names its
/// site (`header_site_in_lane`), so it keeps no hint: an empty hint's link is `NO_CALL_LINK`,
/// and a held one's shape a recorded one, `INHERITED_HINT` or `HOLDER_HINT`.
#[inline(always)]
pub(super) fn holds_loop_site(ip: Ip) -> bool {
    // SAFETY: `ip` is a field read/store record of a live view.
    let i = unsafe { &*ip };
    (unsafe { i.operand.field.shape }) == quench_runtime::vm::NO_FIELD_RECEIVER
        && i.call_link.get() != NO_CALL_LINK
}

/// The polymorphic read of `object` by the `GetField` record at `ip` (`RETURNING_FIELD_POLYMORPHIC`):
/// its hint, the last own entry that answered it, first, then the site's inline entries, whose own
/// hit becomes the hint; with whether a prototype's entry answered, which no hint holds.
#[inline(always)]
pub(super) fn polymorphic_read(
    vm: &mut Vm,
    code: &ResidualProgram,
    ip: Ip,
    object: Value,
) -> Option<(Value, bool)> {
    use quench_runtime::vm::object::PolymorphicHit;
    // SAFETY: `ip` is a `GetField` record of a live view.
    let i = unsafe { &*ip };
    let (value, hit) = vm.hinted_polymorphic_field_hit(code, object, i.c, i.field_hint())?;
    if let PolymorphicHit::Own(entry) = hit {
        set_field_hint(ip, vm.form_hint(entry, object));
    }
    Some((value, matches!(hit, PolymorphicHit::Holder(_))))
}

/// The polymorphic read of `object` by the `GetField` record at `ip` (`FieldPlan::Hinted`,
/// `POLYMORPHIC_SITE`), past the record's own hint: the site's inline entries, own or of the
/// immediate prototype (`hinted_polymorphic_field_hit`). An own hit becomes the record's hint; a
/// prototype's hit holds the prototype hint (`hold_holder_hint`), kept while its watch is live, and
/// a record whose hint is a prototype's first tests that hint (`holder_hint_hit`).
#[inline]
pub(super) fn polymorphic_entry(cx: *mut LaneContext, ip: Ip, object: Value) -> Option<Value> {
    use quench_runtime::vm::object::PolymorphicHit;
    // SAFETY: the context's program outlives the lane run; `ip` is a live `GetField` record.
    let code = unsafe { &*(*cx).code };
    let vm = unsafe { vm(cx) };
    let i = unsafe { &*ip };
    let holds_holder = unsafe { i.operand.field.shape } == HOLDER_HINT;
    if holds_holder && let Some(value) = vm.holder_hint_hit(i.call_link.get(), i.imm(), object) {
        return Some(value);
    }
    // The other receivers' prototype hints, held in the record's `mode` (`hold_holder_arm`).
    if let Some(value) = vm.holder_arms_hit(i.mode, i.imm(), object) {
        return Some(value);
    }
    let (value, hit) = vm.hinted_polymorphic_field_hit(code, object, i.c, i.field_hint())?;
    match hit {
        PolymorphicHit::Own(entry) => {
            if !holds_holder {
                set_field_hint(ip, vm.form_hint(entry, object));
            }
        }
        PolymorphicHit::Holder(_) => {
            hold_prototype_answer(vm, ip, i, holds_holder, (object, value));
        }
        PolymorphicHit::Hint => {}
    }
    Some(value)
}

/// Holds the prototype's answer `value` of `object`, which the polymorphic record at `ip` read past its own entries:
/// the record's prototype hint, unless a live hint another receiver of this site answers stays.
fn hold_prototype_answer(
    vm: &mut Vm,
    ip: Ip,
    i: &LaneInstruction,
    holds_holder: bool,
    (object, value): (Value, Value),
) {
    // A live hint another receiver of this site answers stays: rewriting it at every
    // receiver switch re-marked and re-watched the prototype each time (V8-v7 Richards:
    // 0.71M rewrites, 5% of its run).
    if !(holds_holder && vm.holder_hint_live(i.call_link.get())) {
        set_prototype_hint(ip, |owned| {
            if owned.is_some_and(|index| vm.holder_hint_live(index)) {
                return None;
            }
            vm.hold_holder_hint(owned, i.imm(), object, value, NO_CALL_LINK)
        });
    } else {
        hold_holder_arm(vm, ip, object, value);
    }
}

/// Holds the prototype's answer `value` for `object`, a receiver the record's own prototype hint
/// does not name, as one of the up to four arms of the polymorphic record at `ip` (its `mode`,
/// sixteen bits each, a hint index plus one): an empty arm or one whose watch retired takes it;
/// with all four live it holds none. Out of line, as `set_prototype_hint`.
#[cold]
#[inline(never)]
pub(super) fn hold_holder_arm(vm: &mut Vm, ip: Ip, object: Value, value: Value) {
    if holds_loop_site(ip) {
        return;
    }
    // SAFETY: `ip` is a `GetField` record of a live view.
    let i = unsafe { &*ip };
    let mode = i.mode;
    let Some(k) = (0..HOLDER_ARMS).find(|k| {
        let arm = (mode >> (ARM_BITS * k)) as u16;
        arm == 0 || !vm.holder_hint_live(arm - 1)
    }) else {
        return;
    };
    let arm = (mode >> (ARM_BITS * k)) as u16;
    if let Some(index) = vm.hold_holder_hint(
        (arm != 0).then(|| arm - 1),
        i.imm(),
        object,
        value,
        NO_CALL_LINK - 1,
    ) {
        let mode = (mode & !(ARM_MASK << (ARM_BITS * k))) | u64::from(index + 1) << (ARM_BITS * k);
        // SAFETY: as `set_record_hint`; the polymorphic row reads `mode` only as its arms.
        unsafe { (*ip.cast_mut()).mode = mode };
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

/// The inherited entry of `object` walked past its immediate prototype (`INHERITED_WALK_SITE`):
/// the site's entries and their chain walk, which proves one again (`Vm::inherited_field_entry_hit`);
/// the entry that answered becomes the record's inherited hint.
pub(super) fn inherited_entry(cx: *mut LaneContext, ip: Ip, object: Value) -> Option<Value> {
    // SAFETY: as `hashed_entry`.
    let code = unsafe { &*(*cx).code };
    let i = unsafe { &*ip };
    let (value, entry) = unsafe { vm(cx) }.inherited_field_entry_hit(code, object, i.c)?;
    set_inherited_hint(ip, entry);
    Some(value)
}
