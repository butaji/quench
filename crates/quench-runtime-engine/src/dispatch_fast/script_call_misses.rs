//! Script call misses: the slow paths of script call records.

use super::*;
use quench_runtime::staged::Concrete;
use quench_runtime::staged::call_activation::step_activation_of;
use quench_runtime::staged::call_activation::step_entry_of;

/// The call form a site calls a linked target whose entry is not a plain activation with, from now on:
/// an environment or keeping activation its own handler, a leaf its leaf form, and any other entry the
/// out-of-line form, which sorts them out.
fn entry_call_form(entry: CallEntry, i: &LaneInstruction) -> LaneRow {
    match entry {
        CallEntry::Environment => call_row::<
            { protocol_family::SCRIPT_CALL | protocol_misses::script_call::ENVIRONMENT as u16 },
        >(),
        CallEntry::Settles => call_row::<
            { protocol_family::SCRIPT_CALL | protocol_misses::script_call::SETTLES as u16 },
        >(),
        CallEntry::Keeps | CallEntry::Gathers => protocol_handler::<
            { quench_runtime::bytecode::CALL_ROW as u16 },
            ACC_NONE,
            { protocol_family::ENTRY | protocol_misses::entry::SCRIPT_CALL_KEEPING as u16 },
        >(),
        entry if entry.leaf_form() != NOT_LEAF => leaf_call_handler(entry, i),
        _ => {
            call_row::<{ protocol_family::SCRIPT_CALL | protocol_misses::script_call::FULL as u16 }>(
            )
        }
    }
}

script_handler! {
    /// The miss of a call row (`script_call_row`) whose entry the row does not admit: the target the
    /// site links, which takes its entry's form where that is not a plain activation
    /// (`entry_call_form`), and the out-of-line form where the site's arguments are more than
    /// it takes. Else the entry is proved (`Admission::UNPROVEN` cleared), the link marks it (`PLAIN_LINK`),
    /// and the call runs through its row, which admits it by the entry's proof, the argument count and the
    /// room (`CallFrame::call_entry`). A returning call the run refuses (`returning_call_admitted`) takes the
    /// general path. An entry already proved, whose row declined the call, takes the full form: the row's
    /// decline is final, so the row is not entered again. A callee whose cell holds a body is proved too:
    /// the row's activation tests the cell.
    #[cold]
    #[inline(never)]
    pub(crate) fn script_call_prove_miss<ARGC: u16, PLAIN: bool>(cx, r, ip, i, view) {
        if !unsafe { (*cx).script_calls } {
            return exit(ip);
        }
        let vm = unsafe { vm(cx) };
        let Some(target) = vm.linked_script_call_entry(r.get(i.b), &i.call_link) else {
            let Some(form) = resolved_call_form(cx, ip, i, r.get(i.b)) else { return exit(ip) };
            sibling!(cx, form.dispatch(), r, ip, Carried::script_in(cx, view))
        };
        // SAFETY: as `Vm::script_call_entry`; nothing below resolves a target or collects.
        let target = unsafe { &*target };
        if target.entry != CallEntry::Activates {
            let form = entry_call_form(target.entry, i);
            requicken(cx, ip, form);
            sibling!(cx, form.dispatch(), r, ip, Carried::script_in(cx, view))
        }
        let returns = i.a & quench_runtime::bytecode::RETURN_REGISTER != 0;
        let argc = call_argument_count::<ARGC>(i);
        if returns && !returning_call_admitted(cx) {
            let Some((registers, base)) = try_plain_tail_call(cx, r, i, target, argc) else {
                return exit(ip);
            };
            next!(cx, registers, base, Carried::script(cx))
        }
        if argc > FIXED_ARGUMENT_COPIES || !quench_runtime::staged::call::concrete_fits(u64::from(target.params), u64::from(argc)) {
            sibling!(cx, script_call_full_miss, r, ip, Carried::script_in(cx, view))
        }
        // The proof (`Admission::UNPROVEN`): the entry, which the link names, now admits the row's calls
        // from every site whose arguments it takes.
        let (index, resolved) = (link_index(i.call_link.get()), std::ptr::from_ref(target));
        let entry = &mut vm.lane_stack.resolved.script_targets.entries[index];
        debug_assert!(std::ptr::eq(entry, resolved), "the link names the entry it resolved");
        // An entry proved already is a site meeting another callee than its link named (a polymorphic
        // `this.task.run(p)`): the link now names this one, and the call activates in place, not
        // back through the row, which declined it.
        if entry.admission.0 & Admission::UNPROVEN == 0 {
            match unproven_binding_in_lane::<ARGC>(cx, (r, ip), i, target) {
                Some(Ok((passed, argc, this))) => {
                    let entry = &mut LanePlainEntry::<false, false> { cx, r, ip, target, passed, this, constructs: false };
                    let (registers, base) = step_entry_of(&mut Concrete::new(std::ptr::null()), entry, (argc, ()));
                    next!(cx, registers, base, Carried::script(cx))
                }
                Some(Err(resumed)) => resume!(cx, resumed),
                None => sibling!(cx, script_call_full_miss, r, ip, Carried::script_in(cx, view)),
            }
        }
        entry.admission.0 &= !Admission::UNPROVEN;
        debug_assert!(entry.admission == vm.lane_stack.admission, "an admitted entry's word is the lane's");
        i.call_link.set(i.call_link.get() | PLAIN_LINK);
        let row = script_call_row(ARGC, PLAIN, returns);
        sibling!(cx, row.dispatch(), r, ip, Carried::script_in(cx, view))
    }
}

