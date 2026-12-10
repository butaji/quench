//! dispatch_fast: window and frame specialization.
#![allow(unused_imports)]
use super::*;
use quench_runtime::bitset::BitSet;

/// An environment-window record's own immediate and the window's register count.
#[inline(always)]
pub(super) fn environment_window_fields(i: &LaneInstruction) -> (usize, u16) {
    let imm = i.imm();
    (
        usize::from(quench_runtime::staged::window_slot(imm)),
        quench_runtime::staged::window_base(imm),
    )
}

/// Gives a function whose locals an environment activation or a suspended frame's window could
/// hold (`CallPlan::environment_activation`, `CallPlan::suspended_environment`) the records that read
/// its locals or make its closures a window's: each record's immediate carries the window's register
/// count above its slot (`environment_window_fields`). A plain slot's local record takes its generated
/// row with `FLAG_WINDOW` (`window_records::window_local_handler`), which reads the window's locals in an
/// activation's run; any other local record takes its miss. Returns the window every record names.
pub(super) fn specialize_environment_window(
    function: &Function,
    decoded: &[WideInstruction],
    records: &mut [LaneInstruction],
) -> Option<EnvironmentWindow> {
    let reads_passed = function.reads_passed_arguments_only();
    if u32::from(function.locals) > u64::BITS
        || (function.arguments_slot.is_some() && !reads_passed && !function.arguments_ride_window())
    {
        return None;
    }
    // A function that resolves names at run time stores and makes closures through the scope
    // its activation carries (`scoped_names`).
    let scoped = function.has_dynamic_scope_access();
    let counts = function.arguments_slot.filter(|_| reads_passed);
    for (pc, handler, imm) in window_replacements(function, (decoded, records), scoped, counts)? {
        if let Some(handler) = handler {
            records[pc].handler = handler as *const ();
        }
        records[pc].operand = LaneOperand { imm };
    }
    Some(window_shape(function))
}

/// The window a function's activation holds: its local count, the mask of locals that closures capture,
/// its rest, self-binding and promoted parameter registers, and the arguments slot with whether only
/// passed arguments are read.
fn window_shape(function: &Function) -> EnvironmentWindow {
    EnvironmentWindow {
        locals: function.locals,
        captured: (0..usize::from(function.locals))
            .filter(|slot| function.local_slot_uses_environment(*slot))
            .fold(0, |mask, slot| mask | 1 << slot),
        rest: function.rest,
        self_binding: function.self_binding_slot,
        parameter_registers: function.parameters_promoted_in_place(),
        arguments: function
            .arguments_slot
            .map(|slot| (slot, function.reads_passed_arguments_only())),
    }
}

/// The replacement of each record of `decoded` in the environment window of `function`: its handler
/// and immediate, `None` where a local lies past the window's fields. A count record of the
/// `arguments` binding in slot `counts`, whose function reads only the values passed, takes its
/// window row (`FLAG_WINDOW`), which answers the activation's count (`window_arguments_count`).
fn window_replacements(
    function: &Function,
    (decoded, records): (&[WideInstruction], &[LaneInstruction]),
    scoped: bool,
    counts: Option<u16>,
) -> Option<Vec<(usize, Option<Handler>, u32)>> {
    let registers = function.registers;
    let mut replacements = Vec::new();
    for (pc, &instruction) in decoded.iter().enumerate() {
        match window_record(function, instruction) {
            WindowRecord::Keeps => replacements.extend(
                window_count_row(counts, instruction, records[pc].handler)
                    .map(|row| (pc, Some(row), instruction.imm())),
            ),
            WindowRecord::Eval => replacements.push((
                pc,
                Some(lane_eval::direct_eval_row_handler()),
                instruction.imm(),
            )),
            WindowRecord::Local(own) => {
                if own > ENVIRONMENT_WINDOW_FIELD {
                    return None;
                }
                let handler =
                    window_local_handler(function, instruction.op(), own as usize, scoped);
                replacements.push((
                    pc,
                    handler,
                    own | u32::from(registers) << ENVIRONMENT_WINDOW_SHIFT,
                ));
            }
        }
    }
    Some(replacements)
}

