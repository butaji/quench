//! dispatch_fast: script call rows.
#![allow(unused_imports)]
use crate::dispatch_fast::lane_stack_storage::LaneStackOps1 as _;
use super::*;
use crate::ext_traits::*;
use crate::dispatch_fast::proof::Why;
use crate::dispatch_fast::rewrite;

/// The argument copies the cross-plain handlers assume (`FIXED_ARGUMENT_COPIES`).
const COPY_COUNT_ASSERTED: u16 = 4;
/// The two- and three-argument cross-plain call rows (`cross_plain_handler`).
const CROSS_PLAIN_ARGC_2: u16 = 2;
const CROSS_PLAIN_ARGC_3: u16 = 3;

/// Whether the lane run calls script functions: the lane's admission holds the fact
/// (`Admission::NO_SCRIPT_HOST` is clear), the one representation of it.
///
/// # Safety
/// `cx` is the running lane's context.
#[inline(always)]
pub(super) unsafe fn hosts_script_calls_in_lane(cx: *mut LaneContext) -> bool {
    unsafe { vm(cx).lane_stack.hosts_script_calls_allowed() }
}

/// Sets whether the lane run calls script functions, which only the lane's admission holds
/// (`LaneStack::set_script_host_condition`).
///
/// # Safety
/// `cx` is the running lane's context.
#[inline(always)]
pub(super) unsafe fn set_hosts_script_calls_in_lane(cx: *mut LaneContext, allowed: bool) {
    unsafe {
        (*cx).returns_script_frame = allowed && !(*cx).inline_calls;
        vm(cx)
            .lane_stack
            .set_script_host_condition(Admission::script_host_condition(allowed));
    }
}

/// The form a resolved call enters its target by (`enter_resolved`): the values it passes, the receiver it
/// binds, and the one test that refuses it before anything is written.
pub(super) trait CallForm: Copy {
    /// Whether the form takes the target's plain activation (`LanePlainEntry`) where its body entry declines;
    /// a form that does not leaves that step to its caller.
    const PLAIN: bool;
    /// The values the call passes, as the pointer to them and their count.
    fn values(self, r: Registers, i: &LaneInstruction) -> (*const Value, u16);
    /// The receiver the call binds for `target`, `None` where its binding reads the heap.
    fn this(self, vm: &Vm, target: &ScriptCallTarget, r: Registers, i: &LaneInstruction) -> Option<Value>;
    /// Whether the form may enter `target` with `argc` values at all.
    fn admits(self, cx: *mut LaneContext, r: Registers, i: &LaneInstruction, target: &ScriptCallTarget, argc: u16) -> bool;
}

/// The script call row's form (`ARGC` as `call_argument_count`): its values are the record's window of `r`, and its
/// receiver the `c` register bound as `direct_call_this_in_lane` binds it.
#[derive(Clone, Copy)]
pub(super) struct DirectForm<const ARGC: u16>;

impl<const ARGC: u16> CallForm for DirectForm<ARGC> {
    const PLAIN: bool = true;

    #[inline(always)]
    fn values(self, r: Registers, i: &LaneInstruction) -> (*const Value, u16) {
        // SAFETY: the record's window of `r` holds its values.
        let passed = unsafe {
            r.0.add(ImmediateLayout::call_window_base(i.imm()).index())
                .cast_const()
        };
        (passed, call_argument_count::<ARGC>(i))
    }

    #[inline(always)]
    fn this(self, vm: &Vm, target: &ScriptCallTarget, r: Registers, i: &LaneInstruction) -> Option<Value> {
        direct_call_this_in_lane(vm, target, r.get(Register::from_raw(i.c)))
    }

    #[inline(always)]
    fn admits(self, cx: *mut LaneContext, _r: Registers, _i: &LaneInstruction, target: &ScriptCallTarget, argc: u16) -> bool {
        argc <= FIXED_ARGUMENT_COPIES && activation_room_in_lane(unsafe { vm(cx) }, target)
    }
}