/// The `script_call_prove_miss` argument count of a record its view did not resolve.
pub(super) const ANY_ARGC: u16 = u16::MAX;

#[inline]
fn try_plain_tail_call(
    cx: *mut LaneContext,
    r: Registers,
    i: &LaneInstruction,
    target: &ScriptCallTarget,
    argc: u16,
) -> Option<(Registers, Ip)> {
    let vm = unsafe { vm(cx) };
    let this = direct_call_this_in_lane(vm, target, r.get(i.c))?;
    let arguments = ImmediateLayout::call_window_base(i.imm());
    // SAFETY: the call's window of `r` holds `argc` arguments.
    let passed = unsafe { r.0.add(usize::from(arguments)).cast_const() };
    tail_call_plain_in_lane(cx, vm, r, target, passed, argc, this)
}

#[inline]
pub(super) fn try_target_tail_call(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    target: &ScriptCallTarget,
    this: Value,
) -> Option<(Registers, Ip)> {
    let vm = unsafe { vm(cx) };
    if target.entry == CallEntry::Environment {
        // SAFETY: the call's window holds the registers of the running frame.
        let passed = unsafe { call_window_in_lane(r, i) };
        return tail_call_environment_in_lane(cx, vm, r, ip, target, passed, this);
    }
    let arguments = ImmediateLayout::call_window_base(i.imm());
    let argc = ImmediateLayout::argument_count(i.imm());
    // SAFETY: the call's window of `r` holds `argc` arguments.
    let passed = unsafe { r.0.add(usize::from(arguments)).cast_const() };
    tail_call_plain_in_lane(cx, vm, r, target, passed, argc, this)
}

