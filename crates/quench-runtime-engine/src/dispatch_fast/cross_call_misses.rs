//! Cross-program call misses: the slow paths of calls into another program.

use super::*;
use quench_runtime::staged::Concrete;
use quench_runtime::staged::call_activation::step_activation_of;
use quench_runtime::staged::call_activation::step_entry_of;

script_handler! {
    /// A JavaScript `Call` of another program's frameless callee (`LaneStack::resolved.cross_targets`):
    /// its activation runs in the callee's program, which its return leaves
    /// (`Completion::Cross`). A site whose callee is no such target calls `script_call_prove_miss`
    /// again.
    #[inline(never)]
    pub(super) fn script_call_cross_miss<>(cx, r, ip, i, view) {
        if !unsafe { (*cx).script_calls } {
            return exit(ip);
        }
        let vm = unsafe { vm(cx) };
        let callee = r.get(i.b);
        if constructing_in_lane(vm, callee) {
            sibling!(cx, native_call_miss, r, ip, Carried::script_in(cx, view))
        }
        let Some(target) = vm.linked_cross_call_entry(callee, &i.call_link) else {
            requicken(cx, ip, script_call_handler(i.imm()));
            sibling!(cx, script_call_prove_miss::<ANY_ARGC, false>, r, ip, Carried::script_in(cx, view))
        };
        // SAFETY: as `Vm::script_call_entry`; nothing below resolves a target or collects.
        let target = unsafe { &*target };
        // A callee that needs a frame takes it by the frame call row.
        if target.entry.takes_frame_across() {
            let Some(row) = frame_call_form(cx, ip, i) else { return exit(ip) };
            sibling!(cx, row.dispatch(), r, ip, Carried::script_in(cx, view))
        }
        // A leaf runs on a window without an activation, as its own program's calls run it.
        let caller_base = unsafe { (*cx).base };
        if let Some((registers, base)) = leaf_calls::cross_leaf_call_in_lane(cx, r, ip, i, target) {
            let argc = ImmediateLayout::argument_count(i.imm());
            i.call_link.set(i.call_link.get() | PLAIN_LINK);
            // SAFETY: `caller_base` is the caller's view base, captured before `cross_leaf_call_in_lane` entered the callee.
            unsafe { requicken_at(caller_base, ip, cross_leaf_handler(argc)) };
            next!(cx, registers, base, Carried::script(cx))
        }
        let Some(this) = call_this_in_lane(vm, target, r.get(i.c)) else {
            return exit(ip);
        };
        let returns = i.a & quench_runtime::bytecode::RETURN_REGISTER != 0;
        if returns && !returning_call_admitted(cx) {
            let Some((registers, base)) =
                script_call_misses::try_target_tail_call(cx, r, ip, i, target, this)
            else {
                return exit(ip);
            };
            next!(cx, registers, base, Carried::script(cx))
        }
        let arguments = ImmediateLayout::call_window_base(i.imm());
        // A plain activation of a window the fixed copies take, not completing its caller,
        // pushes as `script_call_prove_miss`'s does, entering the callee's program
        // (`enter_window_in_lane`'s cross completion); the site calls its fixed form from now on
        // (`script_call_cross_plain_miss`).
        let argc = ImmediateLayout::argument_count(i.imm());
        if (target.entry.activates_registers_only() || target.entry == CallEntry::AppendsCapture)
            && !returns
            && argc <= FIXED_ARGUMENT_COPIES
            && admits_window_in_lane(vm, target, argc)
        {
            // The link now proves the plain form (`PLAIN_LINK`): this callee's entry activates
            // plainly and its window takes `argc`, facts fixed for the callee in this generation.
            i.call_link.set(i.call_link.get() | PLAIN_LINK);
            requicken(cx, ip, cross_plain_handler(argc));
            // SAFETY: the record's window of `r` holds its values.
            let passed = unsafe { r.0.add(usize::from(arguments)).cast_const() };
            vm.programs
                .record_js_jit_lane_entry(target.program(), target.function);
            let (registers, base) = step_entry_of(
                &mut Concrete::new(std::ptr::null()),
                &mut LaneCrossPlainEntry {
                    cx,
                    r,
                    ip,
                    target,
                    passed,
                    this,
                },
                (argc, ()),
            );
            next!(cx, registers, base, Carried::script(cx))
        }
        let activated = if target.entry == CallEntry::Environment {
            // SAFETY: the call's window is registers of the running function.
            step_activation_of(&mut Concrete::new(std::ptr::null()), &mut LaneEnvironmentCall { cx, r, ip, target, passed: unsafe { call_window_in_lane(r, i) }, this, constructs: false }, ())
        } else if target.forwards() {
            activate_keeping_in_lane::<true>(cx, r, ip, target, ActivationArguments::Window(arguments), this, false, None)
        } else {
            step_activation_of(&mut Concrete::new(std::ptr::null()), &mut LanePlainActivation::new(cx, r, ip, target, arguments, (this, false)), ())
        };
        match activated {
            Ok((registers, base)) => next!(cx, registers, base, Carried::script_in(cx, view)),
            Err(next) => next,
        }
    }
}

