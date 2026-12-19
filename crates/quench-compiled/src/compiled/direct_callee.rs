//! The callees a lane body calls by their entries, and the native frames of those calls.

use super::*;
use quench_runtime::tier_surface::EnvironmentRuns;

use crate::compiled::lane_interface::{
    LaneView, ScriptCallTarget, SkippedForwarder,
    site_targets_in_lane, ThisBinding,
};
use crate::compiled::lane_words::{capture_reads, capture_stores, holding_construct_plan};
use quench_runtime::bytecode::ImmediateLayout;
pub use quench_runtime::vm::engine_types::DirectCallee;

#[quench_macros::ext(DirectCalleeOps1)]
impl DirectCallee {
    /// The type summary of the callee's published body (`region_facts::TypeSummary`): its entry
    /// parameter types, which the call's arguments must hold for its proven entry, and its result,
    /// which types the call's result. `None` where the callee has no published body or its body has none.
    pub fn summary(&self) -> Option<region_facts::TypeSummary> {
        self.method.as_ref()?.lease()?.summary().cloned()
    }

    /// The callee's dense capture slots, in the one word a body's entry takes them in.
    pub fn capture_word(&self) -> u64 {
        super::entry_cell::capture_word(self.capture_values, self.capture_len, self.capture_stores)
    }
}

/// The environment and captures of the closure the native header at `window` entered (`CONTEXT_CALLEE`): its
/// descriptor's, or those of the closure its site rebound to (`DirectCallee::bound`), another of the same function.
///
/// # Safety
/// `window` is the window of a native header whose words lie in the run's stack.
pub unsafe fn header_closure(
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
    let target = crate::compiled::lane_interface::resolve_script_call_target(vm, code, entered)
        .expect("a rebound closure resolves to its function's target");
    (target.env, target.capture)
}

mod rebind;
pub use rebind::{rebind_closure, rebind_region_call};

/// The callees a call site reached that a body may call by their entries, the latest first.
pub type DirectCandidates = smallvec::SmallVec<[DirectCallee; tier_policy::POLYMORPHISM]>;

/// Whether code that runs `inlined` as their callees' rows and calls `direct` by their entries
/// names a callee that `live` says died, or a callee body that retired: a collection that frees one
/// retires the code (`ProgramStore::retire_dead_native_calls`).
pub fn names_dead_callee(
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
pub fn window_width(inlined: &[InlinedCall], caller_registers: u16) -> usize {
    frames_window(
        inlined.iter().map(|frame| (frame.base, frame.registers)),
        caller_registers,
    )
}

/// `window_width` of frames given by their first register and their count, for a region whose
/// frames are not `InlinedCall`s (`Inlining::window`).
pub fn frames_window(
    frames: impl Iterator<Item = (quench_runtime::bytecode::Register, u16)>,
    caller_registers: u16,
) -> usize {
    frames
        .map(|(base, registers)| usize::from(base.raw() - caller_registers) + usize::from(registers))
        .max()
        .unwrap_or(0)
}

/// Per PC of `body`, the callees its call site reached where the callee's own lane body
/// specialized and the lane would activate it in place, with an ordinary `this`, from a
/// plain call of at most its parameters: what a lane body calls by its compiled entry
/// (`compiled::DirectCallee`), the latest first.
pub fn direct_callees_in_lane(
    vm: &Vm,
    view: &LaneView,
    function: u32,
    program: &quench_runtime::bytecode::ResidualProgram,
    body: &quench_runtime::bytecode::Function,
) -> Vec<crate::compiled::DirectCandidates> {
    direct_callees_in_lane_with_tail(vm, view, function, program, body, false)
}

/// Like `direct_callees_in_lane`, optionally including proper tail calls as plain calls.
pub fn direct_callees_in_lane_with_tail(
    vm: &Vm,
    view: &LaneView,
    function: u32,
    program: &quench_runtime::bytecode::ResidualProgram,
    body: &quench_runtime::bytecode::Function,
    allow_proper_tail: bool,
) -> Vec<crate::compiled::DirectCandidates> {
    let tail_calls = if !allow_proper_tail && vm.profile.proper_tail_calls && body.strict {
        TailCalls::Proper
    } else {
        TailCalls::Plain
    };
    body.code
        .iter()
        .enumerate()
        .map(|(pc, packed)| {
            let instruction = body.widened(*packed);
            callees_at(vm, view, function, program, pc, instruction, tail_calls)
        })
        .collect()
}

/// The callees the call instruction `instruction` at `pc` of `view` reaches, as `direct_callees_in_lane` lists them.
fn callees_at(
    vm: &Vm,
    view: &LaneView,
    function: u32,
    program: &quench_runtime::bytecode::ResidualProgram,
    pc: usize,
    instruction: WideInstruction,
    tail_calls: TailCalls,
) -> crate::compiled::DirectCandidates {
    let direct = direct_call_row(instruction, tail_calls);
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
        crate::compiled::lane_interface::site_targets(vm, view, pc)
            .filter(|_| direct)
            .filter_map(|target| direct_callee_in_lane(vm, view, function, pc, argc, target)),
    );
    // A site that made a closure of one function per run calls the latest, and rebinds to the next (`BoundClosure`).
    if callees.len() == crate::compiled::tier_policy::POLYMORPHISM
        && callees
            .iter()
            .all(|callee| callee.target.function == callees[0].target.function)
    {
        callees.truncate(1);
    }
    callees
}