script_handler! {
    /// The out-of-line form of a call row, so the plain call keeps its registers: a receiver
    /// whose binding reads the heap (`call_this_in_lane`), a forwarding target, which takes
    /// `script_call_keeping_miss`, and a target whose body is a read (`CallEntry::Reads`,
    /// `CallEntry::ReadsElement`), whose hit (`call_read_in_lane`) completes the
    /// call with its value as the callee's return would; a call that returns its callee's
    /// completion completes its caller in turn (`lane_return_value!`). Anything else
    /// activates the callee. A site that called such a target calls this form directly, so it
    /// makes the row's own entry tests.
    #[inline(never)]
    pub(super) fn script_call_full_miss<>(cx, r, ip, i, view) {
        if !unsafe { (*cx).script_calls } {
            return exit(ip);
        }
        let vm = unsafe { vm(cx) };
        let callee = r.get(i.b);
        if constructing_in_lane(vm, callee) {
            sibling!(cx, native_call_miss, r, ip, Carried::script_in(cx, view))
        }
        let Some(target) = vm.linked_script_call_entry(callee, &i.call_link) else {
            let Some(form) = resolved_call_form(cx, ip, i, callee) else { return exit(ip) };
            sibling!(cx, form.dispatch(), r, ip, Carried::script_in(cx, view))
        };
        // SAFETY: as `Vm::script_call_entry`; a read resolves no target and collects nothing.
        let target = &unsafe { *target };
        if target.entry == CallEntry::Frame {
            let Some(row) = frame_call_form(cx, ip, i) else { return exit(ip) };
            sibling!(cx, row.dispatch(), r, ip, Carried::script_in(cx, view))
        }
        if target.entry == CallEntry::Environment {
            // The site calls its environment target's form directly from now on.
            requicken(cx, ip, call_row::<{ protocol_family::SCRIPT_CALL | protocol_misses::script_call::ENVIRONMENT as u16 }>());
            sibling!(cx, script_call_environment_miss, r, ip, Carried::script_in(cx, view))
        }
        if target.settles() {
            sibling!(cx, script_call_settles_miss, r, ip, Carried::script_in(cx, view))
        }
        if target.forwards() {
            sibling!(cx, script_call_keeping_miss, r, ip, Carried::script_in(cx, view))
        }
        // A receiver whose binding reads the heap takes the general form.
        let Some(this) = direct_call_this_in_lane(vm, target, r.get(i.c)) else {
            sibling!(cx, script_call_general_miss, r, ip, Carried::script_in(cx, view))
        };
        let arguments = ImmediateLayout::call_window_base(i.imm());
        let argc = ImmediateLayout::argument_count(i.imm());
        let returns = i.a & quench_runtime::bytecode::RETURN_REGISTER != 0;
        // Past the forwards, settling, frame and environment tests above, `activation_form` holds
        // exactly when the entry activates (its plain or keeping form), so this is the same test.
        let value = if body_calls::activation_form(target, argc).is_some() {
            None
        } else {
            let passed = ReadArguments { registers: r, base: arguments, passed: argc };
            if returns && !returning_call_admitted(cx) {
                // SAFETY: `script_call_full_miss` only handles same-program targets; no memo requicken for tail calls.
                unsafe { read_answer_in_lane(cx, target, passed, this) }
            } else {
                // SAFETY: as `call_read_in_lane`.
                unsafe { answered_call_in_lane(cx, ip, target, passed, this) }
            }
        };
        let Some(value) = value else {
            // An activation keeping values past the parameters, a full lane stack or another
            // program's target takes the general form (`activate_in_lane`). A callee that drops
            // the values past its parameters is passed those alone, as `activate_in_lane` passes them.
            if returns
                && !returning_call_admitted(cx)
                && let Some((registers, base)) = try_plain_tail_call(cx, r, i, target, argc)
            {
                next!(cx, registers, base, Carried::script(cx))
            }
            if (argc > target.params && !target.drops_extra_arguments())
                || !activation_room_in_lane(vm, target)
                || (returns && !returning_call_admitted(cx))
                || vm.scope.with_entered
            {
                sibling!(cx, script_call_general_miss, r, ip, Carried::script_in(cx, view))
            }
            // SAFETY: the call's window of `r` holds its `argc` values.
            let passed = unsafe { r.0.add(usize::from(arguments)).cast_const() };
            let (registers, base) =
                step_entry_of(&mut Concrete::new(std::ptr::null()), &mut LanePlainEntry::<false, false> { cx, r, ip, target, passed, this, constructs: false }, (argc.min(target.params), ()));
            next!(cx, registers, base, Carried::script_in(cx, view))
        };
        if !returns {
            r.set(i.a, value);
            next!(cx, r, following(ip), Carried::script_in(cx, view))
        }
        lane_return_value!(cx, ip, value)
    }
}

script_handler! {
    /// `script_call_full_miss`'s activation of a call its form declines: a receiver whose
    /// binding reads the heap (`call_this_in_lane`), values past the parameters, which the
    /// keeping activation holds, or a full lane stack (`activate_in_lane`). Out of line, so the
    /// full form makes no call; it reads no target, which the full form already answered.
    #[inline(never)]
    pub(super) fn script_call_general_miss<>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        let callee = r.get(i.b);
        let target = vm
            .linked_script_call_entry(callee, &i.call_link)
            .filter(|_| !constructing_in_lane(vm, callee));
        // A linked target exists only while the run calls script functions (`linked_script_call_entry`).
        debug_assert!(unsafe { (*cx).script_calls } || target.is_none());
        // SAFETY: as `Vm::script_call_entry`; nothing below resolves a target or collects.
        let Some(target) = target.map(|target| unsafe { &*target }).filter(|target| {
            !matches!(target.entry, CallEntry::Frame | CallEntry::Environment | CallEntry::Settles) && !target.forwards()
        }) else {
            sibling!(cx, script_call_full_miss, r, ip, Carried::script_in(cx, view))
        };
        let Some(this) = call_this_in_lane(vm, target, r.get(i.c)) else {
            return exit(ip);
        };
        if i.a & quench_runtime::bytecode::RETURN_REGISTER != 0 && !returning_call_admitted(cx) {
            let Some((registers, base)) = try_target_tail_call(cx, r, ip, i, target, this) else {
                return exit(ip);
            };
            next!(cx, registers, base, Carried::script(cx))
        }
        let arguments = ImmediateLayout::call_window_base(i.imm());
        match step_activation_of(&mut Concrete::new(std::ptr::null()), &mut LanePlainActivation::new(cx, r, ip, target, arguments, (this, false)), ()) {
            Ok((registers, base)) => next!(cx, registers, base, Carried::script_in(cx, view)),
            Err(next) => next,
        }
    }
}

