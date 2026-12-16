//! dispatch_fast: the private names a lane field access resolves: a site's brand and scope in the running
//! function, and the hints its records keep.
use quench_rows::SlotIndex;

use super::*;
use quench_edge::ShapeId;

/// The brand of private name `atom` at the record `ip`, whose home follows the running
/// function and the environment its frame would capture from: the lane's frame, or a
/// frameless activation's function and closure environment (`Vm::site_private_brand`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn private_brand_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    code: &ResidualProgram,
    atom: quench_runtime::bytecode::Atom,
) -> Option<quench_runtime::tier_surface::PrivateBrand> {
    let (environment, function, frame) = private_site_in_lane(cx)?;
    unsafe { vm(cx) }.site_private_brand(code, ip.addr(), environment, function, frame, atom)
}

/// The running function's private-name scope: the environment its frame, or its activation,
/// captures from, the function, and whether it runs in a frame (`Vm::site_private_brand`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn private_site_in_lane(cx: *mut LaneContext) -> Option<(Value, u32, bool)> {
    let vm = unsafe { vm(cx) };
    Some(match vm.lane_stack.top_frame() {
        None => {
            // The running frame is the top one, whose home `Vm::private_name_home` finds.
            let frame = vm.frames.len().checked_sub(1)?;
            (
                vm.captured_parent_environment(vm.frame_caller(frame)),
                vm.frames[frame].function,
                true,
            )
        }
        // SAFETY: the context outlives the lane run.
        Some(activation) => (
            unsafe { (*cx).registers }.env(),
            activation.script().map(|_| activation.function())?,
            false,
        ),
    })
}

/// The private field `atom` of `object` at the record `ip` (`private_field_slot_at_in_lane`), whose
/// slot becomes the record's hint (`hint_private_field`), which the row reads next.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn hinting_private_field(cx: *mut LaneContext, ip: Ip, code: &ResidualProgram, object: Value, atom: quench_runtime::bytecode::Atom) -> Option<Value> {
    let slot = super::private_field_slot_at_in_lane(cx, ip.addr(), code, object, atom)?;
    let vm = unsafe { vm(cx) };
    let data = vm.object_data(object)?;
    hint_private_field(cx, vm, ip, atom, data.shape(), slot);
    vm.heap_reads().property_get(data, slot.index())
}

/// Makes the slot site `ip`'s entry recorded for an object of `shape` (`private_field_slot_at_in_lane`)
/// the hint of its `GetField` or `SetField` record (`lane_get_private_field`,
/// `lane_private_field_store`), where its private name `atom` belongs to a class evaluated
/// once: the entry recorded it under that class's home (`SiteHome::unique`), the site's for
/// good while the name stays unique, in a shape no edit in place changes, and a shape
/// compaction clears both. A record of a site that recorded none keeps its hint. A hit
/// compares the receiver's shape and reads the name's word (`PrivateClasses::unique_name`):
/// a second evaluation of the class, or eval code that sees the name, clears it, which
/// disables the hints of that name's sites alone.
#[inline(never)]
pub(crate) fn hint_private_field(
    cx: *mut LaneContext,
    vm: &Vm,
    ip: Ip,
    atom: quench_runtime::bytecode::Atom,
    shape: ShapeId,
    slot: SlotIndex,
) {
    if vm.private.classes.unique_name(atom)
        && vm.private.site_homes.unique_field_slot(ip.addr(), shape) == Some(slot)
        && u16::try_from(slot.index()).is_ok_and(|word| word != NO_CALL_LINK)
    {
        set_field_hint(cx, ip, quench_runtime::vm::FieldCache::own(shape, slot));
    }
}
