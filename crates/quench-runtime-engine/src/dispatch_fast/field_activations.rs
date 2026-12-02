//! dispatch_fast: field activations.
#![allow(unused_imports)]
use super::*;

/// The base of a `GetField` of a register or `this` that a frameless activation makes in
/// place (`row_get_field_beside_activations`): a public name whose site caches no getter,
/// which `getter_activation_in_lane` would run as an activation. `None` for a frame's run, a
/// nested or local base, a private name or such a getter.
#[inline(never)]
pub(super) fn field_read_beside_activations_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    i: &LaneInstruction,
) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    if !vm.lane_stack.has_frames()
        || i.b == quench_runtime::bytecode::FieldBase::NESTED
        || vm.is_private_name(i.imm())
    {
        return None;
    }
    let base = unsafe { field_base_in_lane(cx, r, quench_runtime::bytecode::FieldBase(i.b)) }?;
    vm.cached_field_getter(base, i.imm(), vm.field_cache_index(i.c))
        .is_none()
        .then_some(base)
}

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
    #[cfg(feature = "profile-lane-exits")]
    if let Some((base, atom, cache)) = read
        && vm
            .cached_field_getter(base, atom, vm.field_cache_index(cache))
            .is_none()
    {
        quench_runtime::vm::lane_exits::record_detail(format!(
            "getter decline uncached {} recorded={}",
            &code.atoms[atom as usize],
            vm.field_site_getter(cache)
        ));
    } else if read.is_none() {
        quench_runtime::vm::lane_exits::record_detail("getter decline base".into());
    }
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
        #[cfg(feature = "profile-lane-exits")]
        quench_runtime::vm::lane_exits::record_detail(format!(
            "getter decline target cross={:?} constructing={}",
            vm.cross_call_entry(getter)
                .map(|target| unsafe { (*target).entry } as u8),
            constructing_in_lane(vm, getter)
        ));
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

/// The general write of a store past its generated row (`GENERAL_SITE`): a private name's store
/// (`lane_private_field_store`), else the public name's store made in place
/// (`row_set_field_in_place`). The row's own cached write already refused it.
#[inline(never)]
pub(super) fn row_set_field_miss_path(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    object: Value,
    i: &LaneInstruction,
) -> Resumed {
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let vm = unsafe { vm(cx) };
    if vm.is_private_name(i.imm()) {
        if !lane_frame::LaneFrame::<ACC_NONE>::private_store(
            cx,
            ip.addr(),
            code,
            object,
            i.imm(),
            r.get(i.a),
        ) {
            return Resumed::Exit(exit(ip));
        }
        // Adding a property can allocate.
        note_allocation(vm);
        return Resumed::At(r, following(ip), Carried::script(cx));
    }
    row_set_field_in_place(cx, r, ip, object, i)
}

/// `lane_set_field` of a public name past its caches: the general store made in place
/// (`in_place_in_lane`), in the frame's own run or beside frameless activations, strict as its
/// record is. A store that adds a property to receivers of many shapes (zod's schema
/// initializers in the playwright npm scenario: 51K of its 79K lane exits) otherwise left the
/// lane at every store.
#[cold]
#[inline(never)]
pub(super) fn row_set_field_in_place(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    object: Value,
    i: &LaneInstruction,
) -> Resumed {
    // The running function decides the store's strictness: a running leaf's is its
    // materialized activation's.
    materialize_running_leaf_in_lane(cx);
    if let Some(resumed) = AccessorCall::of(cx).store_setter(r, ip, i, object) {
        return resumed;
    }
    let Some(strict) = store_is_strict_in_lane(cx, ip) else {
        return Resumed::Exit(exit(ip));
    };
    let (atom, value, site) = (i.imm(), r.get(i.a), i.c);
    if let Some(resumed) = AccessorCall::of(cx).store_set_trap(r, ip, object, atom, value, strict) {
        return resumed;
    }
    if let Err(next) = unwound_in_place(cx, ip, |vm, code| {
        vm.set_field_cached(code, object, atom, value, site, strict)
    }) {
        return Resumed::Exit(next);
    }
    // Guest code the store ran made the activations frames, whose registers these are.
    let r = unsafe { (*cx).registers };
    Resumed::At(r, following(ip), Carried::script(cx))
}

/// Whether the named field store at the record `ip` rejects a refused write with a
/// `TypeError`, as its opcode says; `None` for any other record.
pub(super) fn store_is_strict_in_lane(cx: *mut LaneContext, ip: Ip) -> Option<bool> {
    field_store_at(cx, ip).map(|store| store.strict)
}