/// A kept record's window row: an `arguments.length` read of the counted `arguments` slot
/// reads the frame's count (`row_at_flag` under `FLAG_WINDOW`); any other record keeps its row.
fn window_count_row(
    counts: Option<u16>,
    instruction: WideInstruction,
    handler: *const (),
) -> Option<Handler> {
    counts
        .is_some_and(|slot| u16::try_from(instruction.local_slot()) == Ok(slot))
        .then(|| lane_frame::row_at_flag::<ARGUMENTS_COUNT, FLAG_WINDOW>(handler))
        .flatten()
}

/// Gives each capture record its handler by the capture's depth, which the bytecode fixes. A
/// record past the function's own scope keeps its row: an outer `LoadCapture` reads through the
/// lane's remembered walks (`Reads::of_captures`), an outer `StoreCapture` takes the general step.
/// A depth-0 record is its row read as
/// the zero depth it is (`row_near`).
pub(super) fn specialize_captures(records: &mut [LaneInstruction]) {
    for pc in 0..records.len() {
        let record = &records[pc];
        let own = ImmediateLayout::capture_depth(record.imm()) == 0;
        let handler: Handler = if !own {
            continue;
        } else if let Some(near) = row_near::<CAPTURE_READ>(record.handler)
            .or_else(|| row_near::<CAPTURE_WRITE>(record.handler))
        {
            // Its own scope's capture: the row reads its depth as the zero it is.
            near
        } else {
            continue;
        };
        records[pc].handler = handler as *const ();
    }
}

/// Gives each plain two-operand arithmetic record whose operands are both registers its row at
/// `FLAG_REGISTERS`, which reads them without testing their tags. Runs after the fusion passes, which
/// find the rows by their plain handlers.
pub(super) fn specialize_register_operands(records: &mut [LaneInstruction]) {
    for record in records.iter_mut() {
        if !lane_frame::register_operands(record) {
            continue;
        }
        let row =
            lane_frame::registers_row::<{ quench_runtime::staged::BINARY_ROW }>(record.handler)
                .or_else(|| {
                    lane_frame::registers_row::<{ quench_runtime::staged::NUMERIC_ADD_ROW }>(
                        record.handler,
                    )
                })
                .or_else(|| {
                    lane_frame::registers_row::<{ quench_runtime::staged::NUMERIC_MULTIPLY_ROW }>(
                        record.handler,
                    )
                });
        if let Some(row) = row {
            record.handler =
                lane_frame::int_pair_row::<{ quench_runtime::staged::NUMERIC_ADD_ROW }>(
                    row as *const (),
                )
                .or_else(|| {
                    lane_frame::int_pair_row::<{ quench_runtime::staged::NUMERIC_MULTIPLY_ROW }>(
                        row as *const (),
                    )
                })
                .unwrap_or(row) as *const ();
        }
    }
}

/// Whether `record` (for decoded `instruction`) accesses a frame local slot (`Some(true)` for load,
/// `Some(false)` for store).
fn local_record_kind(record: &LaneInstruction, instruction: WideInstruction) -> Option<bool> {
    let row_op = instruction.op() as u16;
    if is_row::<{ quench_runtime::staged::LOAD_ENV_LOCAL_ROW }>(record.handler)
        || (record.handler == general_step_in_lane as Handler as *const ()
            && row_op == quench_runtime::staged::LOCAL_LOAD_ROW)
    {
        return Some(true);
    }
    if is_row::<{ quench_runtime::staged::STORE_ENV_LOCAL_ROW }>(record.handler)
        || (record.handler == general_step_in_lane as Handler as *const ()
            && row_op == quench_runtime::staged::LOCAL_STORE_ROW)
    {
        return Some(false);
    }
    None
}

