//! The step chain of a JavaScript semantic callout: the instruction its entry names, or for a
//! dynamic entry the run of instructions it falls through, executed in the shared VM with the
//! exact continuations the callout reports.

use super::*;

#[path = "chain/execute.rs"]
mod execute;
#[path = "chain/fields.rs"]
mod fields;
use execute::execute_instruction;
use fields::{cached_field_read, cached_field_store};

/// The activation a callout runs in: the VM, the dispatch payload it was entered with, the residual
/// program and the function body that payload names.
struct Site<'a> {
    vm: &'a mut Vm,
    dispatch: &'a mut JsStepDispatch,
    program: &'a ResidualProgram,
    body: &'a Function,
}

/// The frame a chain started in: the VM's frame count and the function of its frame. A chain stops
/// where either changes.
#[derive(Clone, Copy)]
struct ChainEntry {
    depth: usize,
    function: u32,
}

/// What follows an instruction that continued: the callout's step, or the next link of the chain.
enum Chain {
    Done(JsCalloutStep),
    Next(usize, WideInstruction, usize),
}

/// Runs the callout at PC `function` of the activation `context`: its entry's instruction and the
/// chain it falls through. `entered_from` records the program the activation switched away from.
///
/// # Safety
/// As `js_semantic_callout`: `context` is live for this call, and `arguments` is null or a live
/// `NativeJsOperands` matching the instruction at `function`.
pub(super) unsafe fn run_callout<const SINGLE_OPERATION: bool>(
    operation: Option<&StaticJsOperation>,
    context: &CallContext,
    function: u64,
    arguments: *const u64,
    entered_from: &std::cell::Cell<Option<ProgramId>>,
) -> Result<JsCalloutStep, JsError> {
    let pc = usize::try_from(function)
        .map_err(|_| JsError::validation("native JS PC does not fit usize".into()))?;
    // SAFETY: as the caller promises, the context's activation is live through this call.
    let mut site = unsafe { enter_activation(context, entered_from) };
    if SINGLE_OPERATION && site.dispatch.stop_pc == pc {
        return Ok(stop_at_resume(&mut site, pc));
    }
    // SAFETY: as the caller promises.
    let instruction = unsafe { decode_entry::<SINGLE_OPERATION>(&site, operation, arguments, pc)? };
    let next_pc = pc
        .checked_add(1)
        .ok_or_else(|| JsError::validation("native JS PC overflow".into()))?;
    if let Some(step) = enter_instruction(&mut site, pc, next_pc) {
        return Ok(step);
    }
    if !SINGLE_OPERATION && let Some(step) = cached_step(&mut site, instruction, pc, next_pc)? {
        return Ok(step);
    }
    let entry = ChainEntry {
        depth: site.vm.call_stack.frames.len(),
        function: site.vm.call_stack.frames[site.dispatch.frame].function,
    };
    run_chain::<SINGLE_OPERATION>(&mut site, operation, (pc, instruction, next_pc), entry)
}

/// The activation a callout runs in, entered from the program it switches away from (recorded in
/// `entered_from`).
///
/// # Safety
/// The context's payload and VM are live and unborrowed for `'a`.
unsafe fn enter_activation<'a>(
    context: &CallContext,
    entered_from: &std::cell::Cell<Option<ProgramId>>,
) -> Site<'a> {
    // SAFETY: as the caller promises.
    let dispatch = unsafe { &mut *context.adapter_payload.cast::<JsStepDispatch>() };
    // SAFETY: as the caller promises.
    let vm = unsafe { &mut *context.vm.cast::<Vm>() };
    if vm.program_state.active_program != dispatch.program_id {
        entered_from.set(Some(vm.program_state.active_program));
        vm.set_active_program(dispatch.program_id);
    }
    // SAFETY: the owning activation (`JsStepDispatch::with`) admits both pointers once and retains the shared
    // program until native execution (including reentry) finishes; release needs it unique.
    let program = unsafe { &*(dispatch.residual as *const ResidualProgram) };
    let body = unsafe { &*dispatch.body };
    Site {
        vm,
        dispatch,
        program,
        body,
    }
}

/// The instruction an entry runs at `pc`: the semantic entry's linked operands, or the body's own
/// instruction for the dynamic entry.
///
/// # Safety
/// For a semantic entry, `arguments` is null or a live `NativeJsOperands` matching the instruction.
unsafe fn decode_entry<const SINGLE_OPERATION: bool>(
    site: &Site<'_>,
    operation: Option<&StaticJsOperation>,
    arguments: *const u64,
    pc: usize,
) -> Result<WideInstruction, JsError> {
    let packed = *site
        .body
        .code
        .get(pc)
        .ok_or_else(|| JsError::validation("native JS PC is outside function".into()))?;
    if SINGLE_OPERATION {
        // SAFETY: as the caller promises.
        unsafe { semantic_instruction(site, operation, arguments, pc, packed) }
    } else {
        Ok(site.body.widened(packed))
    }
}