/// Relinks a polymorphic cross-program plain call site to `callee`'s target if it admits `ARGC` arguments.
#[cold]
#[inline(never)]
fn relink_cross_plain<const ARGC: u16>(
    vm: &Vm,
    i: &LaneInstruction,
    callee: Value,
) -> Option<*const ScriptCallTarget> {
    let index = vm.cross_call_index(callee)?;
    let target = vm.lane_stack.resolved.cross_targets.entries.get(index)?;
    let plain_entry =
        target.entry.activates_registers_only() || target.entry == CallEntry::AppendsCapture;
    if !plain_entry
        || !quench_runtime::staged::call::concrete_fits(u64::from(target.params), u64::from(ARGC))
    {
        return None;
    }
    i.call_link.set(index as u16 | PLAIN_LINK);
    Some(std::ptr::from_ref(target))
}

script_handler! {
    /// `script_call_cross_miss` at a site whose last callee was another program's plain
    /// activation (`CallEntry::Activates`) of `ARGC` arguments, which no completion of its
    /// caller follows: that activation alone, with the fixed copy of its window. Any other
    /// call takes the general cross form.
    pub(super) fn script_call_cross_plain_miss<ARGC: u16>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        let callee = r.get(i.b);
        // The link proves the call (`PLAIN_LINK`, set where the general form requickened to
        // this one): its admission (`Admission::admits_across`) that the run calls script
        // functions with no construction pending, and, for this callee in this generation, a
        // plain entry whose window takes `ARGC`. A link without the bit names no entry, so any
        // other callee or a refused run falls to the general form, which decides and relinks.
        let index = usize::from(i.call_link.get() ^ PLAIN_LINK);
        let target = if vm.cross_call_holds(index, callee) {
            // SAFETY: `cross_call_holds` found the entry within the cache.
            unsafe {
                std::ptr::from_ref(
                    vm.lane_stack
                        .resolved
                        .cross_targets
                        .entries
                        .get_unchecked(index),
                )
            }
        } else {
            let Some(relinked) = relink_cross_plain::<ARGC>(vm, i, callee) else {
                sibling!(cx, script_call_cross_miss, r, ip, Carried::script_in(cx, view))
            };
            relinked
        };
        // SAFETY: nothing below resolves a target or collects.
        let target = unsafe { &*target };
        debug_assert!((target.entry.activates_registers_only() || target.entry == CallEntry::AppendsCapture) && quench_runtime::staged::call::concrete_fits(u64::from(target.params), u64::from(ARGC)));
        // The stack's room is the one test that stays per call: it is the push's depth check.
        if !activation_room_in_lane(vm, target) {
            sibling!(cx, script_call_cross_miss, r, ip, Carried::script_in(cx, view))
        }
        let Some(this) = direct_call_this_in_lane(vm, target, r.get(i.c)) else {
            sibling!(cx, script_call_cross_miss, r, ip, Carried::script_in(cx, view))
        };
        if vm.programs.js_jit_diagnostics_enabled() {
            count_proved_entry_in_lane(vm, target);
        }
        // SAFETY: the record's window of `r` holds its values.
        let passed = unsafe { r.0.add(usize::from(ImmediateLayout::call_window_base(i.imm()))).cast_const() };
        let (registers, base) = step_entry_of(&mut Concrete::new(std::ptr::null()), &mut LaneCrossPlainEntry { cx, r, ip, target, passed, this }, (ARGC, ()));
        next!(cx, registers, base, Carried::script(cx))
    }
}

