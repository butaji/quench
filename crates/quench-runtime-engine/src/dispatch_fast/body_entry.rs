//! dispatch_fast: body entry.
#![allow(unused_imports)]
use super::*;
use quench_runtime::staged::Concrete;
use quench_runtime::staged::body_entry as entry_row;
use quench_runtime::staged::call_leaf::{CONTEXT_LEAF, LeafContext, LeafEntry};
use quench_runtime::staged::body_entry::BodyEntry;
use quench_runtime::staged::call::{EntryRoom, room_fits};

/// Whether the lane stack takes `target`'s activation: its window's values and one activation
/// past the count (capacity, the guest-call budget and a due collection, `LaneStack::activation_limit`).
#[inline(always)]
pub(super) fn activation_room_in_lane(vm: &Vm, target: &ScriptCallTarget) -> bool {
    room_fits(
        &mut Concrete::new(std::ptr::null()),
        stack_room(vm, u64::from(target.room), 1, 0),
    )
}

/// The lane stack's room as the words `room_fits` reads: the values past its top and the activations
/// admitted past its count and `pending` activations, against the demand `need_values` and `need_activations`.
#[inline(always)]
fn stack_room(vm: &Vm, need_values: u64, need_activations: u64, pending: usize) -> EntryRoom<u64> {
    EntryRoom {
        values: vm.lane_stack.values.room() as u64,
        activations: vm
            .lane_stack
            .activation_limit
            .get()
            .saturating_sub(vm.lane_stack.activation_count() + pending) as u64,
        need_values,
        need_activations,
    }
}

/// Whether `target` takes `argc` arguments and the lane stack holds it: `staged::call::admit_room` run on words.
#[inline(always)]
pub(super) fn admits_window_in_lane(vm: &Vm, target: &ScriptCallTarget, argc: u16) -> bool {
    quench_runtime::staged::call::concrete_fits(u64::from(target.params), u64::from(argc))
        && activation_room_in_lane(vm, target)
}