/// The callout's stop at `pc`, the PC an entry resumes at (`stop_pc`): the frame resumes there.
fn stop_at_resume(site: &mut Site<'_>, pc: usize) -> JsCalloutStep {
    let frame = &mut site.vm.call_stack.frames[site.dispatch.frame];
    frame.pc = pc;
    frame.pc_is_resume = true;
    JsCalloutStep::Stop(JsNativeStep {
        instruction_pc: pc,
        next_pc: pc,
        result: Ok(StepResult::Continue),
    })
}

/// Enters the instruction at `pc` in the frame, unless the VM is interrupted there: the callout's
/// stop then, with the interrupt as its error.
fn enter_instruction(site: &mut Site<'_>, pc: usize, next_pc: usize) -> Option<JsCalloutStep> {
    // Entry admits these homes, and every effectful continuation validates
    // them before native code resumes. No frame-storage mutation occurs
    // between that edge and this callout; polling here duplicates its proof.
    let frame = &mut site.vm.call_stack.frames[site.dispatch.frame];
    frame.pc = pc;
    frame.pc_is_resume = false;
    site.vm.check_execution_interrupt().err().map(|error| {
        JsCalloutStep::Stop(JsNativeStep {
            instruction_pc: pc,
            next_pc,
            result: Err(error),
        })
    })
}

/// The cached field read or store that completes `instruction` without a step, if the cache holds one.
fn cached_step(
    site: &mut Site<'_>,
    instruction: WideInstruction,
    pc: usize,
    next_pc: usize,
) -> Result<Option<JsCalloutStep>, JsError> {
    match cached_field_read(site, instruction, pc, next_pc)? {
        Some(step) => Ok(Some(step)),
        None => Ok(cached_field_store(site, instruction, next_pc)),
    }
}

/// The instruction a semantic entry runs: the linked operands of its `operation`, whose opcode must be
/// the opcode of the instruction at `pc` (`packed`).
///
/// # Safety
/// `arguments` is a live `NativeJsOperands` of this compiler build, or null.
#[cfg_attr(not(feature = "profile-native-ops"), allow(unused_variables))]
unsafe fn semantic_instruction(
    site: &Site<'_>,
    operation: Option<&StaticJsOperation>,
    arguments: *const u64,
    pc: usize,
    packed: quench_runtime::bytecode::Instr,
) -> Result<WideInstruction, JsError> {
    let selected = checked_semantic_operation(site, operation, arguments, packed)?;
    #[cfg(feature = "profile-native-ops")]
    {
        let source_instruction = site.body.widened(packed);
        quench_runtime::vm::native_op_profile::record_site(
            site.dispatch.program_id.raw(),
            site.vm.call_stack.frames[site.dispatch.frame].function,
            pc,
            source_instruction,
            site.body
                .name
                .or(site.body.inferred_name)
                .and_then(|atom| site.program.atoms.get(atom as usize)),
            || native_operation_fallback_kind(site.vm, site.dispatch.frame, source_instruction),
        );
    }
    // SAFETY: linked code supplies resolved operands under the entry's
    // ABI contract; the source opcode check precedes all guest effects.
    Ok(
        unsafe { &*arguments.cast::<quench_runtime::vm::native_operands::NativeJsOperands>() }
            .instruction(selected.opcode),
    )
}

/// The semantic operation of an entry, once its opcode is checked against the instruction `packed`
/// and its operands are present.
fn checked_semantic_operation<'o>(
    site: &Site<'_>,
    operation: Option<&'o StaticJsOperation>,
    arguments: *const u64,
    packed: quench_runtime::bytecode::Instr,
) -> Result<&'o StaticJsOperation, JsError> {
    let selected =
        operation.ok_or_else(|| JsError::validation("invalid native semantic opcode".into()))?;
    // Linked operands are already resolved. Admission needs only the
    // source opcode, not a second decoding of every operand field.
    if selected.opcode != site.body.op_of(packed) {
        return Err(JsError::validation(
            "native semantic opcode does not match instruction".into(),
        ));
    }
    if arguments.is_null() {
        return Err(JsError::validation(
            "native semantic operands are missing".into(),
        ));
    }
    Ok(selected)
}

