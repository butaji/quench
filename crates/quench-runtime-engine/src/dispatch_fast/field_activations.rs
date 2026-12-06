//! dispatch_fast: field activations.
#![allow(unused_imports)]
use super::*;

/// A lane `GetField` whose read meets the accessor its site cached
/// (`Vm::cached_field_getter`): the getter runs as a frameless activation of the read's
/// record, as `script_call_prove_miss` runs a call, with the base as receiver and no arguments,
/// and its completion is the read's value. `Err` carries the record to continue at: the
/// general path for any other read.
#[inline(never)]
pub(super) fn getter_activation_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
) -> Result<(Registers, Ip), Ip> {
    // No admission test here: the getter's target is found through the admission word
    // (`lane_script_target_in`, `cross_call_entry`), which refuses a run that calls no script
    // functions or has a construction pending, and a native getter asks it in `read_getter`.
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    // The object the getter's read is of and its site: a nested site's second field is read
    // of the value its first, cached read gives.
    let read = if i.b == quench_runtime::bytecode::FieldBase::NESTED {
        code.field_sites
            .get(i.imm() as usize)
            .copied()
            .and_then(|site| {
                let base = unsafe { field_base_in_lane(cx, r, site.base) }?;
                match site.second {
                    Some((atom, cache)) => Some((
                        lane_frame::LaneFrame::<ACC_NONE>::cached_read(
                            cx,
                            code,
                            base,
                            site.first.0,
                            site.first.1,
                            0,
                        )?,
                        atom,
                        cache,
                    )),
                    None => Some((base, site.first.0, site.first.1)),
                }
            })
    } else {
        unsafe { field_base_in_lane(cx, r, quench_runtime::bytecode::FieldBase(i.b)) }
            .map(|base| (base, i.imm(), i.c))
    };
    let vm = unsafe { vm(cx) };
    let Some((base, getter)) = read.and_then(|(base, atom, cache)| {
        Some((
            base,
            vm.cached_field_getter(base, atom, vm.field_cache_index(cache))?,
        ))
    }) else {
        return AccessorCall::of(cx).read_get_trap(r, ip, read.map(|(base, atom, _)| (base, atom)));
    };
    AccessorCall::of(cx).read_getter(r, ip, i, getter, base)
}

/// The activation of `getter` with receiver `base` and no arguments for the read record at
/// `ip`, whose completion is the read's value (`resolved`: its frameless target, which the read
/// resolved already): a frameless target of the running program, or
/// another program's plain activation (`Vm::cross_call_entry`), which runs in its program.
/// `Err` carries the record to continue at: the general path for any other getter.
pub(super) fn activate_getter_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    getter: Value,
    base: Value,
    resolved: Option<ScriptCallTarget>,
) -> Result<(Registers, Ip), Ip> {
    // The getter's activation is pushed above the reading function's, and resolving its
    // target may displace the cached target a running leaf names, so a leaf's read makes the
    // leaf an activation first. A target the read resolved (`resolved`) is a copy, which
    // that leaves as it was.
    materialize_running_leaf_in_lane(cx);
    if let Some(target) = resolved
        .or_else(|| script_target_in_lane(cx, getter))
        .filter(|target| !target.forwards())
    {
        return kept_getter_in_lane(cx, r, ip, target, base);
    }
    if let Some(entered) = environment_getter_in_lane(cx, r, ip, getter, base) {
        return entered;
    }
    cross_getter_in_lane(cx, r, ip, getter, base)
}

/// The getter of a function of another program that activates, or is plain, runs as a kept
/// activation (`activate_kept_in_lane`), its call the cross entry's.
fn cross_getter_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    getter: Value,
    base: Value,
) -> Result<(Registers, Ip), Ip> {
    let vm = unsafe { vm(cx) };
    // SAFETY: as `Vm::script_call_entry`; nothing below resolves a target or collects.
    let Some(target) = vm
        .cross_call_entry(getter)
        .map(|target| unsafe { *target })
        .filter(|target| target.entry.activates() && !constructing_in_lane(vm, getter))
    else {
        return Err(exit(ip));
    };
    let Some(this) = call_this_in_lane(vm, &target, base) else {
        return Err(exit(ip));
    };
    activate_kept_in_lane::<true>(cx, r, ip, &target, &[], this)
}

