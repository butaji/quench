//! dispatch_fast: inlined regions.
#![allow(unused_imports)]
use super::*;

/// Where the lane goes after a region of the loop of `function` left inside the callee of a call it
/// made by its entry, with `exit`: in the innermost of the native frames the call pushed
/// (`frames_resumed_in_lane`).
pub(super) fn region_left_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    function: u32,
    exit: crate::compiled::LaneExit,
) -> LoopContinuation {
    // SAFETY: the program's views outlive the lane run, and the loop's function has the view its site was made from.
    let own = unsafe { &*(*cx).views }
        .get(function as usize)
        .and_then(quench_runtime::vm::program_store::derived_lane_view)
        .expect("the loop's function has its view");
    if exit == crate::compiled::LaneExit::Terminated {
        // As a body's: a fault can bypass the native exit's register snapshots.
        native_frames::discard_frames(cx);
        return LoopContinuation::Safepoint;
    }
    LoopContinuation::Recovered(frames_resumed_in_lane(cx, r, (own, None), exit))
}

/// Where the lane goes after native code left inside inlined `frame` of `region`'s callee, at its PC
/// `pc`. An inlining region of the Cranelift tier makes the callee's activation from the entry's
/// scratch window (`inlined_activation_in_lane`); a stitched region's registers are in the activation's
/// register file past its own, which the lane recovers as a lane body's (`body_inlined_activation_in_lane`).
pub(super) fn inlined_continuation_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    site: &LoopSite,
    (region, code): (
        &crate::compiled::LoopRegion,
        &crate::compiled::CompiledOsrRegion,
    ),
    (frame, pc): (usize, u32),
) -> LoopContinuation {
    if region.inlining.is_some() {
        return LoopContinuation::Inlined { frame, pc };
    }
    // The exit is feedback as a top-level one is: the callee's instruction widens in the next plan, and is counted.
    let call = code.calls.inlined[frame];
    site.tier.borrow_mut().left_at(
        site.tiers,
        crate::compiled::base_region::inlined_exit_key(call.call, pc),
        false,
    );
    // SAFETY: the context's program outlives the lane run.
    if let Some(body) = unsafe { &*(*cx).code }.function_get(call.target.function as usize) {
        crate::compiled::base_region::leave(
            call.target.function,
            pc,
            body.widened(body.code[pc as usize]).op(),
        );
    }
    // SAFETY: the context's records are the activation's, which the region ran on.
    let base = unsafe { (*cx).base };
    let (registers, resume, carried) =
        body_inlined_activation_in_lane(cx, r, base, InlinedRun::of_region(&code.calls), frame, pc);
    LoopContinuation::Recovered(LaneBodyLeft::Resume(registers, resume, carried))
}

/// The entry record of `site`'s native code from the running activation, and the element
/// views of its arrays (`loop_tier::loop_arrays_in_lane`), when its arrays and captures pass the
/// region's guards: each capture an initialized binding resolved without guest code by the
/// same lookup as LoadCapture (`capture_read_value`).
/// The entry record of `region` (`loop_entry_checked_in_lane`), without the reason of a decline.
pub(super) fn loop_entry_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    region: &crate::compiled::LoopRegion,
    entry: &mut crate::compiled::LoopEntry,
) -> Option<crate::compiled::ElementViews> {
    loop_entry_checked_in_lane(cx, r, region, entry).ok()
}