/// Gives each frame `LoadLocal` record the handler of its slot's static binding facts
/// (`LOCAL_LOAD_ROW`): a slot a mapped `arguments` mirrors, or a self binding, keeps the
/// general handler. A `StoreLocal` keeps the row for every slot: its binding is resolved there
/// (the row's frame, else the general step), which also covers a captured environment's slot.
pub(super) fn specialize_frame_locals(
    decoded: &[WideInstruction],
    function: &Function,
    records: &mut [LaneInstruction],
) {
    if function.parent.is_none() {
        return;
    }
    let dynamic_scope = function.has_dynamic_scope_access();
    for (record, &instruction) in records.iter_mut().zip(decoded) {
        let Some(load) = local_record_kind(record, instruction) else {
            continue;
        };
        let slot = record.imm() as usize;
        if quench_runtime::vm::arguments::mapped_arguments_slot(function, slot).is_some()
            || function.local_slot_uses_environment(slot)
            || (!load && (dynamic_scope || function.is_self_binding_slot(slot)))
        {
            continue;
        }
        let row = if load {
            generated_row!(quench_runtime::staged::LOCAL_LOAD_ROW, ACC_NONE, FLAG_UNREAD)
        } else {
            generated_row!(
                quench_runtime::staged::LOCAL_STORE_ROW,
                ACC_NONE,
                FLAG_UNREAD
            )
        };
        record.handler = row as *const ();
    }
}

/// Gives a returning `Binary` record of an arithmetic operator on a register and a constant its
/// operator's `returning_operator_row`, its fields resolved as `specialize_register_operands`
/// resolves a non-returning one's. A record whose right operand is a register, and any other,
/// keeps its `returning_row`: a constant operand replaces the record's operator field (the
/// operand is one union with it), so the row's operator is its static parameter instead.
pub(super) fn specialize_returning_operator(
    instruction: WideInstruction,
    constants: &[Value],
    record: &mut LaneInstruction,
) {
    use quench_runtime::bytecode::OperandKind::Register;
    let left = instruction.operand_b();
    if left.kind() != Some(Register) || instruction.numeric_local_target().is_some() {
        return;
    }
    let Some(constant) = right_constant(instruction, constants) else {
        return;
    };
    let Some(handler) = returning_operator_handler(instruction, constant.as_int().is_some()) else {
        return;
    };
    record.handler = handler as *const ();
    record.b = left.payload();
    record.operand = LaneOperand { constant };
}

/// The constant that the right operand of `instruction` names in `constants`, where it is a
/// constant operand.
fn right_constant(instruction: WideInstruction, constants: &[Value]) -> Option<Value> {
    use quench_runtime::bytecode::OperandKind::Constant;
    let right = instruction.operand_c();
    match right.kind() {
        Some(Constant) => constants.get(usize::from(right.payload())).copied(),
        _ => None,
    }
}

/// The returning row of the arithmetic or relation operator of `instruction`, for a constant right
/// operand that is an int32 (`int32`) or not.
fn returning_operator_handler(instruction: WideInstruction, int32: bool) -> Option<Handler> {
    macro_rules! pick {
        ($op:expr) => {
            if int32 {
                returning_operator_row_of!($op, NOT_LEAF, true)
            } else {
                returning_operator_row_of!($op, NOT_LEAF, false)
            }
        };
    }
    arithmetic_operators!(instruction.binary_operator(), pick)
        .or_else(|| relation_operators!(instruction.binary_operator(), pick))
}

/// Whether some loop of `function`, from a backward jump's target through the jump, has no
/// instruction the lane exits at.
/// Whether one activation of `function` may run an instruction more than once: it has a
/// backward jump, or a branch table, whose entries may jump back.
pub(super) fn may_loop(function: &Function) -> bool {
    function.code.iter().enumerate().any(|(pc, packed)| {
        let instruction = function.widened(*packed);
        quench_runtime::staged::wasm_branch_table(instruction.op())
            || (instruction.op().immediate_role() == ImmediateRole::JumpTarget
                && instruction.imm() as usize <= pc)
    })
}

