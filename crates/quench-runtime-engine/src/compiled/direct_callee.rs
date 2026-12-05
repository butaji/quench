//! The callees a lane body calls by their entries, and the native frames of those calls.

use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;

use crate::dispatch_fast::{
    LaneView, ScriptCallTarget, SkippedForwarder, body_tier_in_lane, capture_reads, capture_stores,
    construct_plan::holding_construct_plan, site_targets_in_lane, this_binding::ThisBinding,
};
use quench_runtime::bytecode::ImmediateLayout;
pub(crate) use quench_runtime::vm::engine_types::DirectCallee;

mod rebind;
pub(crate) use rebind::{rebind_closure, rebind_region_call};

#[quench_macros::ext(DirectCalleeOps1)]
impl DirectCallee {
    /// The type summary of the callee's published body (`region_facts::TypeSummary`): its entry
    /// parameter types, which the call's arguments must hold for its proven entry, and its result,
    /// which types the call's result. `None` where the callee has no published body or its body has none.
    pub(crate) fn summary(&self) -> Option<region_facts::TypeSummary> {
        self.method.as_ref()?.lease()?.summary().cloned()
    }

    /// The callee's dense capture slots, in the one word a body's entry takes them in.
    pub(crate) fn capture_word(&self) -> u64 {
        super::entry_cell::capture_word(self.capture_values, self.capture_len, self.capture_stores)
    }
}

/// The environment and captures of the closure the native header at `window` entered (`CONTEXT_CALLEE`): its
/// descriptor's, or those of the closure its site rebound to (`DirectCallee::bound`), another of the same function.
pub(crate) fn header_closure(
    vm: &mut Vm,
    code: &ResidualProgram,
    callee: &DirectCallee,
    window: *mut Value,
) -> (Value, *const usize) {
    // SAFETY: the header's words lie below its window.
    let entered = unsafe { *window.sub(quench_runtime::staged::frame::CONTEXT_CALLEE) };
    // A site that reads its bound words may have entered a closure at its own closure's reused locator: resolve it.
    if entered == callee.callee && !callee.bound.read.get() {
        return (callee.target.env, callee.target.capture);
    }
    let target = vm
        .resolve_script_call_target(code, entered)
        .expect("a rebound closure resolves to its function's target");
    (target.env, target.capture)
}

/// The environment a running native frame's captures resolve in: its descriptor's, or where it entered another closure
/// (a linked header of a rebound site), its window's, which the link wrote (`header_closure`).
pub(crate) fn frame_env(frame: quench_runtime::vm::engine_types::ActivationView) -> Value {
    // SAFETY: a frame names the caller-owned callee, whose descriptor outlives the run; a header's window is linked.
    let callee = unsafe { &*frame.callee };
    match frame.kind {
        quench_runtime::vm::engine_types::ActivationKind::Script(script)
            if script.callee != callee.callee || callee.bound.read.get() =>
        unsafe { *(frame.window as *const Value).sub(quench_runtime::staged::frame::CONTEXT_ENV) },
        _ => callee.target.env,
    }
}

/// The callees a call site reached that a body may call by their entries, the latest first.
pub(crate) type DirectCandidates = smallvec::SmallVec<[DirectCallee; tier_policy::POLYMORPHISM]>;

/// Whether code that runs `inlined` as their callees' rows and calls `direct` by their entries
/// names a callee that `live` says died, or a callee body that retired: a collection that frees one
/// retires the code (`ProgramStore::retire_dead_native_calls`).
pub(crate) fn names_dead_callee(
    inlined: &[InlinedCall],
    direct: &[DirectCallee],
    live: impl Fn(Value) -> bool,
) -> bool {
    inlined
        .iter()
        .any(|call| call.target.identity().is_some_and(|callee| !live(callee)))
        || direct.iter().any(|callee| {
            !live(callee.callee)
                || callee
                    .method
                    .as_ref()
                    .is_some_and(|method| !method.is_published())
        })
}

/// The registers past the caller's `caller_registers` that `inlined` occupy: the scratch window a
/// leave inside one reads (`Vm::scratch_in_lane`), and the room the frames past the caller's registers
/// need.
pub(crate) fn window_width(inlined: &[InlinedCall], caller_registers: u16) -> usize {
    frames_window(
        inlined.iter().map(|frame| (frame.base, frame.registers)),
        caller_registers,
    )
}

