//! Cross-program call misses: the slow paths of calls into another program.

use super::*;
use quench_runtime::staged::call_activation::step_entry_of;
use quench_runtime::staged::Concrete;
use quench_runtime::staged::call_activation::step_activation_of;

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
            sibling!(native_call_miss, r, ip, Carried::script_in(cx, view))
        }
        let Some(target) = vm.linked_cross_call_entry(callee, &i.call_link) else {
            requicken(ip, script_call_handler(i.imm()));
            sibling!(script_call_prove_miss::<ANY_ARGC, false>, r, ip, Carried::script_in(cx, view))
        };
        // SAFETY: as `Vm::script_call_entry`; nothing below resolves a target or collects.
        let target = unsafe { &*target };
        // A callee that needs a frame takes it as `frame_call_in_lane` pushes one.
        if !target.entry.activates_across() && target.entry != CallEntry::Environment {
            sibling!(frame_call_in_lane, r, ip, Carried::script_in(cx, view))
        }
        // A leaf runs on a window without an activation, as its own program's calls run it.
        if let Some((registers, base)) = leaf_calls::cross_leaf_call_in_lane(cx, r, ip, i, target) {
            next!(cx, registers, base, Carried::script(cx))
        }
        let Some(this) = call_this_in_lane(vm, target, r.get(i.c)) else {
            return exit(ip);
        };
        let arguments = ImmediateLayout::call_window_base(i.imm());
        // A plain activation of a window the fixed copies take, not completing its caller,
        // pushes as `script_call_prove_miss`'s does, entering the callee's program
        // (`enter_window_in_lane`'s cross completion); the site calls its fixed form from now on
        // (`script_call_cross_plain_miss`).
        let argc = ImmediateLayout::argument_count(i.imm());
        if target.entry == CallEntry::Activates
            && i.a & quench_runtime::bytecode::RETURN_REGISTER == 0
            && argc <= FIXED_ARGUMENT_COPIES
            && admits_window_in_lane(vm, target, argc)
        {
            // The link now proves the plain form (`PLAIN_LINK`): this callee's entry activates
            // plainly and its window takes `argc`, facts fixed for the callee in this generation.
            i.call_link.set(i.call_link.get() | PLAIN_LINK);
            requicken(ip, cross_plain_handler(argc));
            // SAFETY: the record's window of `r` holds its values.
            let passed = unsafe { r.0.add(usize::from(arguments)).cast_const() };
            let (registers, base) = step_entry_of(&mut Concrete::new(std::ptr::null()), &mut LanePlainEntry::<true, false> { cx, r, ip, target, passed, this, constructs: false }, (argc, ()));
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
        if !vm.cross_call_holds(index, callee) {
            sibling!(script_call_cross_miss, r, ip, Carried::script_in(cx, view))
        }
        // SAFETY: `cross_call_holds` found the entry within the cache; nothing below resolves a
        // target or collects.
        let target = unsafe { &*std::ptr::from_ref(vm.lane_stack.resolved.cross_targets.entries.get_unchecked(index)) };
        debug_assert!(target.entry == CallEntry::Activates && quench_runtime::staged::call::concrete_fits(u64::from(target.params), u64::from(ARGC)));
        // The stack's room is the one test that stays per call: it is the push's depth check.
        if !activation_room_in_lane(vm, target) {
            sibling!(script_call_cross_miss, r, ip, Carried::script_in(cx, view))
        }
        let Some(this) = direct_call_this_in_lane(vm, target, r.get(i.c)) else {
            sibling!(script_call_cross_miss, r, ip, Carried::script_in(cx, view))
        };
        // SAFETY: the record's window of `r` holds its values.
        let passed = unsafe { r.0.add(usize::from(ImmediateLayout::call_window_base(i.imm()))).cast_const() };
        let (registers, base) = step_entry_of(&mut Concrete::new(std::ptr::null()), &mut LanePlainEntry::<true, false> { cx, r, ip, target, passed, this, constructs: false }, (ARGC, ()));
        next!(cx, registers, base, Carried::script(cx))
    }
}

script_handler! {
    /// `script_call_prove_miss` of a callee its target cache does not hold: resolving it
    /// (`Vm::resolve_script_call_target`) makes a call, so it runs out of line and the call
    /// continues at `script_call_prove_miss`, which then finds it, or at `native_call_miss`.
    #[inline(never)]
    pub(super) fn script_call_resolve_miss<>(cx, r, ip, i, view) {
        // SAFETY: the context's program outlives the lane run.
        let code = unsafe { &*(*cx).code };
        let vm = unsafe { vm(cx) };
        let callee = r.get(i.b);
        if vm.cross_call_entry(callee).is_some() {
            requicken(ip, call_row::<{ protocol_family::SCRIPT_CALL | protocol_misses::script_call::CROSS as u16 }>());
            sibling!(script_call_cross_miss, r, ip, Carried::script_in(cx, view))
        }
        if let Some(target) = vm.resolve_script_call_target(code, callee) {
            if target.program() == vm.active.program {
                // Under a pending construction no cached target admits a call
                // (`LaneStack::set_refused`): the call leaves the lane, as it would. Nor in a run that
                // makes no script calls (`NO_SCRIPT_CALLS`), whose admission no target carries: the
                // miss would resolve the target again forever (zlib-wasm, tsf-wasm under `--no-jit`).
                if vm.lane_stack.refuses() || !vm.lane_stack.script_calls_allowed() {
                    return exit(ip);
                }
                sibling!(script_call_prove_miss::<ANY_ARGC, false>, r, ip, Carried::script_in(cx, view))
            }
            // Another program's callee that needs a frame takes it as `frame_call_in_lane`
            // pushes one.
            if !target.entry.activates() {
                sibling!(frame_call_in_lane, r, ip, Carried::script_in(cx, view))
            }
            requicken(ip, call_row::<{ protocol_family::SCRIPT_CALL | protocol_misses::script_call::CROSS as u16 }>());
            sibling!(script_call_cross_miss, r, ip, Carried::script_in(cx, view))
        }
        // A site calling a native takes the native handler from now on, which hands any other
        // callee back.
        if let Some(FunctionRecord { kind: FunctionKind::Native(native), .. }) = vm.function_record(callee) {
            let native = *native;
            let handler = native_call_handler(native, i, || call_result_dead_in_lane(cx, ip, i), || regexp_calls::length_read(cx, ip, i));
            requicken(ip, handler);
            if handler as *const () != call_row::<{ protocol_family::NATIVE_CALL | protocol_misses::native_call::NATIVE as u16 }>() as *const () {
                native_calls::install_math_field_call(cx, ip, native);
            }
        }
        sibling!(native_call_miss, r, ip, Carried::script_in(cx, view))
    }
}