/// `loop_entry_in_lane`, where each check that fails names its `RegionDecline`.
#[inline(never)]
pub(super) fn loop_entry_checked_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    region: &crate::compiled::LoopRegion,
    entry: &mut crate::compiled::LoopEntry,
) -> Result<crate::compiled::ElementViews, RegionDecline> {
    if !region.captures.is_empty() {
        let slots = capture_reads(unsafe { (*cx).registers }.capture());
        for slot in &region.captures {
            // The activation's `this`, for reads of `this` the region stores (`THIS_CAPTURE`).
            if *slot == crate::compiled::THIS_CAPTURE {
                entry.push_capture(unsafe { held_this_in_lane(cx, r) });
                continue;
            }
            // An inlined callee's capture reads its own environment (`Inlining::callee_captures`).
            if slot & crate::compiled::CALLEE_CAPTURE != 0 {
                let inlining = region
                    .inlining
                    .as_deref()
                    .ok_or(RegionDecline::CalleeCapture)?;
                let &(frame, callee_slot) = inlining
                    .callee_captures
                    .get(usize::from(slot & !crate::compiled::CALLEE_CAPTURE))
                    .ok_or(RegionDecline::CalleeCapture)?;
                let callee = inlined_callee_of_guard(
                    cx,
                    r,
                    inlining
                        .frames
                        .get(frame)
                        .ok_or(RegionDecline::CalleeCapture)?,
                )
                .ok_or(RegionDecline::CalleeCapture)?;
                let vm = unsafe { vm(cx) };
                // SAFETY: as `Vm::script_call_entry`; nothing below resolves a target.
                let env = unsafe {
                    &*vm.script_call_entry(callee)
                        .ok_or(RegionDecline::CalleeCapture)?
                }
                .env;
                // A top-level binding the global object projects is its property, which the
                // region keeps only while it stores no field (as the caller's own captures).
                let value = vm
                    .environment_capture(env, callee_slot)
                    .or_else(|| {
                        (!region.writes_fields())
                            .then(|| {
                                vm.environment_capture_env(env, false, 0).and_then(|env| {
                                    vm.plain_projected_root_binding(env, callee_slot)
                                })
                            })
                            .flatten()
                    })
                    .ok_or(RegionDecline::CalleeCapture)?;
                entry.push_capture(value);
                continue;
            }
            // SAFETY: the context's dense slots remain live until the next collection.
            // A cache miss follows the same non-effectful lookup as LoadCapture.
            let value = unsafe {
                quench_runtime::tier_surface::EnvironmentSlots::read_storage(slots, *slot)
            }
            .or_else(|| capture_read_value(cx, 0, *slot))
            .or_else(|| {
                // A projected global var aliases its global object's property. Native
                // field stores could change it after entry, invalidating this snapshot.
                (!region.writes_fields())
                    .then(|| projected_capture(cx, 0, *slot))
                    .flatten()
            })
            .ok_or(RegionDecline::Capture)?;
            entry.push_capture(value);
        }
    }
    let vm = unsafe { vm(cx) };
    // No guest call or collection occurs in a native run, and an array literal it allocates
    // is no entry value. Field writes replace guarded own slots, and element stores change
    // no shape slot. Immutable fields keep their entry values; admitted same-receiver Number
    // writes update SSA field cells. Other possible aliases are rejected by region
    // admission. Any miss, accessor, private name or non-Number declines before native
    // effects. Nested receivers follow the earlier field's value.
    for (index, field) in region.fields.iter().enumerate() {
        // A field native code reads at its instruction (`LoopRegion::is_dynamic_field`) takes
        // its entry value only to seed its representation: a receiver it does not answer for
        // now (a null child, another shape), or a value its Number representation does not
        // hold, seeds the representation's own placeholder.
        let blind = region.seeds_without_receiver(index);
        let read = (!blind)
            .then(|| region_field_in_lane(cx, r, field, |index| entry.field_value(region, index)))
            .flatten();
        let read_some = read.is_some();
        let value = match read {
            Some(value)
                if field.tagged
                    || !region.is_dynamic_field(index)
                    || value.as_number().is_some() =>
            {
                value
            }
            _ => (region.is_dynamic_field(index)
                && (blind
                    || field.tagged
                    || vm.field_cache_entry(field.cache_site).receiver
                        != quench_runtime::vm::NO_FIELD_RECEIVER))
                .then(|| {
                    if field.tagged {
                        Value::UNDEFINED
                    } else {
                        Value::integer(0)
                    }
                })
                .ok_or(if read_some {
                    RegionDecline::FieldNumber
                } else {
                    RegionDecline::Field
                })?,
        };
        entry
            .push_field(value, field.tagged)
            .ok_or(RegionDecline::EntryFull)?;
    }
    let views = loop_tier::loop_arrays_in_lane(vm, r, region, entry).ok_or(RegionDecline::Array)?;
    loop_field_stores(cx, r, region, entry).ok_or(RegionDecline::FieldStore)?;
    if region.reads_heap_natively() {
        let object_base = vm
            .heap_reads()
            .object_record_base()
            .unwrap_or(std::ptr::null());
        let (properties_base, properties_len) = vm.heap_reads().native_property_values();
        let array_base = vm
            .heap_reads()
            .array_record_base()
            .unwrap_or(std::ptr::null());
        entry.push_native_heap(object_base, properties_base, properties_len, array_base);
    }
    if let Some(inlining) = &region.inlining {
        // Leaving at an inlined instruction makes its callee's activation as the call would:
        // each call must still be one the lane activates in place (`inlined_activation_in_lane`).
        for frame in &inlining.frames {
            inlined_target_in_lane(
                cx,
                r,
                inlined_receiver_in_lane(r, region, entry, frame),
                frame,
            )
            .ok_or(RegionDecline::Inlined)?;
        }
    }
    Ok(views)
}