/// `window_width` of frames given by their first register and their count, for a region whose
/// frames are not `InlinedCall`s (`Inlining::window`).
pub(crate) fn frames_window(
    frames: impl Iterator<Item = (quench_runtime::bytecode::Register, u16)>,
    caller_registers: u16,
) -> usize {
    frames
        .map(|(base, registers)| usize::from(base - caller_registers) + usize::from(registers))
        .max()
        .unwrap_or(0)
}

/// Per PC of `body`, the callees its call site reached where the callee's own lane body
/// specialized and the lane would activate it in place, with an ordinary `this`, from a
/// plain call of at most its parameters: what a lane body calls by its compiled entry
/// (`compiled::DirectCallee`), the latest first.
pub(crate) fn direct_callees_in_lane(
    vm: &Vm,
    view: &LaneView,
    function: u32,
    program: &quench_runtime::bytecode::ResidualProgram,
    body: &quench_runtime::bytecode::Function,
) -> Vec<crate::compiled::DirectCandidates> {
    let tail_calls = vm.host.proper_tail_calls() && body.strict;
    body.code
        .iter()
        .enumerate()
        .map(|(pc, packed)| {
            let instruction = body.widened(*packed);
            let direct = direct_row(instruction, tail_calls);
            pc_callees(vm, view, function, program, pc, instruction, direct)
        })
        .collect()
}

/// The callees the call at `pc` reached that its lane may call by their entries, the latest first.
fn pc_callees(
    vm: &Vm,
    view: &LaneView,
    function: u32,
    program: &quench_runtime::bytecode::ResidualProgram,
    pc: usize,
    instruction: WideInstruction,
    direct: bool,
) -> crate::compiled::DirectCandidates {
    let mut callees = crate::compiled::DirectCandidates::new();
    if quench_runtime::staged::construction_family(instruction.op()) {
        callees.extend(construct_callee_in_lane(
            vm,
            view,
            function,
            pc,
            ImmediateLayout::argument_count(instruction.imm()),
        ));
        return callees;
    }
    let Some(argc) = direct_argc(program, instruction) else {
        return callees;
    };
    callees.extend(
        body_tier_in_lane::site_targets(vm, view, pc)
            .filter(|_| direct)
            .filter_map(|target| direct_callee_in_lane(vm, view, function, pc, argc, target)),
    );
    one_function_latest(&mut callees);
    callees
}

/// A site that made a closure of one function per run calls the latest, and rebinds to the next (`BoundClosure`).
fn one_function_latest(callees: &mut crate::compiled::DirectCandidates) {
    if callees.len() == crate::compiled::tier_policy::POLYMORPHISM
        && callees
            .iter()
            .all(|callee| callee.target.function == callees[0].target.function)
    {
        callees.truncate(1);
    }
}

/// Whether the call row `instruction` is direct: a call that is not an eval, nor a tail call the lane leaves to its caller.
fn direct_row(instruction: WideInstruction, tail_calls: bool) -> bool {
    quench_runtime::staged::calls(instruction.op())
        && !instruction.direct_eval()
        && !instruction.parameter_eval()
        && !(tail_calls && instruction.returns_from_frame())
}

/// The arguments a call instruction passes its direct row: a method call's are its method site's count, which only the
/// site names (`None` where the program holds no such site).
pub(crate) fn direct_argc(
    program: &quench_runtime::bytecode::ResidualProgram,
    instruction: WideInstruction,
) -> Option<u16> {
    if instruction.op() as u16 == quench_runtime::staged::METHOD_CALL_ROW {
        quench_runtime::staged::DecodeContext::of(program)
            .method_site(instruction.method_site_index())
            .map(|site| site.argument_count)
    } else {
        Some(ImmediateLayout::argument_count(instruction.imm()))
    }
}