/// The values a leaf call of `target` passed `argc` copies into its window, where the stack holds
/// it: all of them where its parameters take them, else its parameters' worth where the values
/// past them are unobservable. A leaf reads no `arguments` (`call_body_forms::keeps_frame_state`),
/// so only a sloppy function's legacy `f.arguments` reflects them, as `() => {}` called with a
/// logger's arguments shows.
#[inline(always)]
pub(super) fn leaf_window_argc(vm: &Vm, target: &ScriptCallTarget, argc: u16) -> Option<u16> {
    let copied =
        if quench_runtime::staged::call::concrete_fits(u64::from(target.params), u64::from(argc)) {
            argc
        } else if target.this_binding != ThisBinding::Sloppy {
            target.params
        } else {
            return None;
        };
    activation_room_in_lane(vm, target).then_some(copied)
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
    let own = unsafe { own_view_in_lane(cx, function) };
    // A body warming between attempts has nothing to enter: the entry is counted and its first record runs.
    if let Some(own) = own
        && vm.programs.js_jit_lane_methods_enabled()
        && own.counted_between_attempts(false, vm.specializations())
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
        && vm.holds_ahead_image(unsafe { (*cx).program }, unsafe { &*(*cx).code })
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
pub(super) const fn tier_prologue_row() -> LaneRow {
    lane_row!(
        protocol_row;
        quench_runtime::bytecode::TIER_PROLOGUE as u16,
        ACC_NONE,
        protocol_family::ENTRY | protocol_misses::entry::TIER_PROLOGUE as u16
    )
}

/// The protocol row of a specialized body's prologue record (`BodyEntry`): the staged prologue row
/// (`PrologueFrame::body_entry`); a record it leaves takes the general step.
pub(super) const fn body_entry_row() -> LaneRow {
    lane_row!(
        protocol_row;
        quench_runtime::bytecode::BODY_ENTRY as u16,
        ACC_NONE,
        protocol_family::ENTRY | protocol_misses::entry::BODY_ENTRY as u16
    )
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
    // Noted once the leave is resolved: the place it names is the body's feedback.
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

/// The room `room` names past `pending` activations, as the lane stack's words (`room_admits_in_lane`).
#[inline(always)]
pub(super) fn lane_room_in_lane(
    cx: *mut LaneContext,
    room: LaneRecoverySpace,
    pending: usize,
) -> EntryRoom<u64> {
    stack_room(
        unsafe { vm(cx) },
        room.values as u64,
        room.activations as u64,
        pending,
    )
}

/// The words of the entry of `target`'s published body `method` over the lane stack's top, passed the
/// `argc` values at `passed` and called from `ip` in the caller's registers `r` with receiver `this`.
#[inline(always)]
fn body_entry_words(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    method: &crate::compiled::LaneMethod,
    passed: *const Value,
    argc: u16,
    this: Value,
) -> BodyEntry<u64, bool> {
    // SAFETY: the program store keeps a derived view alive with its program.
    let own = unsafe { &*target.view };
    let room = lane_room_in_lane(cx, method.recovery_space(), CALLEE_ACTIVATION_PENDING);
    BodyEntry {
        room,
        top: unsafe { vm(cx) }.lane_stack.values.top().expose_provenance() as u64,
        registers: target.registers,
        arguments: passed.expose_provenance() as u64,
        argc,
        leaf: unsafe { std::ptr::addr_of_mut!((*cx).leaf) }.expose_provenance() as u64,
        entry: LeafEntry {
            call: ip.expose_provenance() as u64,
            caller_registers: r.0.expose_provenance() as u64,
            caller_base: unsafe { (*cx).base }.expose_provenance() as u64,
            target: std::ptr::from_ref(target).expose_provenance() as u64,
            argc: u64::from(argc),
            form: CONTEXT_LEAF,
        },
        context: LeafContext {
            this: this.to_bits(),
            env: target.env.to_bits(),
            capture: target.capture.expose_provenance() as u64,
        },
        lexical: !own.binds_this(),
    }
}

/// Enters `target`'s published body `method` on the lane stack's top (`enter_cell_body_in_lane`) by the
/// staged row `body_entry` on the lane's words: the window's registers and arguments, the leaf call's
/// words, and the stack's top past the window. Returns the window and the receiver's bits, as the row
/// computes them; `None`, changing nothing, where the stack's room does not admit the body.
#[inline(always)]
pub(super) fn enter_body_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    method: &crate::compiled::LaneMethod,
    passed: *const Value,
    argc: u16,
    this: Value,
) -> Option<(Registers, u64)> {
    let words = body_entry_words(cx, r, ip, target, method, passed, argc, this);
    let window = Registers(unsafe { vm(cx) }.lane_stack.values.top());
    let entered = entry_row::body_entry(&mut Concrete::new(std::ptr::null()), words, ())?;
    // SAFETY: the row's top is the window's registers and context past the stack's top, which the
    // admitted room covers (`EntryRoom`).
    unsafe {
        vm(cx)
            .lane_stack
            .values
            .set_top(std::ptr::with_exposed_provenance_mut(entered.top as usize));
    }
    Some((window, entered.receiver))
}

/// The receiver a body entered with the row's `receiver` bits runs with: the row's `body_this`, except
/// that a marked receiver a body binding `this` reads from the frame (`this_in_lane`), as
/// `entry_receiver_in_lane` reads it. Requires the context to run in the window (`cx.registers`).
#[inline(always)]
pub(super) fn entered_receiver_in_lane(cx: *mut LaneContext, binds_this: bool, receiver: u64) -> Value {
    let receiver = Value::from_bits(receiver);
    if binds_this && receiver.is_deleted() {
        // SAFETY: the running context's registers are the entered window.
        unsafe { this_in_lane(cx, (*cx).registers) }.unwrap_or(Value::DELETED)
    } else {
        receiver
    }
}
