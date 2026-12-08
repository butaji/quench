//! Construction of an inlined view (N7a): the leaf callees a function's call sites link, spliced into its
//! unit, derived as a second record array with its call markers, and registered with the callee facts.
use super::*;

/// Whether `function` of `code` is a callee N7a inlines: a leaf (no call), straight-line (no
/// backward jump), short, of no handler, generator or async body.
fn leaf_callee(code: &quench_runtime::ResidualProgram, function: u32) -> bool {
    const MAX_LEAF_INSTRUCTIONS: usize = 16;
    let Some(body) = code.function_get(function as usize) else {
        return false;
    };
    body.handlers.is_empty()
        && !body.is_generator
        && !body.is_async
        && body.code.len() <= MAX_LEAF_INSTRUCTIONS
        && body.instructions().enumerate().all(|(pc, instruction)| {
            !quench_runtime::staged::calls(instruction.op())
                && (instruction.op().immediate_role()
                    != quench_runtime::bytecode::ImmediateRole::JumpTarget
                    || instruction.imm() as usize > pc)
        })
}

/// Makes and registers the inlined view of `function` of the running program, whose own view is
/// `original` (N7a): its unit (`lane_unit::unit`) splicing in the leaf callees its call sites link,
/// derived as the function's second record array, its call markers made `inlined_call_marker`
/// records. The view and its unit's register count; `None`, registering nothing, where it inlines
/// no call or the function keeps its own view (`keeps_own_view`).
/// An execution-only build (no `jit` feature) derives no lane views at run time, so it inlines nothing.
#[cfg(not(feature = "jit"))]
pub(crate) fn make_inlined_view(
    _: *mut super::LaneContext,
    _: u32,
    _: *const LaneView,
) -> Option<(*const LaneView, u16)> {
    None
}

#[cfg(feature = "jit")]
pub(crate) fn make_inlined_view(
    cx: *mut super::LaneContext,
    function: u32,
    original: *const LaneView,
) -> Option<(*const LaneView, u16)> {
    // SAFETY: the running lane's context; its program outlives the run.
    let (vm, code, program) = unsafe { (super::vm(cx), &*(*cx).code, (*cx).program) };
    let body = code.function_get(function as usize)?;
    // SAFETY: `original` is a live view of the running program.
    if keeps_own_view(body, unsafe { &*original }) {
        return None;
    }
    let unit = inlined_unit(cx, code, function, body)?;
    let view = store_inlined_view(vm, program, code, function, body, &unit)?;
    let registers = unit.registers;
    register_inlined_view(view, unit, original);
    Some((view, registers))
}

/// Whether the activations of `body` run only its own view `original`: N7a leaves handlers,
/// generators, async bodies and dynamic scopes. An activation window keeps its locals after its
/// registers, and a keeping activation the values it was passed, and readers address them past the
/// function's own register count (`window_bodies::activation_window`, `operands_and_in_place`;
/// `keeping_activation_arguments_object`, `call_rest_miss`). The unit's registers grow that count,
/// so its activations would hold them where the readers do not look: a function with a window, or
/// whose body reads kept values (its `arguments`, its rest view), keeps its own view.
#[cfg(feature = "jit")]
fn keeps_own_view(body: &quench_runtime::bytecode::Function, original: &LaneView) -> bool {
    !body.handlers.is_empty()
        || body.is_generator
        || body.is_async
        || body.has_dynamic_scope_access()
        || original.environment_window.is_some()
        || body.arguments_slot.is_some()
        || body.rest_view()
}

/// The unit of `function` splicing in the leaf callees its call sites link (`lane_unit::unit`), with
/// the inlined callees' stores to `this` rewritten; `None` where it inlines no call or its registers
/// do not fit a call marker.
fn inlined_unit(
    cx: *mut super::LaneContext,
    code: &quench_runtime::ResidualProgram,
    function: u32,
    body: &quench_runtime::bytecode::Function,
) -> Option<crate::compiled::lane_unit::Unit> {
    let targets = |caller: u32, pc: u32| -> Vec<crate::compiled::CallTarget> {
        leaf_targets_in_lane(cx, code, function, caller, pc)
    };
    let mut unit = crate::compiled::lane_unit::unit(code, function, body, &targets, &|callee| {
        code.function_get(callee as usize)
    })?;
    if unit.frames.is_empty() || unit.registers > u16::from(u8::MAX) {
        return None;
    }
    // An inlined callee's stores to `this` store to its receiver register, which is the frame's
    // `this` the unit's other records read (`lane_unit` renames field bases, not these).
    rewrite_inlined_this_stores(&mut unit)?;
    Some(unit)
}

