//! dispatch_fast: body entry.
#![allow(unused_imports)]
use super::*;
use quench_runtime::staged::Concrete;
use quench_runtime::staged::call_activation::{ActivationCall, PlainWindow, step_activation_of};

/// A plain activation of the lane (`staged::call_activation::step_activation_of`): the call at `ip`
/// of `target` from registers `r`, its values from register `arguments` on, with receiver `this`.
/// A call passing more values than `target` keeps as parameters takes the keeping form; the step
/// answers the activation's registers and the callee's first record, or the record to continue at.
pub(super) struct LanePlainActivation<'a> {
    pub(super) cx: *mut LaneContext,
    pub(super) r: Registers,
    pub(super) ip: Ip,
    pub(super) target: &'a ScriptCallTarget,
    pub(super) arguments: u16,
    pub(super) this: Value,
    pub(super) constructs: bool,
}

impl ActivationCall<Concrete> for LanePlainActivation<'_> {
    type Out = Result<(Registers, Ip), Ip>;
    type Bound = ();
    type Window = PlainWindow<u64>;

    fn bind(&mut self) -> Result<(u16, ()), Self::Out> {
        let (cx, ip, target) = (self.cx, self.ip, self.target);
        // SAFETY: `ip` is a record of the running view.
        let argc = ImmediateLayout::argument_count(unsafe { (*ip).imm() });
        if plain_activation_refused(cx, unsafe { vm(cx) }, ip) {
            return Err(Err(exit(ip)));
        }
        if keeps_passed_values(target, argc) {
            return Err(keeping_form_entry_in_lane(cx, self.r, ip, target, self.arguments, self.this, self.constructs));
        }
        Ok((argc.min(target.params), ()))
    }

    fn room(&mut self, _stage: &mut Concrete, _argc: u16) -> [(u64, u64); 2] {
        let stack = &unsafe { vm(self.cx) }.lane_stack;
        [
            (stack.activation_count() as u64, stack.activation_limit.get() as u64),
            (stack.values.room() as u64, u64::from(self.target.room)),
        ]
    }

    fn no_room(&mut self, _argc: u16) -> Self::Out {
        Err(script_call_frame_in_lane(self.ip, usize::from(self.target.room)))
    }

    fn window(&mut self, _stage: &mut Concrete, argc: u16) -> (u64, PlainWindow<u64>) {
        // SAFETY: the call's window of `r` holds its `argc` values.
        let arguments = unsafe { self.r.0.add(usize::from(self.arguments)) }.expose_provenance() as u64;
        let registers = unsafe { vm(self.cx) }.lane_stack.values.top().expose_provenance() as u64;
        (registers, PlainWindow { arguments, count: argc, live: u16::from(self.target.fill).max(argc) })
    }

    fn entered(&mut self, _stage: &mut Concrete, registers: u64, (argc, ()): (u16, ())) -> Self::Out {
        let vm = unsafe { vm(self.cx) };
        let target = self.target;
        let registers = std::ptr::with_exposed_provenance_mut::<Value>(registers as usize);
        // SAFETY: capacity holds the window's admitted room (`ScriptCallTarget::room`).
        unsafe { vm.lane_stack.values.set_top(registers.add(usize::from(target.registers) + lane_values::CONTEXT)) };
        let (r, ip, this, constructs) = (self.r, self.ip, self.this, self.constructs);
        Ok(enter_window_of_in_lane::<true, false, true>(
            self.cx, vm, r, ip, target, Registers(registers), argc, this, constructs, None, None,
        ))
    }
}

/// Whether the lane refuses the plain activation of the call record `ip`: a call that returns its callee's
/// completion completes its caller too, which only an activation's return does in the lane (a host permitting
/// proper tail calls sends strict terminal calls to the general dispatch path), and no call runs under an open
/// `with` scope.
#[inline]
fn plain_activation_refused(cx: *mut LaneContext, vm: &Vm, ip: Ip) -> bool {
    // SAFETY: `ip` is a record of the running view.
    let returns = unsafe { (*ip).a } & quench_runtime::bytecode::RETURN_REGISTER != 0;
    (returns && !returning_call_admitted(cx)) || vm.scope.with_entered
}