/// The `compiled::DirectCallee` of the construction at `pc` of `view` through a forwarding
/// constructor: the forwarded initializer the site last ran (`construct_keeping_activation_in_lane`)
/// as the callee, the constructor as the identity it guards and the activation it skips.
fn construct_callee_in_lane(
    vm: &Vm,
    view: &LaneView,
    function: u32,
    pc: usize,
    argc: u16,
) -> Option<crate::compiled::DirectCallee> {
    for site in site_targets_in_lane(vm, view, pc as u32) {
        let crate::compiled::CalleeBinding::Forwarded { through, callee } = site.callee else {
            continue;
        };
        // SAFETY: as `Vm::script_call_entry`; both targets are copied before anything resolves one.
        let (constructor, initializer) = unsafe {
            (
                *vm.script_call_entry(through)?,
                *vm.script_call_entry(callee)?,
            )
        };
        let forwarder = skipped_forwarder(vm, constructor, through)?;
        let mut direct = direct_callee_in_lane(vm, view, function, pc, argc, initializer)?;
        direct.callee = through;
        direct.bound = quench_runtime::vm::engine_types::BoundClosure::new(
            through.to_bits(),
            direct.capture_word(),
        );
        direct.forwarder = Some(forwarder);
        return Some(direct);
    }
    None
}

/// The forwarder a construction through `constructor` (entered at `through`) skips, where the constructor forwards, constructs
/// and its plan holds the forwarded initializer.
fn skipped_forwarder(
    vm: &Vm,
    constructor: ScriptCallTarget,
    through: Value,
) -> Option<SkippedForwarder> {
    let method = *vm
        .lane_stack
        .forwarded_methods
        .get(constructor.forwarded_method as usize)?;
    if !constructor.forwards()
        || !constructor.constructs()
        || holding_construct_plan(vm, through).is_none_or(|plan| plan.forwarded.is_none())
    {
        return None;
    }
    Some(SkippedForwarder {
        function: constructor.function,
        callee: through,
        env: constructor.env,
        method,
    })
}

/// The `compiled::DirectCallee` of `target`, the callee the call at `pc` of `view` passes
/// `argc` arguments, where the lane would activate it in place.
pub(crate) fn direct_callee_in_lane(
    vm: &Vm,
    view: &LaneView,
    function: u32,
    pc: usize,
    argc: u16,
    target: ScriptCallTarget,
) -> Option<crate::compiled::DirectCallee> {
    let (sloppy, lexical) = direct_this_binding(vm, target)?;
    if !lane_activates(vm, target, argc) {
        return None;
    }
    // SAFETY: a resolved target's view outlives its program.
    let view_of = unsafe { &*target.view };
    let (method, body) = view_of.pinned_callee(target.function == function);
    let (capture_values, capture_len, capture_stores) = capture_slots(target);
    Some(crate::compiled::DirectCallee {
        target,
        method,
        body,
        call: view.records().wrapping_add(pc).addr(),
        caller_base: view.records().addr(),
        cell: view_of.entry_cell(),
        callee: target.callee,
        registers: target.registers,
        sloppy,
        lexical,
        capture_values,
        capture_len,
        capture_stores,
        forwarder: None,
        bound: quench_runtime::vm::engine_types::BoundClosure::new(
            target.callee.to_bits(),
            crate::compiled::entry_cell::capture_word(capture_values, capture_len, capture_stores),
        ),
    })
}

/// The global a sloppy callee binds and whether an arrow takes its environment's `this`, as `target`'s direct row binds it.
fn direct_this_binding(vm: &Vm, target: ScriptCallTarget) -> Option<(Option<Value>, bool)> {
    // Only BaseJIT's direct row binds an arrow's `this`; an arrow that never reads it calls as strict.
    match target.this_binding {
        ThisBinding::Sloppy => Some((Some(vm.realm.globals), false)),
        ThisBinding::Strict => Some((None, false)),
        ThisBinding::Lexical => Some((None, true)),
        _ => None,
    }
}

/// Whether the lane activates `target` in place for `argc` arguments: its admission is current, its entry activates,
/// it has a view and takes the arguments.
fn lane_activates(vm: &Vm, target: ScriptCallTarget, argc: u16) -> bool {
    target.admission.current(vm.lane_stack.admission)
        && target.entry.activates()
        && !target.view.is_null()
        && argc <= target.params
}

/// The native view of `target`'s captured slots (null and empty where it captures none), and whether they take direct stores.
fn capture_slots(target: ScriptCallTarget) -> (*const Value, usize, bool) {
    // SAFETY: a live environment's slots never move (`ScriptCallTarget::capture`).
    let (values, len) = unsafe {
        quench_runtime::tier_surface::EnvironmentSlots::native_storage_view(capture_reads(
            target.capture,
        ))
    }
    .unwrap_or((std::ptr::null(), 0));
    (values, len, capture_stores(target.capture).is_some())
}