/// The forwarded call's form (`forwarded_calls`): its values are `args`, and its receiver `this` is the one its caller
/// bound. It takes no plain activation: where its body entry declines, its caller activates the target.
#[derive(Clone, Copy)]
pub(super) struct ForwardedForm<'a> {
    pub(super) args: &'a [Value],
    pub(super) this: Value,
}

impl CallForm for ForwardedForm<'_> {
    const PLAIN: bool = false;

    #[inline(always)]
    fn values(self, _r: Registers, _i: &LaneInstruction) -> (*const Value, u16) {
        (self.args.as_ptr(), u16::try_from(self.args.len()).unwrap_or(u16::MAX))
    }

    #[inline(always)]
    fn this(self, _vm: &Vm, _target: &ScriptCallTarget, _r: Registers, _i: &LaneInstruction) -> Option<Value> {
        Some(self.this)
    }

    #[inline(always)]
    fn admits(self, cx: *mut LaneContext, _r: Registers, i: &LaneInstruction, target: &ScriptCallTarget, _argc: u16) -> bool {
        self.args.len() <= usize::from(target.params)
            && target.entry == CallEntry::Activates
            && !crosses_in_lane::<true>(cx, target)
            && !i.returns_from_frame()
            && activation_room_in_lane(unsafe { vm(cx) }, target)
    }
}

/// Enters the resolved `target` of the call record `i` at `ip` by `form`: the body of its entry cell where that holds
/// one for a call that keeps its result (`enter_body_of_target`), else, where the form takes it, the plain activation
/// (`LanePlainEntry`). `None` before anything is written, where the call takes the form's fallback: the full
/// form for a refused receiver or window, its caller's activation for a form without a plain step.
#[inline]
pub(super) fn enter_resolved<FORM: CallForm>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    target: &ScriptCallTarget,
    form: FORM,
) -> Option<Resumed> {
    let vm = unsafe { vm(cx) };
    let (passed, argc) = form.values(r, i);
    let this = form.this(vm, target, r, i)?;
    if !form.admits(cx, r, i, target, argc) {
        return None;
    }
    if i.returns_from_frame() && !returning_call_admitted(cx) {
        return Some(Resumed::Exit(exit(cx, LaneExit::At((ip) as usize))));
    }
    if let Some(resumed) = enter_body_of_target(cx, r, ip, i, target, (passed, argc, this)) {
        count_lane_entry(vm, target);
        return Some(resumed);
    }
    if !FORM::PLAIN {
        return None;
    }
    let entry = LanePlainEntry::<false, false>::new(cx, (r, ip), target, passed, (this, false));
    let (registers, base) = entry.enter(argc.min(target.params));
    count_lane_entry(vm, target);
    Some(Resumed::At(registers, base, Carried::script(cx)))
}

/// Counts the entry the lane makes of `target`'s function, once it has entered (`ProgramStore::count_lane_entry`).
#[inline(always)]
fn count_lane_entry(vm: &Vm, target: &ScriptCallTarget) {
    vm.programs
        .count_lane_entry(target.admission.program(), target.function);
}

/// The body of `target`'s entry cell, which runs for a call that keeps its result, with the values and receiver
/// `(passed, argc, this)` the call binds (`enter_cell_body_in_lane`). A declined body may have made the plain
/// activations records (entering emitted code spills them), so the push's bound is refreshed.
#[inline]
fn enter_body_of_target(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    target: &ScriptCallTarget,
    (passed, argc, this): (*const Value, u16, Value),
) -> Option<Resumed> {
    if i.returns_from_frame() {
        return None;
    }
    // SAFETY: the target's view outlives the lane run.
    let method = unsafe { (*target.view).entered_cell_body() }?;
    let resumed = enter_cell_body_in_lane(cx, r, ip, target, method, passed, argc, this);
    if resumed.is_none() {
        let vm = unsafe { vm(cx) };
        if vm.lane_stack.plain.depth.get() == 0 {
            vm.lane_stack
                .refresh_plain_bound(vm.lane_stack.values.top().addr());
        }
    }
    resumed
}