/// Whether a strict body's calls are proper tail calls (`Proper`, under proper tail calls), which
/// return from their frames, or plain calls (`Plain`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum TailCalls {
    Proper,
    Plain,
}

/// Whether `instruction` is a call the direct row may bind: a call that is no direct or parameter `eval`, and, under
/// proper tail calls, no tail call that returns from its frame.
fn direct_call_row(instruction: WideInstruction, tail_calls: TailCalls) -> bool {
    quench_runtime::staged::calls(instruction.op())
        && !instruction.direct_eval()
        && !instruction.parameter_eval()
        && !(tail_calls == TailCalls::Proper && instruction.returns_from_frame())
}

/// The arguments a call instruction passes its direct row: a method call's are its method site's count, which only the
/// site names (`None` where the program holds no such site).
pub fn direct_argc(
    program: &quench_runtime::bytecode::ResidualProgram,
    instruction: WideInstruction,
) -> Option<u16> {
    if instruction.op() as u16 == quench_runtime::bytecode::index::CALL_METHOD {
        quench_runtime::staged::DecodeContext::of(program)
            .method_site(instruction.method_site_index())
            .map(|site| site.argument_count)
    } else {
        Some(ImmediateLayout::argument_count(instruction.imm()))
    }
}

/// The `DirectCallee` of the construction at `pc` of `view` through a forwarding constructor: the forwarded
/// initializer the site last ran (`construct_keeping_activation_in_lane`) as the callee, the constructor as the
/// identity it guards and the activation it skips.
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
        let constructor = unsafe { *vm.script_call_entry(through)? };
        let initializer = unsafe { *vm.script_call_entry(callee)? };
        let method = *vm
            .lane_stack
            .forwarded_methods
            .get(constructor.forwarded_method as usize)?;
        if !forwards_construction(vm, through, constructor) {
            return None;
        }
        let mut direct = direct_callee_in_lane(vm, view, function, pc, argc, initializer)?;
        direct.callee = through;
        direct.bound = quench_runtime::vm::engine_types::BoundClosure::new(
            through.to_bits(),
            direct.capture_word(),
        );
        direct.forwarder = Some(SkippedForwarder {
            function: constructor.function,
            callee: through,
            env: constructor.env,
            method,
        });
        return Some(direct);
    }
    None
}