/// The getter a read resolved to `target` runs as: the one call row where it is plain, else a
/// kept activation.
fn kept_getter_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: ScriptCallTarget,
    base: Value,
) -> Result<(Registers, Ip), Ip> {
    let vm = unsafe { vm(cx) };
    // A getter is an ordinary call: the one call row where it is plain, else the kept activation.
    if let Some(entered) = getters::invoke_getter(cx, r, ip, &target, base) {
        return Ok(entered);
    }
    let Some(this) = call_this_in_lane(vm, &target, base) else {
        return Err(exit(ip));
    };
    activate_kept_in_lane::<false>(cx, r, ip, &target, &[], this)
}

/// A getter that makes closures, of this program or another, runs as the environment activation its
/// plain call makes (`activate_environment_in_lane`), with no arguments, as Zod's
/// `get error() { ... issues.map((iss) => ...) }` does; `None` where the getter's call is not one.
fn environment_getter_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    getter: Value,
    base: Value,
) -> Option<Result<(Registers, Ip), Ip>> {
    let vm = unsafe { vm(cx) };
    // SAFETY: as `Vm::script_call_entry`; nothing below resolves a target or collects.
    let target = vm
        .script_call_entry(getter)
        .or_else(|| vm.cross_call_entry(getter))
        .map(|target| unsafe { *target })
        .filter(|target| {
            target.entry == CallEntry::Environment && !constructing_in_lane(vm, getter)
        })?;
    let Some(this) = call_this_in_lane(vm, &target, base) else {
        return Some(Err(exit(ip)));
    };
    Some(activate_environment_in_lane(
        cx,
        r,
        ip,
        &target,
        &[],
        (this, false),
    ))
}

/// A `GetField` record's value where caches answer it (`LaneFrame::cached_read`): one read of a
/// register or `this`, or a nested site's chain of two. `None` leaves the read to the
/// general path.
///
/// Out of line: the generic reads (`lane_get_field`, `row_get_field_sink`, a returning
/// `GetField`) run it on their slower paths, so one copy serves them all instead of each
/// carrying its own probe (DeltaBlue, PGO build: ~40 instruction-cache lines of warm code).
///
/// # Safety
/// `cx` is the running lane's context and `r` its registers.
#[inline(never)]
pub(super) unsafe fn field_value_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    i: &LaneInstruction,
) -> Option<Value> {
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    // The record's address names its private-name sites (`LaneFrame::private_slot`).
    let record = std::ptr::from_ref(i).addr();
    if i.b == quench_runtime::bytecode::FieldBase::NESTED {
        let site = *code.field_sites.get(i.imm() as usize)?;
        let base = unsafe { field_base_in_lane(cx, r, site.base) }?;
        let value = field_step_in_lane(
            cx,
            record + NESTED_STEPS[0],
            code,
            base,
            site.first.0,
            site.first.1,
        )?;
        return match site.second {
            Some((atom, cache)) => {
                field_step_in_lane(cx, record + NESTED_STEPS[1], code, value, atom, cache)
            }
            None => Some(value),
        };
    }
    let base = unsafe { field_base_in_lane(cx, r, quench_runtime::bytecode::FieldBase(i.b)) }?;
    field_step_in_lane(cx, record, code, base, i.imm(), i.c)
}