/// Refuses the direct calls of a lane body or region about to run in `registers` where the running leaf owns them: a
/// leaf's activation is pending (`script_call_leaf_prove_miss`, `enter_cell_body_in_lane`), and a direct row's push would put
/// the callee's frame (and, at a leaf's unmoved top, its window over the leaf's registers) below the activation the
/// leaf makes on a leave, which then resumes the wrong frame. Zeroing the plain depth limit makes every direct row
/// refuse to its helper row, which makes the leaf's activation first (`in_innermost_frame`). Called after the run's
/// stack words are bound, which set the limit.
#[unsafe(export_name = "quench_lane_refuse_direct_calls_in_leaf")]
pub(crate) fn refuse_direct_calls_in_leaf(lane_context: *mut (), registers: *mut Value) {
    let cx = lane_context.cast::<LaneContext>();
    // SAFETY: a lane body's context is the running lane's, which nothing else accesses.
    if cx.is_null()
        || unsafe { (*cx).leaf.call }.is_null()
        || unsafe { (*cx).registers.0 } != registers
    {
        return;
    }
    // The body runs in the leaf only where no activation owns `registers` yet: a body's call made from inside the
    // leaf pushed the callee's activation on its own window, which the context names while the leaf stays set.
    let stack = &unsafe { vm(cx) }.lane_stack;
    if stack
        .top_frame()
        .is_some_and(|frame| frame.window == registers.addr())
    {
        return;
    }
    stack.frames_changed();
}
const _: [fn(*mut (), *mut Value); 2] = [refuse_direct_calls_in_leaf, crate::compiled::lane_interface::refuse_direct_calls_in_leaf];

/// Make the running leaf (`LaneContext::leaf`) the activation its call would have pushed
/// (`enter_window_in_lane`), before anything observes activations: their materialization
/// (`Vm::materialize_lane_exit`) at the lane's exit, a getter's activation. Its registers, records and PC stay where
/// they are, so a handler may make it anywhere in its record.
#[cold]
#[inline(never)]
pub(super) fn materialize_leaf_in_lane(cx: *mut LaneContext) {
    // SAFETY: the running lane's context.
    let leaf = unsafe { std::mem::replace(&mut (*cx).leaf, NO_LEAF_CALL) };
    let vm = unsafe { vm(cx) };
    // SAFETY: the leaf's target stays in its cache while it runs, and its call record
    // belongs to the caller's live view.
    let (target, call) = unsafe { (&*leaf.target, &*leaf.call) };
    let form = leaf.form;
    let stack: &mut LaneStack = &mut vm.lane_stack;
    // SAFETY: the leaf's window starts at the stack's length, within its capacity
    // (`script_call_leaf_prove_miss`).
    let window = unsafe { (*cx).registers.0 };
    unsafe {
        stack
            .values
            .set_top(window.add(usize::from(target.registers) + lane_values::CONTEXT))
    };
    push_leaf_activation(cx, stack, &leaf, target, window);
    let this = bind_leaf_receiver(vm, target, call, form, leaf.caller_registers);
    // The context words the form left to its caller, by the staged row on machine words.
    quench_runtime::staged::call_leaf::materialize_leaf_context(
        &mut read_stage(cx),
        window.expose_provenance() as u64,
        form,
        this,
        target.env.to_bits(),
        target.capture.expose_provenance() as u64,
    );
}

/// Pushes the activation the leaf's call makes over `window` (`LaneStack::push_activation`): its target's function
/// and callee, the leaf's call record, argument count and caller, and the completion its caller program implies.
fn push_leaf_activation(
    cx: *mut LaneContext,
    stack: &mut LaneStack,
    leaf: &LeafCall,
    target: &ScriptCallTarget,
    window: *mut Value,
) {
    let activation = Activation::of_parts(
        target.function,
        leaf.call,
        leaf.caller_base,
        leaf.caller_registers,
        leaf.caller_program.unwrap_or(unsafe { (*cx).program }),
        ActivationKind::Script(ScriptActivation {
            callee: target.callee,
            argc: leaf.argc,
            completion: if leaf.caller_program.is_some() {
                Completion::Cross
            } else {
                Completion::Plain
            },
            forwards: false,
            kept: 0,
            environment: false,
            record: std::ptr::null_mut(),
        }),
    );
    // SAFETY: the call proved room for the activation (`activation_room_in_lane`).
    unsafe { stack.push_activation(activation, window) };
}