/// How many lane records control reaches from each PC before one that exits, counted up
/// to `cap`: where `follows_jumps`, a `Jump` continues at its target, as a resumed loop body
/// does, and any other record at the next PC. Each pass extends every count by one step, so
/// `cap` passes reach the fixed point the capped counts allow; without jumps one pass does.
/// An `Await` counts as `cap`: a resumed async frame's lane run that stops there suspends
/// without the general loop (`Vm::stop_awaits_in_lane`), so a short run to it repays its entry.
pub(super) fn runs_ahead_in_lane(
    decoded: &[WideInstruction],
    exits: &BitSet,
    cap: usize,
    follows_jumps: bool,
) -> Vec<usize> {
    let next = |pc: usize| match decoded[pc].op() {
        _ if follows_jumps && quench_runtime::staged::jump_family(decoded[pc].op()) => {
            decoded[pc].imm() as usize
        }
        _ => pc + 1,
    };
    let mut runs = vec![0usize; exits.len()];
    for _ in 0..cap {
        let mut changed = false;
        for pc in (0..exits.len()).rev() {
            let run = if quench_runtime::staged::awaits(decoded[pc].op()) {
                cap
            } else if exits.contains(pc) {
                0
            } else {
                (1 + runs.get(next(pc)).copied().unwrap_or(0)).min(cap)
            };
            changed |= run != runs[pc];
            runs[pc] = run;
        }
        if !changed {
            break;
        }
    }
    runs
}

/// Whether the straight-line run from the first instruction, through its unconditional jumps,
/// reaches a `Return` before any record the lane exits at.
pub(super) fn entry_run_returns(decoded: &[WideInstruction], exits: &BitSet) -> bool {
    let mut pc = 0;
    for _ in 0..decoded.len() {
        if pc >= exits.len() || exits.contains(pc) {
            return false;
        }
        match decoded[pc].op() {
            _ if quench_runtime::staged::return_family(decoded[pc].op()) => return true,
            _ if decoded[pc].returns_from_frame() => return true, // fused with its return
            _ if quench_runtime::staged::jump_family(decoded[pc].op()) => {
                pc = decoded[pc].imm() as usize
            }
            _ => pc += 1,
        }
    }
    false
}

pub(super) fn closes_loop(decoded: &[WideInstruction], exits: &BitSet) -> bool {
    decoded.iter().enumerate().any(|(pc, &instruction)| {
        let target = instruction.imm() as usize;
        instruction.op().immediate_role() == ImmediateRole::JumpTarget
            && target <= pc
            && !(target..=pc).any(|index| exits.contains(index))
    })
}

/// The register field of `instruction` that reads `register`, as an
/// accumulator position; `ACC_NONE` when no register field reads it, or more
/// than one does. A register pair's first register is the last resort.
pub(super) fn accumulator_field(instruction: WideInstruction, register: u16) -> u8 {
    let mut fields = InstructionField::ALL.iter().copied().filter(|&field| {
        instruction.op().field_layout(field).reads_register()
            && instruction.field_value(field) == register
    });
    match (fields.next(), fields.next()) {
        (Some(field), None) => field.accumulator(),
        (None, _)
            if instruction.op().immediate_layout() == ImmediateLayout::RegisterPair
                && ImmediateLayout::register_pair(instruction.imm()).0 == register =>
        {
            ACC_PAIR
        }
        _ => ACC_NONE,
    }
}

/// The records of every branch table's entries, whose jump offsets the table reads.
pub(super) fn branch_table_entry_records(instructions: &[WideInstruction]) -> InstructionSet {
    let mut entries = InstructionSet::new(instructions.len());
    for (pc, &instruction) in instructions.iter().enumerate() {
        if quench_runtime::staged::wasm_branch_table(instruction.op()) {
            for entry in quench_runtime::bytecode::branch_table_entries(pc, instruction) {
                entries.insert(entry);
            }
        }
    }
    entries
}

/// The records control enters other than from the record before: jump targets, and the end of
/// a generator's parameter initialization, where its first resumption starts.
pub(super) fn entered_records(
    instructions: &[WideInstruction],
    parameter_end_pc: u32,
) -> InstructionSet {
    let mut targets = InstructionSet::new(instructions.len());
    for instruction in instructions {
        let target = instruction.imm() as usize;
        if instruction.op().immediate_role() == ImmediateRole::JumpTarget
            && target < instructions.len()
        {
            targets.insert(target);
        }
    }
    if parameter_end_pc != 0 {
        targets.insert(parameter_end_pc as usize);
    }
    targets
}