/// The object a field base names: a register, or `this` where the lane knows it.
///
/// # Safety
/// As for `field_value_in_lane`.
#[inline(always)]
pub(super) unsafe fn field_base_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    base: quench_runtime::bytecode::FieldBase,
) -> Option<Value> {
    if let Some(slot) = base.local_index() {
        return plain_local_operand(cx, slot);
    }
    match base.register_index() {
        Some(register) => Some(r.get(register)),
        None => unsafe { this_in_lane(cx, r) },
    }
}

/// The brand of private name `atom` at the record `ip`, whose home follows the running
/// function and the environment its frame would capture from: the lane's frame, or a
/// frameless activation's function and closure environment (`Vm::site_private_brand`).
#[inline(always)]
pub(super) fn private_brand_in_lane(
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
#[inline(always)]
pub(super) fn private_site_in_lane(cx: *mut LaneContext) -> Option<(Value, u32, bool)> {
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

/// One `GetField` step of `field_value_in_lane`: a private name's at its site, any other name's
/// through the field caches (`LaneFrame::cached_read`).
#[inline(always)]
pub(super) fn private_field_slot_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    code: &ResidualProgram,
    object: Value,
    atom: quench_runtime::bytecode::Atom,
) -> Option<usize> {
    private_field_slot_at_in_lane(cx, ip.addr(), code, object, atom)
}

/// `private_field_slot_in_lane` at site `site`: a record's address, or an address inside it for
/// a nested read's step (`lane_field_value`), which no other record's site can be. A site
/// whose name belongs to a class evaluated once (`PrivateClasses::unique_name`) answers from
/// the receiver's shape alone, before the running function's scope is found.
#[inline(always)]
pub(super) fn private_field_slot_at_in_lane(
    cx: *mut LaneContext,
    site: usize,
    code: &ResidualProgram,
    object: Value,
    atom: quench_runtime::bytecode::Atom,
) -> Option<usize> {
    {
        let vm = unsafe { vm(cx) };
        if vm.private_classes.unique_name(atom)
            && let Some(slot) = vm
                .private_site_homes
                .unique_field_slot(site, vm.object_data(object)?.shape())
        {
            return Some(slot);
        }
    }
    let scope = private_site_in_lane(cx)?;
    (unsafe { vm(cx) }).site_private_field_slot(code, site, scope, object, atom)
}

/// Makes the slot site `ip`'s entry recorded for an object of `shape` (`private_field_slot_in_lane`)
/// the hint of its `GetField` or `SetField` record (`lane_get_private_field`,
/// `lane_private_field_store`), where its private name `atom` belongs to a class evaluated
/// once: the entry recorded it under that class's home (`SiteHome::unique`), the site's for
/// good while the name stays unique, in a shape no edit in place changes, and a shape
/// compaction clears both. A record of a site that recorded none keeps its hint. A hit
/// compares the receiver's shape and reads the name's word (`PrivateClasses::unique_name`):
/// a second evaluation of the class, or eval code that sees the name, clears it, which
/// disables the hints of that name's sites alone.
#[inline(never)]
pub(super) fn hint_private_field(
    vm: &Vm,
    ip: Ip,
    atom: quench_runtime::bytecode::Atom,
    shape: u32,
    slot: usize,
) {
    if vm.private_classes.unique_name(atom)
        && vm.private_site_homes.unique_field_slot(ip.addr(), shape) == Some(slot)
        && let Ok(slot) = u16::try_from(slot)
        && slot != NO_CALL_LINK
    {
        set_field_hint(ip, quench_runtime::vm::FieldCache::own(shape, slot));
    }
}

/// One `GetField` step of `lane_field_value`: a private name's at its site, any other name's
/// through the field caches (`lane_cached_field`).
#[inline(always)]
pub(super) fn field_step_in_lane(
    cx: *mut LaneContext,
    site: usize,
    code: &ResidualProgram,
    object: Value,
    atom: quench_runtime::bytecode::Atom,
    cache: u16,
) -> Option<Value> {
    lane_frame::LaneFrame::<ACC_NONE>::cached_read(cx, code, object, atom, cache, site)
}
