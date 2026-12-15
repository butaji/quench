//! `GetField` of a local slot (`FieldBase::local`): the generated field row (`generated_row`) reads
//! the plain local through its staged `Property` decode, and a site whose own-field hint is unbound
//! or misses takes `local_field_miss`, the cached read of the site's tier.
use super::*;

/// The handler a `GetField` of a local slot takes once its site's entries name a tier a single
/// entry answers (`field_site_tier_in_lane`): its generated row of the local-field site. `None` for any
/// other record, tier or receiver, which the general read keeps: a name read through function
/// information, a private name, a primitive or a receiver outside the object records.
pub(crate) fn local_field_handler(cx: *mut LaneContext, i: &LaneInstruction) -> Option<LaneRow> {
    let slot = quench_runtime::bytecode::FieldBase(i.b).local_index()?;
    // SAFETY: the context outlives the lane run.
    let (vm, code) = unsafe { (vm(cx), &*(*cx).code) };
    let local = plain_local_operand(cx, slot)?;
    // A function's `name` or `length` is prepared only by the general read; a string's or an array's
    // `length` is no function's.
    let lengthy = vm.heap_reads().is_string(local) || vm.array_length_value(local).is_some();
    if vm.is_private_name(i.imm()) || (vm.reads_function_info(i.imm()) && !lengthy) {
        return None;
    }
    let object = local.direct_object_index().is_some();
    // The local row plans only an object's own read; any other read is its miss arm's (a held or
    // inherited cached read, a plain read of another shape, an array's or a string's length),
    // entered directly rather than through a row that always misses.
    Some(match field_site_tier_in_lane(vm, code, i) {
        FieldSiteTier::Own if object => lane_row!(generated_row;
            quench_runtime::staged::GET_FIELD_ROW,
            ACC_NONE,
            LOCAL_FIELD_SITE, false
        ),
        _ => lane_row!(local_field_miss),
    })
}

/// Binds the own-field hint of the local `GetField` record at `ip` to the primary own entry of `site`
/// as `object` holds it, so the local-field row reads that field (`set_field_hint`). Only a direct
/// object whose primary entry is an own one binds; the object records are bound on the first bind.
pub(super) fn bind_local_field_hint(cx: *mut LaneContext, ip: Ip, object: Value, site: u16) {
    // SAFETY: the context's program outlives the lane run.
    let vm = unsafe { vm(cx) };
    let entry = vm.field_cache_entry(site);
    if entry.holder != quench_runtime::vm::NO_FIELD_HOLDER || object.direct_object_index().is_none()
    {
        return;
    }
    if unsafe { (*cx).binding.object_base }.is_null() {
        let Some(base) = vm.heap_reads().object_record_base() else {
            return;
        };
        // SAFETY: the context is the running lane's, and the object records it binds are live for the run.
        unsafe { (*cx).binding.object_base = base };
    }
    let proof = crate::dispatch_fast::proof::sites::bind_field_hint(cx, ip, vm.form_hint(entry, object));
    requicken(
        cx,
        ip,
        lane_row!(generated_row;
            quench_runtime::staged::GET_FIELD_ROW,
            ACC_NONE,
            LOCAL_FIELD_SITE, false
        ), crate::dispatch_fast::rewrite::Why::quicken(proof),
    );
}