/// Whether a call of `target` passed `argc` values keeps the values past its parameters: those stay observable
/// (legacy `f.arguments`, a frame made of the activation), so the keeping activation holds them after the
/// registers. A callee no legacy reflection observes is passed its parameters alone, as its frame would keep them.
#[inline]
fn keeps_passed_values(target: &ScriptCallTarget, argc: u16) -> bool {
    argc > target.params && (!target.drops_extra_arguments() || target.forwards())
}

/// `activate_in_lane`'s keeping form, for a call passed more values than its target keeps as parameters: a call
/// keeping every value it was passed, a rest body's array aside, takes the plain push with the values after
/// its registers.
#[cold]
#[inline(never)]
fn keeping_form_entry_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    arguments: u16,
    this: Value,
    constructs: bool,
) -> Result<(Registers, Ip), Ip> {
    if !constructs && target.entry != CallEntry::Gathers {
        return activate_keeping_window_in_lane::<true>(cx, r, ip, target, arguments, this);
    }
    activate_keeping_in_lane::<true>(
        cx,
        r,
        ip,
        target,
        ActivationArguments::Window(arguments),
        this,
        constructs,
        None,
    )
}

/// Whether the lane stack takes `target`'s activation: capacity, the guest-call budget and
/// a due collection (`LaneStack::activation_limit`).
#[inline(always)]
pub(super) fn activation_room_in_lane(vm: &Vm, target: &ScriptCallTarget) -> bool {
    vm.lane_stack.admits_activations(1)
        && quench_runtime::staged::call::concrete_fits(
            vm.lane_stack.values.room() as u64,
            u64::from(target.room),
        )
}

/// Whether `target` takes `argc` arguments and the lane stack holds it: `staged::call::admit_room` run on words.
#[inline(always)]
pub(super) fn admits_window_in_lane(vm: &Vm, target: &ScriptCallTarget, argc: u16) -> bool {
    quench_runtime::staged::call::concrete_fits(u64::from(target.params), u64::from(argc))
        && activation_room_in_lane(vm, target)
}

/// Where the lane continues after a frameless activation's tier prologue (the tier prologue row (`PrologueFrame::tier_prologue`)): at the record
/// a compiled body's result completes (`Vm::js_tier_activation_entry`), result in its register, else at its first
/// record. Shared by the prologue's staged row (`EntryHost`) and its hand body.
#[inline(always)]
pub(super) fn tier_prologue_resumed(
    cx: *mut LaneContext,
    r: Registers,
    view: Carried,
    function: u32,
    params: usize,
) -> Resumed {
    let vm = unsafe { vm(cx) };
    // SAFETY: the activation just set the context to its own function's.
    let base = unsafe { (*cx).base };
    // SAFETY: the program's views outlive the lane run.
    let own = unsafe { &*(*cx).views }
        .get(function as usize)
        .and_then(quench_runtime::vm::program_store::derived_lane_view);
    // A body warming between attempts has nothing to enter: the entry is counted and its first record runs.
    if let Some(own) = own
        && vm.programs.js_jit_lane_methods_enabled()
        && own.counted_between_attempts(false)
    {
        return Resumed::At(r, base, Carried::script_in(cx, view));
    }
    tier_prologue_entry(cx, r, view, function, params, own, base)
}

/// `tier_prologue_resumed` past its counted hit: a function of a program with a loaded AOT image enters the
/// image's body at its first entry; any other enters its tier (`tier_direct_in_lane`, `tier_enter_in_lane`).
#[cold]
#[inline(never)]
fn tier_prologue_entry(
    cx: *mut LaneContext,
    r: Registers,
    view: Carried,
    function: u32,
    params: usize,
    own: Option<&LaneView>,
    base: Ip,
) -> Resumed {
    let vm = unsafe { vm(cx) };
    // A function of a program with a loaded AOT image enters the image's body at its first entry.
    if let Some(own) = own
        && vm.images_run_in_lane()
        && vm
            .programs
            .ahead_images(unsafe { (*cx).program }, unsafe { &*(*cx).code })
            .is_some()
    {
        return image_prologue_entry(cx, r, view, function, own);
    }
    // SAFETY: the activation's registers hold its parameters from its first.
    let parameters = unsafe { std::slice::from_raw_parts(r.0, params) };
    let entered = own
        .and_then(|own| tier_direct_in_lane(vm, own, parameters))
        .or_else(|| tier_enter_in_lane(cx, function, own, parameters));
    if let Some((pc, register, value)) = entered {
        r.set(register, value);
        // SAFETY: the tier returns a PC of the function, whose records are contiguous.
        return Resumed::At(r, unsafe { base.add(pc) }, Carried::script_in(cx, view));
    }
    Resumed::At(r, base, Carried::script_in(cx, view))
}