/// Derives the view of the unit's records as `function`'s second record array, stores it with its
/// program, and makes its call markers (`mark_call`).
fn store_inlined_view(
    vm: &mut Vm,
    program: ProgramId,
    code: &quench_runtime::ResidualProgram,
    function: u32,
    body: &quench_runtime::bytecode::Function,
    unit: &crate::compiled::lane_unit::Unit,
) -> Option<*const LaneView> {
    let masks = unit
        .register_masks(code, function)
        .map(|masks| std::rc::Rc::new(masks.into_owned()));
    let synthetic = body.with_unit_code(&unit.instructions, unit.registers)?;
    let proper_tail_calls = vm.host.proper_tail_calls();
    let (heap, tiers) = (vm.heap_reads(), vm.programs.tiers());
    let view =
        vm.programs
            .store_extra_lane_view(program, function, |_, constants, kind, sites| {
                Some(super::derive_lane_view(
                    function,
                    &synthetic,
                    constants,
                    heap,
                    kind,
                    &|| masks.as_ref(),
                    sites,
                    crate::compiled::admission::record_plan(false),
                    false,
                    proper_tail_calls,
                    tiers,
                ))
            })?;
    // SAFETY: the program store keeps the view alive with its program.
    mark_unit_calls(unsafe { &*view }, unit, code);
    Some(view)
}

/// Makes the call markers of the unit's frames in `derived`, the inlined view's records (`mark_call`).
fn mark_unit_calls(
    derived: &LaneView,
    unit: &crate::compiled::lane_unit::Unit,
    code: &quench_runtime::ResidualProgram,
) {
    for (frame, &marker) in unit.frames.iter().zip(&unit.markers) {
        // SAFETY: the marker is a record of the view, which no run has entered yet.
        unsafe {
            mark_call(
                &mut *std::cell::UnsafeCell::raw_get(&derived.records[marker]),
                frame,
                code,
            )
        };
    }
}

/// Sets the facts of the inlined view's activations, the function's over the unit's registers with
/// every one filled, and registers the view with its records' origins and frames.
fn register_inlined_view(
    view: *const LaneView,
    unit: crate::compiled::lane_unit::Unit,
    original: *const LaneView,
) {
    // SAFETY: the program store keeps the view alive with its program.
    let derived = unsafe { &*view };
    // SAFETY: the original view outlives the run.
    let facts =
        quench_runtime::staged::call::CellFacts::of_word(unsafe { &*original }.entry.facts.get());
    derived
        .entry
        .set_facts(quench_runtime::staged::call::CellFacts::of_function(
            unit.registers,
            facts.params,
            u16::MAX,
            u64::from(facts.entry) == quench_runtime::staged::call::ENTRY_ACTIVATES,
        ));
    let start = derived.records().addr();
    let end = start
        + derived.records.len() * size_of::<quench_runtime::vm::engine_types::LaneInstruction>();
    register(InlinedView {
        start,
        end,
        origins: unit.origins.into_boxed_slice(),
        frames: unit.frames.into_boxed_slice(),
        caller_registers: unit.caller_registers,
        view,
        original,
    });
}

/// Makes `record`, the marker of inlined `frame`, its `inlined_call_marker`: the callee register in
/// `a`, the call's window in `b`, the callee's first register in `c`; the values passed, the
/// callee's registers and the receiver register in the immediate; the callee's identity in `mode`.
/// A call whose values do not land in its callee's first registers in order, or that passes
/// through `Function.prototype.call`, always leaves at its marker.
fn mark_call(
    record: &mut quench_runtime::vm::engine_types::LaneInstruction,
    frame: &InlinedCall,
    code: &quench_runtime::ResidualProgram,
) {
    let leave = || leave_inlined as Handler as *const ();
    let Some(callee) = code.function_get(frame.target.function as usize) else {
        return record.handler = leave();
    };
    let passed = usize::from(frame.arguments.min(callee.params));
    let identity = frame.target.identity();
    match identity {
        // Registers past the callee's entry fill are written before any read (`entry_fill`).
        Some(identity)
            if passes_in_order(frame, callee, passed)
                && frame.function_call.is_none()
                && frame.registers <= u16::from(u8::MAX) =>
        {
            let fill = code
                .entry_fill(callee)
                .clamp(passed as u16, frame.registers);
            record.handler = inlined_call_marker as Handler as *const ();
            record.a = frame.callee_register;
            record.b = frame.window;
            record.c = frame.base;
            record.operand.imm = passed as u32
                | u32::from(fill) << FILL_SHIFT
                | u32::from(frame.receiver) << RECEIVER_SHIFT;
            record.mode = identity.to_bits();
        }
        _ => record.handler = leave(),
    }
}