/// A cached data field's value as the region's entry reads it: a hit of the field's cache
/// on its receiver, or a typed array's geometry, for no private name. `earlier` gives the value of the earlier field a
/// receiver may be (`FieldReceiver::Field`).
pub(super) fn region_field_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    field: &crate::compiled::FieldUse,
    earlier: impl FnOnce(usize) -> Value,
) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    if vm.is_private_name(field.atom) {
        return None;
    }
    let receiver = match field.receiver {
        crate::compiled::FieldReceiver::This => unsafe { held_this_in_lane(cx, r) },
        crate::compiled::FieldReceiver::Register(register) => r.get(register),
        crate::compiled::FieldReceiver::Capture(slot) => capture_read_value(cx, 0, slot)?,
        crate::compiled::FieldReceiver::Field(index) => earlier(index),
    };
    // The site's primary entry first, as the lane's own reads take it (`own_formed_handler`).
    if let Some(value) = vm.record_field_entry_hit(vm.field_cache_entry(field.cache_site), receiver)
    {
        return Some(value);
    }
    match vm.cached_field_hit(code, receiver, field.cache_site) {
        quench_runtime::vm::object::FieldCacheProbe::Hit(value) => Some(value),
        // A site of several shapes answers from its polymorphic entries, own or of the
        // immediate prototype, as the lane's polymorphic read does (`POLYMORPHIC_SITE`).
        // A typed array's geometry is its intrinsic getter's answer, which only a call (a
        // detach, a resize, a redefinition) changes, and a call leaves the region.
        _ => vm
            .polymorphic_field_hit(code, receiver, field.cache_site)
            .or_else(|| vm.typed_array_geometry_read(receiver, field.atom))
            .or_else(|| {
                (field.atom == vm.length_atom)
                    .then(|| {
                        vm.own_array_length(receiver)
                            .map(Value::length)
                            // A string's length is its own, immutable: the region reads it at the instruction too.
                            .or_else(|| vm.string_length_value(receiver))
                    })
                    .flatten()
            }),
    }
}

/// The call target of an inlined `frame`'s callee, when `script_call_prove_miss` would activate it
/// in place now, binding the frame's receiver as its `this`: the target the call caches, an
/// activation of the running program with room on the lane stack.
pub(super) fn inlined_target_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    receiver: Value,
    frame: &crate::compiled::InlineFrame,
) -> Option<*const ScriptCallTarget> {
    let vm = unsafe { vm(cx) };
    let target_pointer = vm.script_call_entry(inlined_callee_of_guard(cx, r, frame)?)?;
    // SAFETY: as `Vm::script_call_entry`; nothing below resolves a target.
    let target = unsafe { &*target_pointer };
    (target.function == frame.function
        && target.entry.activates()
        && target.program() == unsafe { (*cx).program }
        && unsafe { (*cx).script_calls }
        && !vm.with_scope_entered
        && activation_room_in_lane(vm, target)
        && call_this_in_lane(vm, target, receiver).is_some_and(|bound| {
            bound == receiver
                || matches!(
                    frame.guard,
                    crate::compiled::InlineGuard::Capture(_)
                        | crate::compiled::InlineGuard::Register(_)
                )
        }))
    .then_some(target_pointer)
}

/// The callee an inlined `frame`'s call binds now: the closure its register or capture holds,
/// which the region binds by its function (a fresh closure of it on each entry is one case,
/// `osr_compile::unit_frames`), else the identity its field read guards.
pub(super) fn inlined_callee_of_guard(
    cx: *mut LaneContext,
    r: Registers,
    frame: &crate::compiled::InlineFrame,
) -> Option<Value> {
    match frame.guard {
        crate::compiled::InlineGuard::Capture(slot) => capture_read_value(cx, 0, slot),
        crate::compiled::InlineGuard::Register(register) => Some(r.get(register)),
        _ => Some(frame.callee),
    }
}

/// The receiver of an inlined `frame`'s call: the field value a register the region writes
/// holds (`LoopRegion::held_field`), else the register's.
pub(super) fn inlined_receiver_in_lane(
    r: Registers,
    region: &crate::compiled::LoopRegion,
    entry: &crate::compiled::LoopEntry,
    frame: &crate::compiled::InlineFrame,
) -> Value {
    match region.held_field(frame.receiver) {
        Some(index) => entry.field_value(region, index),
        None => r.get(frame.receiver),
    }
}

