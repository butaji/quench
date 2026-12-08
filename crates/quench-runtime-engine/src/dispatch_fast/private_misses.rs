//! dispatch_fast: private-name misses. The protocol misses of `CheckPrivate` and `PrivateIn`
//! (`protocol_misses::private`): a brand the lane proves answers the record, any other check takes the
//! record's general step (`general_step`), which runs its staged row.
use super::*;

script_handler! {
    /// `CheckPrivate` of an object holding the private field under the name's brand at this
    /// record (`LaneFrame::private_slot`), which proves the check; any other check takes the general step.
    #[inline(never)]
    pub(super) fn check_private_miss<>(cx, r, ip, i, view) {
        // SAFETY: the context's program outlives the lane run.
        let code = unsafe { &*(*cx).code };
        let present = lane_frame::LaneFrame::<ACC_NONE>::private_slot(cx, ip.addr(), code, r.get(i.a), i.imm()).is_some();
        if !present {
            resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
        }
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}

script_handler! {
    /// `PrivateIn` (`#x in object`) of an object with its own data (`Vm::object_data`): whether
    /// it carries the name's brand at this record (`private_in_carries`), a field's or a method's.
    /// Any other operand, which may raise, takes the general step.
    #[inline(never)]
    pub(super) fn private_in_miss<>(cx, r, ip, i, view) {
        let Some(carries) = private_in_carries(cx, ip, i.imm(), r.get(i.b)) else {
            resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
        };
        r.set(i.a, Value::boolean(carries));
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}

/// Whether `object` carries the private name `atom` at the record `ip`, `None` where the lane
/// cannot decide it (no brand, or no object data). A site whose name belongs to a class evaluated
/// once answers a shape it saw carry the name from the shape alone (`PrivateSiteHomes::unique_carrier`);
/// otherwise the brand's check is recorded for the site's next check.
#[inline(never)]
fn private_in_carries(
    cx: *mut LaneContext,
    ip: Ip,
    atom: quench_runtime::bytecode::Atom,
    object: Value,
) -> Option<bool> {
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let vm = unsafe { vm(cx) };
    let known = vm.private.classes.unique_name(atom)
        && vm.object_data(object).is_some_and(|data| {
            vm.private
                .site_homes
                .unique_carrier(ip.addr(), data.shape())
        });
    if known {
        return Some(true);
    }
    let brand = private_brand_in_lane(cx, ip, code, atom)?;
    // SAFETY: the brand lookup released its borrow of the VM.
    let vm = unsafe { super::vm(cx) };
    let shape = vm.object_data(object)?.shape();
    let carries = vm.has_private_name(object, brand);
    if carries && vm.private_shape_cacheable(shape) && vm.private.classes.register(atom, brand.home)
    {
        record_carrier(vm, ip, object, brand, shape);
    }
    Some(carries)
}

/// The site's record of a shape seen carrying `brand` (`private_in_carries`): the field's slot where
/// the name is a field, else the brand's shape.
fn record_carrier(
    vm: &mut Vm,
    ip: Ip,
    object: Value,
    brand: quench_runtime::tier_surface::PrivateBrand,
    shape: u32,
) {
    match vm.private_field_slot(object, brand) {
        Some(slot) => {
            vm.private
                .site_homes
                .record_field_slot(ip.addr(), brand.home, shape, slot, true)
        }
        None => vm
            .private
            .site_homes
            .record_brand_shape(ip.addr(), brand.home, shape),
    }
}