/// The named field store at the record `ip`, as its opcode says; `None` for any other record.
// HAND-WRITTEN [Operation SetField]
// Why: matches the SetField row by hand to tell a store to this from a register store and pick its receiver.
// Delete by: a receiver query on the staged SetField row (staged/ rows) answers Register or This; this match is deleted.
pub(super) fn field_store_at(cx: *mut LaneContext, ip: Ip) -> Option<FieldStore> {
    let vm = unsafe { vm(cx) };
    let function = match vm.lane_stack.top_frame() {
        Some(activation) => activation.function(),
        None => vm.frames[unsafe { (*cx).frame() }].function,
    };
    // SAFETY: the context's program outlives the lane run, and `ip` is a record of the
    // innermost activation's view.
    let (code, pc) = unsafe { (&*(*cx).code, record_pc(cx, ip) as usize) };
    let body = code.function(function as usize);
    match crate::compiled::decoded(body.widened(body.code[pc])) {
        // A store to `this` has no base register (`SetThisField`).
        Some(quench_runtime::staged::Operation::SetField { base, strict, .. }) => {
            Some(FieldStore {
                receiver: if base.is_some() {
                    StoreReceiver::Register
                } else {
                    StoreReceiver::This
                },
                strict,
            })
        }
        _ => None,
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
// HAND-WRITTEN [lane handler]
// Why: a lane handler that picks a GetField step's private field slot by hand, through the field caches.
// Delete by: route the GetField step through the staged field read and a cached read edge fact, not this handler.
pub(super) fn lane_private_field_slot(
    cx: *mut LaneContext,
    ip: Ip,
    code: &ResidualProgram,
    object: Value,
    atom: quench_runtime::bytecode::Atom,
) -> Option<usize> {
    lane_private_field_slot_at(cx, ip.addr(), code, object, atom)
}

/// `lane_private_field_slot` at site `site`: a record's address, or an address inside it for
/// a nested read's step (`lane_field_value`), which no other record's site can be. A site
/// whose name belongs to a class evaluated once (`PrivateClasses::unique_name`) answers from
/// the receiver's shape alone, before the running function's scope is found.
#[inline(always)]
// HAND-WRITTEN [lane handler]
// Why: a lane handler that finds a private name's slot at a site by hand, with a shortcut for unique class names.
// Delete by: an edge fact minted at publish for unique private names replaces this shortcut; the read goes through the row.
pub(super) fn lane_private_field_slot_at(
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

/// Makes the slot site `ip`'s entry recorded for an object of `shape` (`lane_private_field_slot`)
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

/// Raise at `ip` after its instruction failed with `error` before any effect, where a handler
/// of the running function or of a plain caller takes it in the lane
/// (`handler_edges::unwind_raised`). A frame run raises `error`; beside frameless activations,
/// whose frames `error`'s stack capture did not read, `again` makes the instruction's error a
/// second time beside them (`handler_edges::raise_again`, frame-switches.md #6).
#[inline(never)]
pub(super) fn raise_in_lane<T>(
    cx: *mut LaneContext,
    ip: Ip,
    error: JsError,
    again: impl FnOnce(&mut Vm, &ResidualProgram) -> Result<T, JsError>,
) -> Ip {
    let vm = unsafe { vm(cx) };
    if vm.lane_stack.has_frames() {
        drop(error);
        return handler_edges::raise_again(cx, ip, again);
    }
    vm.lane_completion.raise(error);
    handler_edges::unwind_raised(cx, ip)
}

/// `DefinePropertyRecord` of the record at `ip`, defined as the general step defines it: a
/// class method or accessor, or an object literal accessor. An out-of-domain mode leaves the
/// instruction to the general path, a throw is raised at the record (`unwound_in_place`):
/// `Err` is the record the run goes on at. Out of line, as `row_index_write`:
/// the handler's frame then holds none of the descriptor.
#[inline(never)]
pub(super) fn define_property_record_in_place_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    i: &LaneInstruction,
) -> Result<(), Ip> {
    let mode =
        quench_runtime::bytecode::PropertyDefinitionMode::from_word(i.imm()).ok_or(exit(ip))?;
    let (value, target, key) = (i.a, i.b, i.c);
    unwound_in_place(cx, ip, |vm, code| {
        let (value, target, key) = {
            let r = unsafe { (*cx).registers };
            (r.get(value), r.get(target), r.get(key))
        };
        let descriptor =
            quench_runtime::vm::object_descriptors::PropertyDescriptorRecord::for_definition(
                mode, value,
            );
        vm.define_property_or_throw(code, target, key, descriptor)
    })
}