/// The receiver the leaf's call binds directly where its form binds none yet (`direct_call_this_in_lane`), noted for
/// the lane's `this` rows. `None` where the form binds it.
fn bind_leaf_receiver(
    vm: &mut Vm,
    target: &ScriptCallTarget,
    call: &LaneInstruction,
    form: LeafForm,
    caller_registers: Registers,
) -> Option<u64> {
    // The receiver the call proved it binds directly (`script_call_leaf_prove_miss`), from the
    // caller's registers, which the leaf does not write, for a form that binds none yet.
    let this = (!leaf_binds_this(form)).then(|| {
        direct_call_this_in_lane(vm, target, caller_registers.get(Register::from_raw(call.c)))
            .expect("the leaf's call proved its receiver's binding")
            .to_bits()
    })?;
    note_lane_this(vm, Value::from_bits(this), || unsafe {
        (*target.view).this_rows
    });
    Some(this)
}

/// The argument count of the call record `i`: `ARGC`, unless that is `ANY_ARGC`.
#[inline(always)]
pub(super) fn call_argument_count<const ARGC: u16>(i: &LaneInstruction) -> u16 {
    if ARGC == ANY_ARGC {
        ImmediateLayout::argument_count(i.imm())
    } else {
        ARGC
    }
}

/// The protocol row of a `Call` record that runs the miss body `MISS` (`protocol_misses`).
pub(super) const fn call_row<const MISS: u16>() -> LaneRow {
    protocol_handler::<{ quench_runtime::bytecode::index::CALL as u16 }, ACC_NONE, MISS>()
}

/// The protocol row of a `Call` record whose argument count is `argc` (`ANY_ARGC` past four), `PLAIN`
/// where its receiver is `undefined` and `RETURNS` where it returns its callee's completion
/// (`protocol_misses::script_call`).
pub(super) const fn script_call_row(argc: u16, plain: bool, returns: bool) -> LaneRow {
    use protocol_misses::script_call as code;
    macro_rules! by_argc {
        ($parameters:expr) => {
            match argc {
                0 => call_row::<{ protocol_family::SCRIPT_CALL | $parameters | code::ARGC_0 as u16 }>(),
                1 => call_row::<{ protocol_family::SCRIPT_CALL | $parameters | code::ARGC_1 as u16 }>(),
                2 => call_row::<{ protocol_family::SCRIPT_CALL | $parameters | code::ARGC_2 as u16 }>(),
                3 => call_row::<{ protocol_family::SCRIPT_CALL | $parameters | code::ARGC_3 as u16 }>(),
                4 => call_row::<{ protocol_family::SCRIPT_CALL | $parameters | code::ARGC_4 as u16 }>(),
                _ => call_row::<{ protocol_family::SCRIPT_CALL | $parameters | code::ARGC_ANY as u16 }>(),
            }
        };
    }
    match (plain, returns) {
        (false, false) => by_argc!(0),
        (true, false) => by_argc!(code::PLAIN as u16),
        (false, true) => by_argc!(code::RETURNS as u16),
        (true, true) => by_argc!((code::PLAIN | code::RETURNS) as u16),
    }
}

/// The general protocol row of a call record whose immediate is `imm`: that of its argument count, not
/// `PLAIN` nor `RETURNS`, which the record's requickened form takes (`specialize_script_calls`).
pub(super) fn script_call_handler(imm: u32) -> LaneRow {
    script_call_row(ImmediateLayout::argument_count(imm), false, false)
}