/// The region of `site`'s loop with its calls inlined, each callee the function the cached
/// field it is read from holds now, whose call the lane activates in place.
#[inline(never)]
pub(super) fn inlining_region_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    site: &LoopSite,
) -> Option<crate::compiled::LoopRegion> {
    // `--b-jit` runs no inlining regions, so it does not analyze them.
    if crate::compiled::admission::stencil_only() {
        return None;
    }
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let program = unsafe { (*cx).program };
    let (function_index, function, decoded, constants) =
        loop_tier::loop_function_in_lane(cx, code)?;
    let live = code.register_root_masks(function_index)?;
    // The callee is the last of the fields its read reads through, each read from the
    // registers and the fields before it as they are now.
    let mut resolve = |chain: &[crate::compiled::FieldUse],
                       source: crate::compiled::CalleeSource|
     -> Option<crate::compiled::InlineCallee<'_>> {
        let mut values = Vec::with_capacity(chain.len());
        for field in chain {
            let value = region_field_in_lane(cx, r, field, |index| values[index])?;
            values.push(value);
        }
        let callee = match source {
            crate::compiled::CalleeSource::Capture(slot) => capture_read_value(cx, 0, slot)?,
            crate::compiled::CalleeSource::Register(register) => r.get(register),
            crate::compiled::CalleeSource::Path => *values.last()?,
        };
        let vm = unsafe { vm(cx) };
        // SAFETY: as `Vm::script_call_entry`; nothing below resolves a target.
        let target = unsafe { &*vm.script_call_entry(callee)? };
        (target.entry.activates() && target.program() == program).then_some(())?;
        let body = code.function_get(target.function as usize)?;
        Some(crate::compiled::InlineCallee {
            callee,
            function: target.function,
            params: body.params,
            registers: body.registers,
            instructions: body.instructions().collect(),
            live: code.register_root_masks(target.function)?,
        })
    };
    crate::compiled::analyze_inlining_osr_region(
        function,
        &decoded,
        &constants,
        &code.field_sites,
        live,
        site.header,
        site.backedge,
        &mut resolve,
    )
}

/// The record native code leaving at the inlined instruction `callee_pc` of `frame`
/// continues at: the callee's activation the call at `call` makes (`push_activation_in_lane`),
/// a parameter bound to a caller register that register's value, each register live at
/// `callee_pc` the value native code left in the scratch window (as a lane body's leave,
/// `body_inlined_activation_in_lane`), and any other `undefined`, which nothing reads before
/// writing. The entry checked the call activates in place (`inlined_target_in_lane`).
#[inline(never)]
pub(super) fn inlined_activation_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    region: &crate::compiled::LoopRegion,
    entry: &crate::compiled::LoopEntry,
    frame: crate::compiled::InlineFrame,
    call: Ip,
    callee_pc: u32,
) -> Ip {
    let receiver = inlined_receiver_in_lane(r, region, entry, &frame);
    let target = inlined_target_in_lane(cx, r, receiver, &frame)
        .expect("the entry checked the inlined call");
    // SAFETY: as `Vm::script_call_entry`; `call` is the call's record in the running view.
    let (target, arguments) =
        unsafe { (&*target, ImmediateLayout::call_window_base((*call).imm())) };
    let receiver = call_this_in_lane(unsafe { vm(cx) }, target, receiver)
        .expect("entry checked the receiver's effect-free binding");
    let (registers, _) =
        push_activation_in_lane::<false, false>(cx, r, call, target, arguments, receiver, false);
    let inlining = region.inlining.as_ref().expect("an inlining region");
    // The admitted target is the function the region compiled for this callee (`frame.function`,
    // fixed at analysis): the guard named the same callee, which holds one function.
    debug_assert_eq!(
        target.function, frame.function,
        "the entry's target is the inlined function"
    );
    // SAFETY: the context's program outlives the lane run.
    let live = unsafe { &*(*cx).code }
        .register_root_masks(target.function)
        .expect("an inlined callee has its register roots (`inlining_region_in_lane`)");
    for register in 0..frame.registers {
        let bound = frame
            .bound
            .get(usize::from(register))
            .copied()
            .flatten()
            .map(|source| r.get(source));
        // SAFETY: native code wrote back the registers live where it left.
        let held = || {
            live.is_live(callee_pc as usize, register)
                .then(|| unsafe { entry.scratch_value(inlining, frame.base + register) })
        };
        registers.set(register, bound.or_else(held).unwrap_or(Value::UNDEFINED));
    }
    // SAFETY: the activation's view holds a record for each of its function's PCs.
    unsafe { (*cx).base.add(callee_pc as usize) }
}