/// Whether the constructor `constructor`, which the target `through` names, forwards a construction: it forwards and
/// constructs, and the plan `through` holds forwards too.
fn forwards_construction(vm: &Vm, through: Value, constructor: ScriptCallTarget) -> bool {
    crate::compiled::lane_interface::target_forwards(&constructor)
        && crate::compiled::lane_interface::target_constructs(&constructor)
        && !holding_construct_plan(vm, through).is_none_or(|plan| plan.forwarded.is_none())
}

/// The receiver binding a call of `target` passes, `(sloppy, lexical)`: a sloppy function binds the global object, a
/// strict one none, and an arrow its lexical `this`. Only BaseJIT's direct row binds an arrow's `this`; any other
/// binding is `None`, so an arrow that never reads it calls as strict.
fn this_binding_of(vm: &Vm, target: ScriptCallTarget) -> Option<(Option<Value>, bool)> {
    match target.this_binding {
        ThisBinding::Sloppy => Some((Some(vm.realm.globals), false)),
        ThisBinding::Strict => Some((None, false)),
        ThisBinding::Lexical => Some((None, true)),
        _ => None,
    }
}

/// Whether the lane activates `target` in place for a call of `argc` arguments.
fn enters_in_lane(vm: &Vm, target: ScriptCallTarget, argc: u16) -> bool {
    target.admission.current(vm.lane_stack.admission)
        && target.entry.activates()
        && !target.view.is_null()
        && argc <= target.params
}

/// Whether `target` is a call of the function `function` itself, whose own body the lane owns, or of another's.
fn ownership_of(target: &ScriptCallTarget, function: u32) -> crate::compiled::lane_interface::Ownership {
    if target.function == function {
        crate::compiled::lane_interface::Ownership::Own
    } else {
        crate::compiled::lane_interface::Ownership::Other
    }
}

/// The native storage of `target`'s captured slots: their first slot and their count (none without captures).
fn capture_storage(target: &ScriptCallTarget) -> (*const Value, usize) {
    // SAFETY: a live environment's slots never move (`ScriptCallTarget::capture`).
    unsafe { EnvironmentRuns::native_storage_view(capture_reads(target.capture)) }
        .unwrap_or((std::ptr::null(), 0))
}

/// The `compiled::DirectCallee` of `target` at `pc` of `view`, once the lane activates it: its pinned method and body,
/// its captures' storage and its bound closure words, with the receiver binding `(sloppy, lexical)`.
fn admitted_callee(
    view: &LaneView,
    function: u32,
    pc: usize,
    target: ScriptCallTarget,
    (sloppy, lexical): (Option<Value>, bool),
) -> crate::compiled::DirectCallee {
    // SAFETY: a resolved target's view outlives its program.
    let view_of = unsafe { &*target.view };
    let (method, body) = crate::compiled::lane_interface::lane_view_pinned_callee(
        view_of,
        ownership_of(&target, function),
    );
    let (capture_values, capture_len) = capture_storage(&target);
    let stores = capture_stores(target.capture).is_some();
    crate::compiled::DirectCallee {
        target,
        method,
        body,
        call: view.records().wrapping_add(pc).addr(),
        caller_base: view.records().addr(),
        cell: crate::compiled::lane_interface::lane_view_entry_cell(view_of),
        callee: target.callee,
        registers: target.registers,
        sloppy,
        lexical,
        capture_values,
        capture_len,
        capture_stores: stores,
        forwarder: None,
        bound: quench_runtime::vm::engine_types::BoundClosure::new(
            target.callee.to_bits(),
            crate::compiled::entry_cell::capture_word(capture_values, capture_len, stores),
        ),
    }
}

/// The `compiled::DirectCallee` of `target`, the callee the call at `pc` of `view` passes
/// `argc` arguments, where the lane would activate it in place.
pub fn direct_callee_in_lane(
    vm: &Vm,
    view: &LaneView,
    function: u32,
    pc: usize,
    argc: u16,
    target: ScriptCallTarget,
) -> Option<crate::compiled::DirectCallee> {
    let binding = this_binding_of(vm, target)?;
    enters_in_lane(vm, target, argc).then(|| admitted_callee(view, function, pc, target, binding))
}