/// `tier_prologue_entry` for a function whose AOT image holds its body: the body's entry at the prologue record,
/// which the tier claimed (`claim_for_tier`).
#[cold]
#[inline(never)]
fn image_prologue_entry(
    cx: *mut LaneContext,
    r: Registers,
    view: Carried,
    function: u32,
    own: &LaneView,
) -> Resumed {
    // SAFETY: the prologue is this record, written when the tier claimed the function (`claim_for_tier`).
    let prologue = own.prologue.get().cast_const();
    body_calls::enter_published_body(
        cx,
        prologue,
        r,
        view,
        function,
        unsafe { (*prologue).b } != 0,
    )
}

/// The protocol row of a frameless activation's tier prologue record (`TierPrologue`): the staged prologue
/// row (`PrologueFrame::tier_prologue`); a record it leaves takes the general step.
pub(super) const fn tier_prologue_row() -> Handler {
    protocol_row!(
        { quench_runtime::bytecode::TIER_PROLOGUE as u16 },
        ACC_NONE,
        { protocol_family::ENTRY | protocol_misses::entry::TIER_PROLOGUE as u16 }
    )
}

/// The protocol row of a specialized body's prologue record (`BodyEntry`): the staged prologue row
/// (`PrologueFrame::body_entry`); a record it leaves takes the general step.
pub(super) const fn body_entry_row() -> Handler {
    protocol_row!({ quench_runtime::bytecode::BODY_ENTRY as u16 }, ACC_NONE, {
        protocol_family::ENTRY | protocol_misses::entry::BODY_ENTRY as u16
    })
}

/// The receiver word a body is entered with: the activation's `this` (bound by `direct_call_this_in_lane`)
/// where the body reads it (`LaneView::binds_this`), else `DELETED`, at which its `LoadThis` leaves.
#[inline(always)]
pub(super) fn entry_receiver_in_lane(cx: *mut LaneContext, binds_this: bool) -> Value {
    // SAFETY: the context is the running activation's, or the leaf's callee.
    if binds_this {
        unsafe { this_in_lane(cx, (*cx).registers) }.unwrap_or(Value::DELETED)
    } else {
        Value::DELETED
    }
}

/// Where the lane continues after a run of `method`, `own`'s body, that ran on the
/// activation `cx` holds, with registers `r`, and ended at `exit`: a returned run completes
/// the activation (no leave to resolve, no frame to materialize), any other leave resumes
/// where it names (`body_left_in_lane`); `started` is the audit's clock for this entry, read once
/// the run's leave is resolved.
#[inline(always)]
pub(super) fn body_concluded_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    own: &LaneView,
    method: &crate::compiled::LaneMethod,
    left: crate::compiled::LaneExit,
    function: u32,
) -> Resumed {
    let base = unsafe { (*cx).base };
    if let crate::compiled::LaneExit::Returned { pc, value } = left {
        record_end_in_lane(cx, own, method, left);
        // SAFETY: as `leave_counts_in_lane`; a completed run carries no warming callee.
        unsafe { (*cx).callee_warming = false };
        note_body_end_in_lane(cx, own, left, |_| {});
        // SAFETY: the record that completes the activation is one of its function's.
        return returned_in_lane(cx, unsafe { base.add(pc) }, value);
    }
    let counts = leave_counts_in_lane(cx, left);
    let (resumed, feedback) = body_left_in_lane(cx, r, own, method, left);
    // Counted once the leave is resolved: a retirement or reoptimization moves the body.
    if counts {
        note_body_end_in_lane(cx, own, feedback, |left| {
            note_leave_in_lane(cx, function, left)
        })
    } else {
        note_warming_leave_in_lane(cx, own)
    }
    body_resumed_in_lane(cx, ip, resumed)
}

