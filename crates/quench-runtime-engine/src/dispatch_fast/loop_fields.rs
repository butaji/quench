//! The field stores a loop region writes natively get their slots' addresses at entry.
use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;

/// The slot addresses of `region`'s field stores, for `entry` (`loop_entry_in_lane`).
pub(crate) fn loop_field_stores(
    cx: *mut LaneContext,
    r: Registers,
    region: &super::compiled::LoopRegion,
    entry: &mut super::compiled::LoopEntry,
) -> Option<()> {
    let vm = unsafe { vm(cx) };
    // SAFETY: the running program outlives this lane's OSR entry setup.
    let code = unsafe { &*(*cx).code };
    // A raw field slot stays valid for this native run because OSR regions make no calls or
    // allocations, and the receiver is unchanged and rooted in its register. Every miss exits before the
    // store through the interpreter's exact SetField PC.
    // SAFETY: the runtime cache probe proves a primary own-data slot. `osr_loop::admit_region`
    // rejects receiver rewrites and ambiguous same-name aliases. A Number cell's
    // stores remain Numbers; a store-only field may also receive a rooted entry value.
    // Every receiver's slots get addresses before the first is taken (`spill_inline_properties`).
    for field in &region.field_store_sites {
        vm.spill_inline_properties(field_store_receiver(cx, r, field.receiver)?);
    }
    for field in &region.field_store_sites {
        let object = field_store_receiver(cx, r, field.receiver)?;
        let writes = region.field_store_type(field);
        let pointer =
            vm.cached_field_store_admission(code, object, field.atom, field.cache_site, writes)?;
        // Numeric cells cannot create heap edges. Reference-capable stores log their
        // owner once at admission; nothing collects before the run ends.
        if !writes.is_subtype(quench_runtime::typed_ir::Type::NUMBER) {
            vm.object_store_mut(object, object)?;
        }
        entry.push_field_store(pointer);
    }
    Some(())
}

/// The object a field store's `receiver` names in the running region: `this` as it is held, or a
/// register's value. A field or a capture receiver is not one the region holds (`None`).
fn field_store_receiver(
    cx: *mut LaneContext,
    r: Registers,
    receiver: super::compiled::FieldReceiver,
) -> Option<Value> {
    match receiver {
        super::compiled::FieldReceiver::This => Some(unsafe { held_this_in_lane(cx, r) }),
        super::compiled::FieldReceiver::Register(register) => Some(r.get(register)),
        super::compiled::FieldReceiver::Field(_) | super::compiled::FieldReceiver::Capture(_) => {
            None
        }
    }
}
