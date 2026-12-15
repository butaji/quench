//! dispatch_fast: window and frame specialization.
use super::*;
use super::proof::sites::prove_frame_local;
use super::rewrite::Why;
use quench_runtime::bitset::BitSet;
use crate::dispatch_fast::rewrite;
use super::quickening::{NO_OPERATOR, SiteEdge};

/// An environment-window record's own immediate and the window's register count.
#[inline(always)]
pub(super) fn environment_window_fields(i: &LaneInstruction) -> (usize, Register) {
    let imm = i.imm();
    (
        usize::from(quench_runtime::staged::window_slot(imm)),
        Register::from_raw(quench_runtime::staged::window_base(imm)),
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
    records: &mut [RecordDraft],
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
    for (pc, row, imm) in window_replacements(function, (decoded, records), scoped, counts)? {
        if let Some(row) = row {
            rewrite::draft::<rewrite::Install>(&mut records[pc], row, rewrite::UNCONDITIONAL);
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
    (decoded, records): (&[WideInstruction], &[RecordDraft]),
    scoped: bool,
    counts: Option<u16>,
) -> Option<Vec<(usize, Option<LaneRow>, u32)>> {
    let registers = function.registers;
    let mut replacements = Vec::new();
    for (pc, &instruction) in decoded.iter().enumerate() {
        match window_record(function, instruction) {
            WindowRecord::Keeps => replacements.extend(
                window_count_row(counts, instruction, records[pc].kind())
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
    kind: RowKind,
) -> Option<LaneRow> {
    let local = instruction.immediate_as(ImmediateRole::LocalSlot);
    counts
        .is_some_and(|slot| local == Some(u32::from(slot)))
        .then(|| lane_frame::row_at_flag::<ARGUMENTS_COUNT, FLAG_WINDOW>(kind))
        .flatten()
}

/// Gives each capture record its handler by the capture's depth, which the bytecode fixes. A
/// record past the function's own scope keeps its row: an outer `LoadCapture` reads through the
/// lane's remembered walks (`Reads::of_captures`), an outer `StoreCapture` takes the general step.
/// A depth-0 record is its row read as
/// the zero depth it is (`row_near`).
pub(super) fn specialize_captures(records: &mut [RecordDraft]) {
    for record in records.iter_mut() {
        let own = ImmediateLayout::capture_depth(record.imm()) == 0;
        let kind = record.kind();
        let row: LaneRow = if !own {
            continue;
        } else if let Some(near) =
            row_near::<CAPTURE_READ>(kind).or_else(|| row_near::<CAPTURE_WRITE>(kind))
        {
            // Its own scope's capture: the row reads its depth as the zero it is.
            near
        } else {
            continue;
        };
        rewrite::draft::<rewrite::Install>(record, row, rewrite::UNCONDITIONAL);
    }
}

/// Gives each plain two-operand arithmetic record whose operands are both registers its row at
/// `FLAG_REGISTERS`, which reads them without testing their tags. Runs after the fusion passes, which
/// find the rows by their plain handlers.
pub(super) fn specialize_register_operands(records: &mut [RecordDraft]) {
    for record in records.iter_mut() {
        if !lane_frame::register_operands(record) {
            continue;
        }
        let kind = record.kind();
        let row = lane_frame::registers_row::<{ quench_runtime::bytecode::index::BINARY }>(kind)
            .or_else(|| {
                lane_frame::registers_row::<{ quench_runtime::bytecode::index::NUMERIC_ADD }>(kind)
            })
            .or_else(|| {
                lane_frame::registers_row::<{ quench_runtime::bytecode::index::NUMERIC_MULTIPLY }>(kind)
            });
        if let Some(row) = row {
            let pair = lane_frame::int_pair_row::<{ quench_runtime::bytecode::index::NUMERIC_ADD }>(
                row.kind(),
            )
            .or_else(|| {
                lane_frame::int_pair_row::<{ quench_runtime::bytecode::index::NUMERIC_MULTIPLY }>(
                    row.kind(),
                )
            });
            rewrite::draft::<rewrite::Fuse>(record, pair.unwrap_or(row), rewrite::UNCONDITIONAL);
        }
    }
}

/// Whether `record` (for decoded `instruction`) accesses a frame local slot (`Some(true)` for load,
/// `Some(false)` for store), and whether it came from an `ENV_LOCAL` row rather than plain `LOCAL_*` fallback.
pub(super) fn local_record_kind(record: &RecordDraft, instruction: WideInstruction) -> Option<(bool, bool)> {
    if is_row::<{ quench_runtime::bytecode::index::LOAD_ENV_LOCAL }>(record.kind()) {
        return Some((true, true));
    }
    if is_row::<{ quench_runtime::bytecode::index::STORE_ENV_LOCAL }>(record.kind()) {
        return Some((false, true));
    }
    let row_op = instruction.op() as u16;
    if record.kind() == lane_row!(general_step_in_lane).kind() {
        if row_op == quench_runtime::bytecode::index::LOAD_LOCAL {
            return Some((true, false));
        }
        if row_op == quench_runtime::bytecode::index::STORE_LOCAL {
            return Some((false, false));
        }
    }
    None
}

/// Gives each frame `LoadLocal` record the row of its slot's static binding facts (`quench_runtime::bytecode::index::LOAD_LOCAL`):
/// a slot a mapped `arguments` mirrors, or an environment binding, keeps its row; a `StoreLocal`
/// keeps its row where no dynamic scope or self binding claims it.
pub(super) fn specialize_frame_locals(
    edge: SiteEdge<'_>,
    decoded: &[WideInstruction],
    function: &Function,
    records: &mut [RecordDraft],
) {
    let dynamic_scope = function.has_dynamic_scope_access();
    for (pc, (record, &instruction)) in records.iter_mut().zip(decoded).enumerate() {
        let Some((load, env_row)) = local_record_kind(record, instruction) else {
            continue;
        };
        if keeps_generic_local_row(
            function,
            record.imm() as usize,
            load,
            env_row,
            dynamic_scope,
        ) {
            continue;
        }
        quicken_frame_local(edge, pc, load, record);
    }
}

/// Gives the local record at `pc` its frame row (`frame_local_row`), installed under the leaf of the load or
/// store opcode the row is (`quicken_decoded`).
fn quicken_frame_local(edge: SiteEdge<'_>, pc: usize, load: bool, record: &mut RecordDraft) {
    let op = if load {
        quench_runtime::staged::LOCAL_LOAD_ROW
    } else {
        quench_runtime::staged::LOCAL_STORE_ROW
    };
    if let Some(row) = edge.quicken_decoded(pc, frame_local_row(load), (op, ACC_NONE, NO_OPERATOR)) {
        rewrite::draft::<rewrite::Quicken>(record, row, rewrite::UNCONDITIONAL);
    }
}

/// Whether a local record of `slot` keeps its generic row (`local_record_kind`'s `load` and `env_row`): a frame
/// outside any function nests no binding, a mapped `arguments` or an environment binding claims the slot, and a
/// store keeps its row where a self binding or a dynamic scope may read the slot.
pub(super) fn keeps_generic_local_row(
    function: &Function,
    slot: usize,
    load: bool,
    env_row: bool,
    dynamic_scope: bool,
) -> bool {
    (!env_row && function.parent.is_none())
        || quench_runtime::vm::arguments::mapped_arguments_slot(function, slot).is_some()
        || function.local_slot_uses_environment(slot)
        || (!load && (function.is_self_binding_slot(slot) || (!env_row && dynamic_scope)))
}

/// The generated frame row of a local access: a load of the slot (`quench_runtime::bytecode::index::LOAD_LOCAL`), else its store (`quench_runtime::bytecode::index::STORE_LOCAL`).
pub(super) fn frame_local_row(load: bool) -> LaneRow {
    if load {
        lane_row!(
            generated_row;
            quench_runtime::bytecode::index::LOAD_LOCAL,
            ACC_NONE,
            FLAG_UNREAD, false
        )
    } else {
        lane_row!(
            generated_row;
            quench_runtime::bytecode::index::STORE_LOCAL,
            ACC_NONE,
            FLAG_UNREAD, false
        )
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
    record: &mut RecordDraft,
) {
    let Some(left) = instruction.operand_b().register_index() else {
        return;
    };
    if instruction.numeric_local_target().is_some() {
        return;
    }
    let Some(constant) = right_constant(instruction, constants) else {
        return;
    };
    let Some(handler) = returning_operator_handler(instruction, constant.as_int().is_some()) else {
        return;
    };
    rewrite::draft::<rewrite::Install>(record, handler, rewrite::UNCONDITIONAL);
    record.b = left;
    record.operand = LaneOperand { constant };
}

/// The constant that the right operand of `instruction` names in `constants`, where it is a
/// constant operand.
fn right_constant(instruction: WideInstruction, constants: &[Value]) -> Option<Value> {
    let index = instruction.operand_c().constant_index()?;
    constants.get(usize::from(index)).copied()
}

/// The returning row of the arithmetic or relation operator of `instruction`, for a constant right
/// operand that is an int32 (`int32`) or not.
fn returning_operator_handler(instruction: WideInstruction, int32: bool) -> Option<LaneRow> {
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
            || instruction
                .immediate_as(ImmediateRole::JumpTarget)
                .is_some_and(|target| target as usize <= pc)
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
        instruction
            .immediate_as(ImmediateRole::JumpTarget)
            .is_some_and(|target| {
                let target = target as usize;
                target <= pc && !(target..=pc).any(|index| exits.contains(index))
            })
    })
}

/// The register field of `instruction` that reads `register`, as an
/// accumulator position; `ACC_NONE` when no register field reads it, or more
/// than one does. A register pair's first register is the last resort.
pub(super) fn accumulator_field(instruction: WideInstruction, register: Register) -> u8 {
    let mut fields = InstructionField::ALL.iter().copied().filter(|&field| {
        instruction.op().field_layout(field).reads_register()
            && instruction.field_value(field) == register.raw()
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
        if let Some(target) = instruction
            .immediate_as(ImmediateRole::JumpTarget)
            .filter(|&target| (target as usize) < instructions.len())
        {
            targets.insert(target as usize);
        }
    }
    if parameter_end_pc != 0 {
        targets.insert(parameter_end_pc as usize);
    }
    targets
}