/// Where the lane continues after a lane body's resolved leave `resumed`, which left at `ip`.
#[inline(always)]
pub(super) fn body_resumed_in_lane(cx: *mut LaneContext, ip: Ip, resumed: LaneBodyLeft) -> Resumed {
    match resumed {
        LaneBodyLeft::Terminated => Resumed::Exit(exit(ip)),
        LaneBodyLeft::Resume(_, resume, _) if body_calls::left_lane(resume) => {
            Resumed::Exit(resume)
        }
        LaneBodyLeft::Resume(registers, resume, carried) => Resumed::At(registers, resume, carried),
        LaneBodyLeft::Raised(record) => Resumed::Exit(raised_exit_in_lane(cx, record)),
        LaneBodyLeft::Completed(record, value) => returned_in_lane(cx, record, value),
    }
}

/// `lane_return_value!` as the resumption it continues at.
#[inline(always)]
pub(super) fn returned_in_lane(cx: *mut LaneContext, record: Ip, value: Value) -> Resumed {
    complete_plain_activation_in_lane::<NOT_LEAF>(cx, value)
        .unwrap_or_else(|| return_value_general_in_lane(cx, record, value))
}

/// The tier prologue's run of the compiled body `own` keeps for a body that reads only its
/// parameters (`LaneView::tier_direct`): the `Return` to continue at, its register and the result.
#[inline(always)]
pub(super) fn tier_direct_in_lane(
    vm: &mut Vm,
    own: &LaneView,
    parameters: &[Value],
) -> Option<(usize, quench_runtime::bytecode::Register, Value)> {
    let direct = own.tier_direct.take()?;
    let entered = vm.run_direct_tier_entry(&direct, parameters);
    if !direct.retired() {
        own.tier_direct.set(Some(direct));
    }
    entered
}

/// The tier prologue's entry where no direct run completes the activation (`Vm::js_tier_activation_entry`).
/// A completed entry keeps the direct run the compiled body admits; once the tier declines the
/// function, its activations start at the first record again (`LaneView::release_from_tier`).
/// A lane body runs on the activation itself, so it takes the function from the frame-entering
/// tier; a program with a loaded AOT image entered its body already (`tier_prologue_resumed`).
#[cold]
#[inline(never)]
pub(super) fn tier_enter_in_lane(
    cx: *mut LaneContext,
    function: u32,
    own: Option<&LaneView>,
    parameters: &[Value],
) -> Option<(usize, quench_runtime::bytecode::Register, Value)> {
    let vm = unsafe { vm(cx) };
    if vm.programs.js_jit_lane_methods_enabled()
        && let Some(own) = own
    {
        if !specialize_in_lane(cx, own, function, false, parameters, None) {
            own.release_from_tier();
        }
        return None;
    }
    js_tier_enter_in_lane(cx, own, function, parameters)
}

/// The JS tier's entry of `function` for a frame-entering activation (`js_tier_activation_entry`), its direct run kept
/// on the view, else the function released from the tier. A function only lane bodies claimed (`claim_for_tier`) has
/// no JS-tier entry to try.
fn js_tier_enter_in_lane(
    cx: *mut LaneContext,
    own: Option<&LaneView>,
    function: u32,
    parameters: &[Value],
) -> Option<(usize, quench_runtime::bytecode::Register, Value)> {
    let vm = unsafe { vm(cx) };
    // SAFETY: the activation just set the context to its own function's.
    let (code, program) = unsafe { (&*(*cx).code, (*cx).program) };
    let may_claim = vm.js_tier_may_claim(code, program, function);
    if may_claim
        && let Some(entered) = vm.js_tier_activation_entry(code, program, function, parameters)
    {
        if let Some(own) = own
            && let Some(direct) = vm.direct_tier_entry(code, program, function)
        {
            own.tier_direct.set(Some(direct));
        }
        return Some(entered);
    }
    if let Some(own) = own
        && !may_claim
    {
        own.release_from_tier();
    }
    None
}