/// Whether `frame`'s values land in the callee's first registers in order, `passed` of them, and
/// no other register of the callee's is passed.
fn passes_in_order(
    frame: &InlinedCall,
    callee: &quench_runtime::bytecode::Function,
    passed: usize,
) -> bool {
    frame
        .passed_registers(callee)
        .enumerate()
        .all(|(k, (home, value))| {
            usize::from(home) == usize::from(frame.base) + k
                && usize::from(value) == usize::from(frame.window) + k
        })
        && frame.passed_registers(callee).count() == passed
}

/// Points every cached call target of `function` at its inlined `view` of `registers` registers: the
/// calls made from now on activate in it; running activations keep their records.
pub(super) fn install(
    cx: *mut super::LaneContext,
    function: u32,
    original: *const LaneView,
    view: *const LaneView,
    registers: u16,
) {
    let Ok(room) = u16::try_from(super::fill_room::<{ super::SCRIPT_FILL_BLOCK }>(
        usize::from(registers),
    )) else {
        return;
    };
    // SAFETY: the running lane's context.
    let (vm, program) = unsafe { (super::vm(cx), (*cx).program) };
    let stack = &mut vm.lane_stack;
    for target in stack
        .resolved
        .script_targets
        .entries
        .iter_mut()
        .chain(stack.resolved.function_targets.iter_mut())
    {
        if target.function == function
            && target.program() == program
            && !target.view.is_null()
            && view_of_original(target.view, original)
        {
            target.view = view;
            target.registers = registers;
            target.room = room;
            target.fill = u8::try_from(registers).unwrap_or(u8::MAX);
        }
    }
}

/// Whether `candidate` is `original` or an inlined view made of it.
fn view_of_original(candidate: *const LaneView, original: *const LaneView) -> bool {
    std::ptr::eq(candidate, original)
        || inlined_of(original).is_some_and(|inlined| std::ptr::eq(inlined, candidate))
}

/// The leaf callees `caller`'s call site at `pc` may inline into `function`'s unit, one per site.
fn leaf_targets_in_lane(
    cx: *mut super::LaneContext,
    code: &quench_runtime::ResidualProgram,
    function: u32,
    caller: u32,
    pc: u32,
) -> Vec<crate::compiled::CallTarget> {
    if caller != function {
        return Vec::new();
    }
    super::unit_targets_in_lane(cx, caller, pc)
        .into_iter()
        .filter(|target| {
            matches!(target.callee, crate::compiled::CalleeBinding::Identity(_))
                && leaf_callee(code, target.function)
        })
        .take(1)
        .collect()
}

/// Rewrites the inlined callees' stores to `this` into stores to their receiver register, which the
/// unit's other records read; `None` where a site's base is the callee's (no inlined view reads
/// through one).
fn rewrite_inlined_this_stores(unit: &mut crate::compiled::lane_unit::Unit) -> Option<()> {
    for (pc, origin) in unit.origins.iter().enumerate() {
        let Origin::Inlined { frame, .. } = *origin else {
            continue;
        };
        let instruction = unit.instructions[pc];
        if instruction.stores_to_this() {
            // The same store through the inlined frame's receiver register.
            let op = instruction.op().field_store().map(|store| {
                quench_runtime::bytecode::Op::field_store_with(
                    quench_runtime::bytecode::FieldStore {
                        receiver: quench_runtime::bytecode::StoreReceiver::Register,
                        ..store
                    },
                )
            })?;
            unit.instructions[pc] = quench_runtime::bytecode::WideInstruction::new(
                op,
                instruction.a(),
                unit.frames[frame].receiver,
                instruction.c(),
                instruction.imm(),
            );
        } else if crate::compiled::meaning_compiled::is_get_field(instruction)
            && instruction.b() == quench_runtime::bytecode::FieldBase::NESTED
        {
            // A site's base is the callee's: no inlined view reads through one.
            return None;
        }
    }
    Some(())
}