script_handler! {
    /// `script_call_cross_miss` at a site whose last callee was another program's leaf (`CallEntry::leaf`)
    /// of `ARGC` arguments: activates the leaf window directly without an activation record.
    pub(super) fn script_call_cross_leaf_miss<ARGC: u16>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        let callee = r.get(i.b);
        let index = usize::from(i.call_link.get() ^ PLAIN_LINK);
        if !vm.cross_call_holds(index, callee) || !unsafe { (*cx).leaf.call }.is_null() {
            sibling!(cx, script_call_cross_miss, r, ip, Carried::script_in(cx, view))
        }
        // SAFETY: `cross_call_holds` proved `index` is valid in `cross_targets` and admitted.
        let target = unsafe { &*std::ptr::from_ref(vm.lane_stack.resolved.cross_targets.entries.get_unchecked(index)) };
        let form = target.entry.leaf_form();
        if form == NOT_LEAF || vm.scope.with_entered || vm.lane_stack.refuses() {
            sibling!(cx, script_call_cross_miss, r, ip, Carried::script_in(cx, view))
        }
        let Some(this) = leaf_calls::leaf_this_in_lane(vm, target, form, r.get(i.c)) else {
            sibling!(cx, script_call_cross_miss, r, ip, Carried::script_in(cx, view))
        };
        let Some(argc) = leaf_window_argc(vm, target, ARGC) else {
            sibling!(cx, script_call_cross_miss, r, ip, Carried::script_in(cx, view))
        };
        if vm.programs.js_jit_diagnostics_enabled() {
            count_proved_entry_in_lane(vm, target);
        }
        let (registers, base) = leaf_calls::enter_cross_leaf_in_lane(cx, r, ip, i, target, form, argc, this);
        next!(cx, registers, base, Carried::script(cx))
    }
}

/// Where a call of `callee` at `ip`, whose target cache does not hold it, continues: resolving it
/// (`Vm::resolve_script_call_target`) makes a call, so it runs out of line, and the call continues at
/// `script_call_prove_miss`, which then finds it, at the cross or frame call of another program's, or
/// at `native_call_miss`. `None` leaves the lane.
#[cold]
#[inline(never)]
pub(super) fn resolved_call_form(
    cx: *mut LaneContext,
    ip: Ip,
    i: &LaneInstruction,
    callee: Value,
) -> Option<LaneRow> {
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let vm = unsafe { vm(cx) };
    let cross: LaneRow =
        call_row::<{ protocol_family::SCRIPT_CALL | protocol_misses::script_call::CROSS as u16 }>();
    if vm.cross_call_entry(callee).is_some() {
        requicken(cx, ip, cross);
        return Some(lane_row!(script_call_cross_miss));
    }
    let Some(target) = vm.resolve_script_call_target(code, callee) else {
        return Some(native_call_form(cx, ip, i, callee));
    };
    if target.program() == vm.active.program {
        // Under a pending construction no cached target admits a call (`LaneStack::set_refused`): the
        // call leaves the lane, as it would. Nor in a run that makes no script calls (`NO_SCRIPT_CALLS`),
        // whose admission no target carries: the miss would resolve the target again forever
        // (zlib-wasm, tsf-wasm under `--no-jit`).
        return (!vm.lane_stack.refuses() && vm.lane_stack.script_calls_allowed())
            .then_some(lane_row!(script_call_prove_miss::<ANY_ARGC, false>; ANY_ARGC, false));
    }
    // Another program's callee that needs a frame takes it by the frame call row.
    if target.entry.takes_frame_across() {
        return frame_call_form(cx, ip, i);
    }
    requicken(cx, ip, cross);
    Some(lane_row!(script_call_cross_miss))
}

/// `resolved_call_form` of a callee no script target resolves: a site calling a native takes the
/// native handler from now on, which hands any other callee back; the call runs at `native_call_miss`.
fn native_call_form(cx: *mut LaneContext, ip: Ip, i: &LaneInstruction, callee: Value) -> LaneRow {
    if let Some(FunctionRecord {
        kind: FunctionKind::Native(native),
        ..
    }) = unsafe { vm(cx) }.function_record(callee)
    {
        let native = *native;
        let handler = native_call_handler(native, i, || regexp_calls::length_read(cx, ip, i));
        requicken(cx, ip, handler);
        // A returning call keeps the general native row (`native_call_handler`), which no fused field read runs.
        if !quench_runtime::staged::call_complete::concrete_returns_callee_completion(i.a) {
            native_calls::install_math_field_call(cx, ip, native);
        }
    }
    lane_row!(native_call_miss)
}