/// Runs the chain from `start` (the instruction at its PC, and its next PC): each instruction's step
/// while it continues at its fallthrough, and the step that stops the callout.
fn run_chain<const SINGLE_OPERATION: bool>(
    site: &mut Site<'_>,
    operation: Option<&StaticJsOperation>,
    start: (usize, WideInstruction, usize),
    entry: ChainEntry,
) -> Result<JsCalloutStep, JsError> {
    let (mut pc, mut instruction, mut next) = start;
    loop {
        let layout = instruction.op().control_flow_layout();
        let step = execute_instruction::<SINGLE_OPERATION>(
            site,
            operation,
            pc,
            instruction,
            &mut next,
            entry.function,
        )?;
        if !matches!(step, Ok(StepResult::Continue)) {
            return Ok(JsCalloutStep::Stop(JsNativeStep {
                instruction_pc: pc,
                next_pc: next,
                result: step,
            }));
        }
        match advance_chain::<SINGLE_OPERATION>(site, pc, layout, next, entry)? {
            Chain::Done(step) => return Ok(step),
            Chain::Next(following, following_instruction, following_next) => {
                (pc, instruction, next) = (following, following_instruction, following_next);
            }
        }
    }
}

/// What follows a `Continue` at `pc` with next PC `next`: the callout's own step where the chain
/// stops, else the instruction at `next` as the chain's next link. `Err` is the callout's own error.
fn advance_chain<const SINGLE_OPERATION: bool>(
    site: &mut Site<'_>,
    pc: usize,
    layout: ControlFlowLayout,
    next: usize,
    entry: ChainEntry,
) -> Result<Chain, JsError> {
    if let Some(step) = leave_chain(site, pc, next, entry) {
        return Ok(Chain::Done(step));
    }
    let fallthrough = layout == ControlFlowLayout::Fallthrough && next == pc.saturating_add(1);
    if SINGLE_OPERATION || !fallthrough {
        // Only generated code consumes these raw views. A stopped
        // dispatch discards them, and a batched VM operation will
        // refresh once at the boundary before native execution.
        site.dispatch.refresh_heap_bases(site.vm, site.program);
        return Ok(Chain::Done(JsCalloutStep::Continue(next)));
    }
    next_link(site, next)
}

/// The callout's step where the chain at `pc` may not go on to `next` in this activation: `next` is
/// outside the function, or the frame changed hands. Otherwise the frame is moved on to `next`, and
/// `None` is returned.
fn leave_chain(
    site: &mut Site<'_>,
    pc: usize,
    next: usize,
    entry: ChainEntry,
) -> Option<JsCalloutStep> {
    if next >= site.body.code.len() {
        let frame = &mut site.vm.call_stack.frames[site.dispatch.frame];
        frame.pc = pc;
        frame.pc_is_resume = false;
        return Some(JsCalloutStep::Stop(JsNativeStep {
            instruction_pc: pc,
            next_pc: next,
            result: Err(JsError::validation(
                "native JS continuation is outside its function".into(),
            )),
        }));
    }
    let frame = &mut site.vm.call_stack.frames[site.dispatch.frame];
    frame.pc = next;
    frame.pc_is_resume = true;
    if !js_native_frame_storage_unchanged(frame, site.dispatch) {
        // The operation ran once. Return the transition to the frame owner at its already-computed successor.
        frame.js_jit_skip_entry_once = next == 0;
        site.vm.call_stack.active_registers = frame.registers.as_mut_ptr();
        return Some(stop_continuing(pc, next));
    }
    if site.vm.call_stack.frames.len() != entry.depth
        || site.vm.call_stack.frames[site.dispatch.frame].function != entry.function
    {
        // Do not carry a native continuation across a call or
        // return that changed the active VM frame.
        return Some(stop_continuing(pc, next));
    }
    None
}

/// The callout's stop after a `Continue` from `pc` to `next`: the step goes on in the frame's owner.
fn stop_continuing(pc: usize, next: usize) -> JsCalloutStep {
    JsCalloutStep::Stop(JsNativeStep {
        instruction_pc: pc,
        next_pc: next,
        result: Ok(StepResult::Continue),
    })
}

/// The instruction at `next` as the chain's next link, whose PC the frame takes unless the VM is
/// interrupted there.
fn next_link(site: &mut Site<'_>, next: usize) -> Result<Chain, JsError> {
    let Some(packed) = site.body.code.get(next).copied() else {
        return Ok(Chain::Done(JsCalloutStep::Stop(JsNativeStep {
            instruction_pc: next,
            next_pc: next,
            result: Err(JsError::validation(
                "native JS continuation is outside function".into(),
            )),
        })));
    };
    let instruction = site.body.widened(packed);
    let following = next
        .checked_add(1)
        .ok_or_else(|| JsError::validation("native JS PC overflow".into()))?;
    let frame = &mut site.vm.call_stack.frames[site.dispatch.frame];
    frame.pc = next;
    frame.pc_is_resume = false;
    if let Err(error) = site.vm.check_execution_interrupt() {
        return Ok(Chain::Done(JsCalloutStep::Stop(JsNativeStep {
            instruction_pc: next,
            next_pc: following,
            result: Err(error),
        })));
    }
    Ok(Chain::Next(next, instruction, following))
}