/// Gives each call record the protocol row of its argument count, of a receiver that is the function's
/// `undefined` register (`undefined`), and, where `admits_returns` (`concrete_admits_returning_call` for
/// the host and the function), of a returning record (`RETURN_REGISTER`), whose completion the row admits.
pub(super) fn specialize_script_calls(
    records: &mut [RecordDraft],
    undefined: Option<quench_runtime::bytecode::Register>,
    admits_returns: bool,
) {
    let general = script_call_row(ANY_ARGC, false, false).kind();
    for record in records.iter_mut().filter(|record| record.kind() == general) {
        let plain = undefined.is_some_and(|register| register == quench_runtime::bytecode::Register::from_raw(record.c));
        let returns = admits_returns && record.returns_from_frame();
        let argc = ImmediateLayout::argument_count(record.imm());
        const _: () = assert!(FIXED_ARGUMENT_COPIES == COPY_COUNT_ASSERTED);
        rewrite::draft(record, script_call_row(argc, plain, returns), Why::INSTALL.rule());
    }
}

/// The `this` a plain call of `target` binds for `receiver`: an arrow's lexical one
/// (`ScriptCallTarget::lexical_this`), else `call_this_value`'s without its boxing of
/// primitives, which allocates, so `None` for a sloppy callee's primitive.
#[inline(always)]
pub(super) fn call_this_in_lane(
    vm: &Vm,
    target: &ScriptCallTarget,
    receiver: Value,
) -> Option<Value> {
    match direct_call_this_in_lane(vm, target, receiver) {
        Some(this) => Some(this),
        None => vm.is_object_like(receiver).then_some(receiver),
    }
}

/// `call_this_in_lane` where the receiver's own bits decide it: a strict callee, an object in
/// the direct record table, or `null`/`undefined`. `None` for any other receiver, whose
/// object test reads the heap.
#[inline(always)]
pub(super) fn direct_call_this_in_lane(
    vm: &Vm,
    target: &ScriptCallTarget,
    receiver: Value,
) -> Option<Value> {
    match target.this_binding {
        ThisBinding::Lexical => Some(target.lexical_this),
        binding => receiver_this_in_lane(vm, binding, receiver),
    }
}

/// `direct_call_this_in_lane` of a binding other than an arrow's own `this`, which the
/// receiver alone decides; `None` for `ThisBinding::Lexical`.
#[inline(always)]
pub(super) fn receiver_this_in_lane(
    vm: &Vm,
    binding: ThisBinding,
    receiver: Value,
) -> Option<Value> {
    // Compares, not a table: a sloppy method's object receiver, the common call, takes the
    // first two.
    if binding != ThisBinding::Sloppy {
        // An arrow whose environment binds no `this` takes its caller's receiver.
        return (binding != ThisBinding::Lexical).then_some(receiver);
    }
    // The staged binding (`protocol::bind_this`): an object receiver binds itself, `undefined`
    // and `null` bind the global object, and any other receiver is the host's to box.
    quench_runtime::staged::protocol::concrete_bind_this(
        receiver.to_bits(),
        vm.realm.globals.to_bits(),
    )
    .map(Value::from_bits)
}

/// Whether `target`, a settling target of the running program (`CallEntry::Settles`), may
/// suspend: its first `await` leaves its caller the promise, which only a caller that keeps
/// the call's result can take (`Vm::try_settling_call`).
#[inline(never)]
pub(super) fn settling_body_suspends(cx: *mut LaneContext, target: &ScriptCallTarget) -> bool {
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    code.function_get(target.function as usize)
        .is_none_or(|body| body.suspends())
}

/// The `script_call_cross_plain_miss` instantiation of a window of `argc` values, at most
/// `FIXED_ARGUMENT_COPIES`.
pub(super) fn cross_plain_handler(argc: u16) -> LaneRow {
    const _: () = assert!(FIXED_ARGUMENT_COPIES == COPY_COUNT_ASSERTED);
    match argc {
        0 => call_row::<
            { protocol_family::SCRIPT_CALL | protocol_misses::script_call::CROSS_PLAIN_0 as u16 },
        >(),
        1 => call_row::<
            { protocol_family::SCRIPT_CALL | protocol_misses::script_call::CROSS_PLAIN_1 as u16 },
        >(),
        CROSS_PLAIN_ARGC_2 => call_row::<
            { protocol_family::SCRIPT_CALL | protocol_misses::script_call::CROSS_PLAIN_2 as u16 },
        >(),
        CROSS_PLAIN_ARGC_3 => call_row::<
            { protocol_family::SCRIPT_CALL | protocol_misses::script_call::CROSS_PLAIN_3 as u16 },
        >(),
        _ => call_row::<
            { protocol_family::SCRIPT_CALL | protocol_misses::script_call::CROSS_PLAIN_4 as u16 },
        >(),
    }
}