script_handler! {
    /// `script_call_full_miss` of an environment target (`CallEntry::Environment`), out of
    /// line so the other calls keep their registers: its activation holds its environment
    /// and locals (`activate_environment_in_lane`). Any other callee takes the full form.
    #[inline(never)]
    pub(super) fn script_call_environment_miss<>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        let callee = r.get(i.b);
        if constructing_in_lane(vm, callee) {
            sibling!(cx, script_call_full_miss, r, ip, Carried::script_in(cx, view))
        }
        // The site's linked entry, which a fresh closure of a function already resolved relinks
        // (`Vm::linked_script_call_entry`); a callee with no target yet resolves in the full form.
        // No entry exists while the run calls no script functions, so that case takes the full
        // form too, which exits (`script_call_full_miss`).
        let Some(target) = vm.linked_script_call_entry(callee, &i.call_link) else {
            sibling!(cx, script_call_full_miss, r, ip, Carried::script_in(cx, view))
        };
        debug_assert!(unsafe { (*cx).script_calls });
        // SAFETY: as `Vm::script_call_entry`; nothing below resolves a target or collects.
        let target = unsafe { &*target };
        if target.entry != CallEntry::Environment {
            // A site this form serves calls the full form once its callee's target differs.
            requicken(cx, ip, call_row::<{ protocol_family::SCRIPT_CALL | protocol_misses::script_call::FULL as u16 }>());
            sibling!(cx, script_call_full_miss, r, ip, Carried::script_in(cx, view))
        }
        let Some(this) = call_this_in_lane(vm, target, r.get(i.c)) else {
            return exit(ip);
        };
        // SAFETY: the call's window is registers of the running function.
        let passed = unsafe { call_window_in_lane(r, i) };
        if i.a & quench_runtime::bytecode::RETURN_REGISTER != 0 && !returning_call_admitted(cx) {
            let Some((registers, base)) =
                tail_call_environment_in_lane(cx, vm, r, ip, target, passed, this)
            else {
                return exit(ip);
            };
            next!(cx, registers, base, Carried::script(cx))
        }
        let mut call = LaneEnvironmentCall { cx, r, ip, target, passed, this, constructs: false };
        match step_activation_of(&mut Concrete::new(std::ptr::null()), &mut call, ()) {
            Ok((registers, base)) => next!(cx, registers, base, Carried::script_in(cx, view)),
            Err(next) => next,
        }
    }
}

script_handler! {
    /// `script_call_full_miss` of a non-suspending async target (`CallEntry::Settles`), out of
    /// line so the other calls keep their registers: the call makes its promise first, as
    /// `Vm::try_settling_call` does, then activates the body, whose return settles it
    /// (`Completion::SettlesPromise`). A call passing values past the parameters, a `with`
    /// scope or a host observing promise lifecycles takes the general path, which settles the
    /// promise in a frame, and so does a full lane stack, which grows first
    /// (`script_call_frame_in_lane`). Any other callee takes the full form.
    #[inline(never)]
    pub(super) fn script_call_settles_miss<>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        let callee = r.get(i.b);
        let target = vm
            .linked_script_call_entry(callee, &i.call_link)
            .filter(|_| !constructing_in_lane(vm, callee));
        // A linked target exists only while the run calls script functions (`linked_script_call_entry`).
        debug_assert!(unsafe { (*cx).script_calls } || target.is_none());
        // SAFETY: as `Vm::script_call_entry`; the target is copied before anything allocates.
        let Some(target) = target.map(|target| unsafe { *target }).filter(ScriptCallTarget::settles) else {
            requicken(cx, ip, call_row::<{ protocol_family::SCRIPT_CALL | protocol_misses::script_call::FULL as u16 }>());
            sibling!(cx, script_call_full_miss, r, ip, Carried::script_in(cx, view))
        };
        let returns = i.a & quench_runtime::bytecode::RETURN_REGISTER != 0;
        // A returning call of a body that may suspend takes the general path, as
        // `Vm::try_settling_call` declines it: the general loop's `Await` makes the
        // continuation only for a call whose caller keeps its result, and a caller that returns
        // the promise would otherwise suspend with it ("await requires async continuation").
        if ImmediateLayout::argument_count(i.imm()) > target.params
            || (returns && (!returning_call_admitted(cx) || settling_body_suspends(cx, &target)))
            || vm.scope.with_entered
            || vm.host.observes_promise_lifecycle()
        {
            return exit(ip);
        }
        if !activation_room_in_lane(vm, &target) {
            return script_call_frame_in_lane(ip, usize::from(target.room));
        }
        let Some(this) = call_this_in_lane(vm, &target, r.get(i.c)) else {
            return exit(ip);
        };
        // Without lifecycle hooks the promise's allocation runs no guest code and collects
        // nothing (`note_allocation` makes a collection due at the next frame boundary).
        let root = if ImmediateLayout::call_result_awaited_in_lane(i.imm()) {
            None
        } else {
            let Ok(promise) = vm.promise_object() else {
                return exit(ip);
            };
            note_allocation(vm);
            Some(vm.hold_root(promise))
        };
        let (registers, base) = if target.settles_in_environment() {
            // SAFETY: the call's window is registers of the running function.
            let passed = unsafe { call_window_in_lane(r, i) };
            match activate_settling_environment(cx, r, ip, &target, passed, this) {
                Ok(entered) => entered,
                Err(next) => {
                    // A refused activation releases the promise's root before any effect.
                    if let Some(root) = root {
                        vm.drop_root(root);
                    }
                    return next;
                }
            }
        } else {
            let arguments = ImmediateLayout::call_window_base(i.imm());
            push_activation_in_lane::<false, true>(cx, r, ip, &target, arguments, this, false)
        };
        // The promise rides in the activation's side record (one-frame-one-call.md F4 (3)).
        vm.lane_stack.attach_payload(SidePayload::Settles(root));
        next!(cx, registers, base, Carried::script_in(cx, view))
    }
}

/// `activate_in_lane` past its checks: the call passes at most `target`'s parameters, the lane
/// stack has room (`activation_room_in_lane`), and the call may complete its caller. Pushes
/// the activation and returns its registers and the callee's first record; it makes no
/// call, so a handler activating through it keeps its registers. Without `GENERAL` its
/// callers (the fast call forms) have sent another program's target to the general form
/// (`crosses_in_lane`).
#[inline(always)]
pub(super) fn push_activation_in_lane<const GENERAL: bool, const SETTLES: bool>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    arguments: u16,
    this: Value,
    constructs: bool,
) -> (Registers, Ip) {
    // SAFETY: `ip` is a record of the running view, whose window of `r` holds its values.
    let (passed, argc) = unsafe {
        (
            r.0.add(usize::from(arguments)).cast_const(),
            ImmediateLayout::argument_count((*ip).imm()),
        )
    };
    step_entry_of(
        &mut Concrete::new(std::ptr::null()),
        &mut LanePlainEntry::<GENERAL, SETTLES> {
            cx,
            r,
            ip,
            target,
            passed,
            this,
            constructs,
        },
        (argc, ()),
    )
}

/// The environment activation (`activate_environment_in_lane`) of settling `target`, called at
/// `ip` with registers `r`, passing `passed` with receiver `this`: its return settles the call's
/// promise, whose root its side record keeps (`Completion::SettlesPromise`, `SidePayload::Settles`).
/// An activation refused leaves the caller to release it, before any effect.
fn activate_settling_environment(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    passed: &[Value],
    this: Value,
) -> Result<(Registers, Ip), Ip> {
    let entered = step_activation_of(
        &mut Concrete::new(std::ptr::null()),
        &mut LaneEnvironmentCall {
            cx,
            r,
            ip,
            target,
            passed,
            this,
            constructs: false,
        },
        (),
    );
    let vm = unsafe { vm(cx) };
    // The caller attaches the promise's root to the activation (`SidePayload::Settles`), and
    // releases it where the activation is refused.
    if entered.is_ok() {
        vm.lane_stack.recomplete_top(Completion::SettlesPromise);
    }
    entered
}