/// The resolution of the by-name load of `atom` in the function `cx` runs. A native an internal
/// name stands for is recorded for its reads (`Vm::intrinsic_natives`). An internal name is no
/// binding source text can declare, except the internal globals the realm installs on its global
/// object, which a static lookup reads as any other.
pub(super) fn name_resolution(cx: *mut LaneContext, atom: Atom) -> NameResolution {
    // SAFETY: the context's program outlives the lane run.
    let vm = unsafe { vm(cx) };
    let internal = vm.atom_class(atom).contains(AtomClass::INTERNAL);
    if internal && record_intrinsic_native(cx, atom) {
        return NameResolution::Native;
    }
    // The running function decides the name's scope: a running leaf's is its materialized
    // activation's.
    materialize_running_leaf_in_lane(cx);
    let global = names_are_global_in_lane(cx, atom, internal);
    match (global, vm.atom_name(atom)) {
        (true, UNDEFINED_GLOBAL) => NameResolution::Undefined,
        (true, _) => NameResolution::Global,
        (false, name) if quench_runtime::bytecode::is_intrinsic_name(name) => {
            NameResolution::Intrinsic
        }
        (false, _) => NameResolution::General,
    }
}

/// Records the native that the internal name `atom` stands for for its reads (`Vm::intrinsic_natives`),
/// `false` where it stands for none.
fn record_intrinsic_native(cx: *mut LaneContext, atom: Atom) -> bool {
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let vm = unsafe { vm(cx) };
    let Some(native) = quench_runtime::bytecode::intrinsic_name_native(&code.atoms[atom.index()])
    else {
        return false;
    };
    let slot = atom.index();
    if vm.native.intrinsics.len() <= slot {
        vm.native.intrinsics.resize(slot + 1, None);
    }
    vm.native.intrinsics[slot] = Some(native);
    true
}

/// Whether the by-name load of `atom` resolves on the global object: the running function resolves its
/// names statically in a program whose names are global, and an internal name only where the realm or
/// the host installs it.
fn names_are_global_in_lane(cx: *mut LaneContext, atom: Atom, internal: bool) -> bool {
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let vm = unsafe { vm(cx) };
    let function = running_function_in_lane(cx);
    code.function_get(function as usize)
        .is_some_and(|function| function.names_resolve_statically(code))
        && vm.programs.names_are_global(unsafe { (*cx).program })
        && (!internal
            || quench_runtime::bytecode::INTERNAL_GLOBAL_BINDINGS.contains(&vm.atom_name(atom))
            || quench_runtime::bytecode::is_host_global_binding(vm.atom_name(atom)))
}

/// The function the lane runs: its innermost activation's, or else its frame's.
#[inline(always)]
pub(crate) fn running_function_in_lane(cx: *mut LaneContext) -> u32 {
    let vm = unsafe { vm(cx) };
    vm.lane_stack
        .innermost_function()
        .unwrap_or_else(|| vm.frames[unsafe { (*cx).frame() }].function)
}

/// The body of the function the lane runs, in the run's program.
// AUDIT(TOD-2538 #71a) open work order (do it, then delete this comment; never delete it unfixed): the handlers share this one derivation; carrying the body in LaneContext waits on one frame meaning (C4), so every native frame push and pop, the b-jit stencils' included, keeps it.
#[unsafe(export_name = "quench_lane_running_body_in_lane")]
pub(crate) fn running_body_in_lane<'a>(
    cx: *mut LaneContext,
) -> &'a quench_runtime::bytecode::Function {
    // SAFETY: the context's program outlives the lane run.
    unsafe { &*(*cx).code }.function(running_function_in_lane(cx) as usize)
}
const _: [fn(*mut LaneContext) -> &'static quench_runtime::bytecode::Function; 2] = [running_body_in_lane, crate::compiled::lane_interface::running_body_in_lane];
