//! Binding-time reduction of finite scalar control flow, shared by every native tier.
//! A loop with a statically true first test and false post-body test has no backedge.
//! Instructions keep their original unit PCs, origins and recovery homes.

use super::{facts, lane_unit::Unit};
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::staged::{BinaryClass, Operation};
use quench_runtime::vm::operations::{NumberF64Stage, NumberRelation, PartialOrderStage};
use quench_runtime::{
    Value,
    bytecode::{ControlFlowLayout, Operand, OperandKind, ResidualProgram, WideInstruction},
};

#[path = "static_loops/flow.rs"]
mod flow;
#[path = "static_loops/fold.rs"]
mod fold;

use flow::*;
use fold::*;

/// Small functions keep transient register facts on the compiler's stack.
const INLINE_CONSTANT_REGISTERS: usize = 16;

/// One constant row: `None` is dynamic.
type Row = smallvec::SmallVec<[Option<Value>; INLINE_CONSTANT_REGISTERS]>;

/// Constant rows at block heads. An unreached head has no row.
struct Constants {
    heads: Vec<usize>,
    rows: Vec<Option<Row>>,
}

/// Solve a conservative CFG with this latch redirected to its exit. Both arms
/// of every conditional remain reachable. The final first/post tests validate
/// the redirection against every incoming state, including enclosing backedges.
fn constants<'a>(
    program: &'a ResidualProgram,
    unit: &'a Unit,
    instructions: &'a [WideInstruction],
    entry: usize,
    latch: usize,
    exit: usize,
) -> (Constants, ConstantFlow<'a>) {
    let heads = block_heads(instructions, unit, entry, latch);
    let markers = block_markers(unit, &heads);
    let block_of = |pc: usize| heads.binary_search(&pc).ok();
    let (mut ends, mut successors, mut successor_starts, mut frames) = (
        Vec::with_capacity(heads.len()),
        Vec::new(),
        vec![0],
        Vec::with_capacity(heads.len()),
    );
    for (block, &head) in heads.iter().enumerate() {
        let (pc, targets) = block_run(instructions, &heads, head, latch, exit);
        ends.push(pc + 1);
        let first = successors.len();
        for target in targets.into_iter().filter_map(block_of) {
            if !successors[first..].contains(&target) {
                successors.push(target);
            }
        }
        frames.push(markers[block].map(|frame| {
            let alternative =
                unit.frames[frame]
                    .alternative
                    .and_then(block_of)
                    .map(|alternative| {
                        let also_reached = successors[first..].contains(&alternative);
                        if !also_reached {
                            successors.push(alternative);
                        }
                        (alternative, also_reached)
                    });
            (frame, alternative)
        }));
        successor_starts.push(successors.len());
    }
    let mut flow = ConstantFlow {
        program,
        unit,
        instructions,
        registers: usize::from(unit.registers),
        entry: block_of(entry),
        heads: Vec::new(),
        ends,
        successors,
        successor_starts,
        frames,
        input: Row::new(),
        census: None,
    };
    flow.heads = heads;
    let rows = quench_runtime::dataflow::solve(&mut flow);
    (
        Constants {
            heads: flow.heads.clone(),
            rows,
        },
        flow,
    )
}

/// The block heads of a constant flow: the leaders of the instructions in range, with the entry, the
/// latch and its redirect, the frames' alternatives and the unit's markers.
fn block_heads(
    instructions: &[WideInstruction],
    unit: &Unit,
    entry: usize,
    latch: usize,
) -> Vec<usize> {
    let length = instructions.len();
    let mut leaders = super::lane_region::leaders(instructions);
    leaders.insert(entry);
    if let Some(redirected) = instructions.get(latch) {
        leaders.insert(redirected.jump_target() as usize);
        leaders.insert(latch);
    }
    for frame in &unit.frames {
        if let Some(next) = frame.alternative {
            leaders.insert(next);
        }
    }
    for pc in unit.markers.iter().copied() {
        leaders.insert(pc);
    }
    leaders.iter().filter(|&pc| pc < length).collect()
}

/// The frame each block of `heads` carries, by the markers that name a block's head.
fn block_markers(unit: &Unit, heads: &[usize]) -> Vec<Option<usize>> {
    let block_of = |pc: usize| heads.binary_search(&pc).ok();
    let mut markers = vec![None; heads.len()];
    for (frame, pc) in unit.markers.iter().copied().enumerate() {
        if let Some(block) = block_of(pc) {
            markers[block] = Some(frame);
        }
    }
    markers
}

/// Runs the block that starts at `head` to its last instruction: returns that instruction's position
/// and the targets it leaves to (the latch leaves to `exit`).
fn block_run(
    instructions: &[WideInstruction],
    heads: &[usize],
    head: usize,
    latch: usize,
    exit: usize,
) -> (usize, smallvec::SmallVec<[usize; 2]>) {
    let length = instructions.len();
    let block_of = |pc: usize| heads.binary_search(&pc).ok();
    let mut targets = smallvec::SmallVec::<[usize; 2]>::new();
    let mut pc = head;
    loop {
        if pc == latch {
            targets.push(exit);
            break;
        }
        let instruction = instructions[pc];
        if instruction.returns_from_frame() {
            break;
        }
        match instruction.op().control_flow_layout() {
            ControlFlowLayout::Jump => {
                targets.push(instruction.jump_target() as usize);
                break;
            }
            ControlFlowLayout::ConditionalJump => {
                targets.push(instruction.jump_target() as usize);
                targets.push(pc + 1);
                break;
            }
            ControlFlowLayout::Fallthrough => {
                if pc + 1 >= length {
                    break;
                }
                if block_of(pc + 1).is_some() {
                    targets.push(pc + 1);
                    break;
                }
                pc += 1;
            }
            _ => break,
        }
    }
    (pc, targets)
}

/// No latch: the whole unit's own control flow (`static_rows`).
const NO_LATCH: usize = usize::MAX;

/// Whether `instruction` computes only from Static inputs under `values`: a foldable Number
/// operation or step whose operands are all known, or a branch whose test is known. Constant
/// loads and moves only place a Static value in its home, so they are not computations.
// HAND-WRITTEN [Operation CompareJump; Operation JumpIf; Operation Number; dispatches per opcode or row]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
fn static_input_row(
    program: &ResidualProgram,
    values: &[Option<Value>],
    instruction: WideInstruction,
) -> bool {
    match Operation::<u64, ()>::of(instruction) {
        Some(Operation::CompareJump { .. }) => test(program, values, instruction).is_some(),
        Some(Operation::JumpIf { .. }) => values
            .get(usize::from(instruction.register_a()))
            .copied()
            .flatten()
            .is_some(),
        Some(Operation::Number(quench_runtime::staged::NumberOperation::IncDec { .. })) => {
            scalar_body(program, instruction)
                && values
                    .get(usize::from(instruction.register_b()))
                    .copied()
                    .flatten()
                    .is_some()
        }
        _ => {
            super::meaning_compiled::is_numeric_binary(instruction)
                && scalar_body(program, instruction)
                && operand(program, values, instruction.operand_b()).is_some()
                && operand(program, values, instruction.operand_c()).is_some()
        }
    }
}

/// The loops of `instructions` in the shape `specialize` rotates: a backward `Jump` at the latch to
/// a header `CompareJump` that leaves past the latch. Each as (header, latch, exit).
// HAND-WRITTEN [Operation CompareJump; Operation Jump; dispatches per opcode or row]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
fn rotated_loops(
    instructions: &[WideInstruction],
) -> impl Iterator<Item = (usize, usize, usize)> + '_ {
    instructions
        .iter()
        .copied()
        .enumerate()
        .filter_map(move |(latch, instruction)| {
            if !matches!(Operation::<u64, ()>::of(instruction), Some(Operation::Jump))
                || instruction.result_flags() != 0
            {
                return None;
            }
            let header = instruction.jump_target() as usize;
            let condition = *instructions.get(header).filter(|_| header < latch)?;
            if !matches!(
                Operation::<u64, ()>::of(condition),
                Some(Operation::CompareJump { .. })
            ) {
                return None;
            }
            let exit = condition.jump_target() as usize;
            (exit > latch).then_some((header, latch, exit))
        })
}

/// Whether the loop at (header, latch) runs a trip count the static input fixes: its test compares
/// a counter and a bound that enter it known, the body steps the counter by a constant
/// (`IncDec` on itself) once, and writes neither otherwise. Its test then computes, at every
/// iteration, what the plan already knew.
fn static_trip(
    program: &ResidualProgram,
    unit: &Unit,
    entry: usize,
    (header, latch, exit): (usize, usize, usize),
) -> bool {
    let instructions = &unit.instructions;
    let condition = instructions[header];
    let (known, _) = constants(program, unit, instructions, entry, latch, exit);
    let Some(row) = known.at(header) else {
        return false;
    };
    let counter = condition.operand_b().register_index();
    let bound = condition.operand_c().register_index();
    if test(program, row, condition).is_none() {
        return false;
    }
    let Some(step) = counter_step(&instructions[header + 1..latch], counter, bound) else {
        return false;
    };
    within_unroll(program, row, condition, counter, step)
}

/// The constant step the body gives `counter`: its one `IncDec` on itself, with the bound and
/// the counter written nowhere else. `None` when the body writes either otherwise, or steps
/// the counter in no constant way.
// HAND-WRITTEN [Operation Number]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
fn counter_step(body: &[WideInstruction], counter: Option<u16>, bound: Option<u16>) -> Option<f64> {
    let mut step = None;
    for instruction in body.iter().copied() {
        for written in super::lane_region::writes(instruction) {
            let stepping = Some(written) == counter
                && instruction.register_b() == written
                && step.is_none()
                && matches!(
                    Operation::<u64, ()>::of(instruction),
                    Some(Operation::Number(
                        quench_runtime::staged::NumberOperation::IncDec { .. }
                    ))
                );
            if stepping {
                step = instruction
                    .boolean_flag()
                    .map(|decrement| if decrement { -1.0 } else { 1.0 });
            } else if Some(written) == counter || Some(written) == bound {
                return None;
            }
        }
    }
    step
}

/// The most trips a specializer runs out whole (Termination: past it the loop stays residual,
/// its test a dynamic row): a loop the static input fixes at this many or fewer has no test left.
const UNROLL_TRIPS: usize = 8;

/// Whether the loop testing `condition` under `row`, its `counter` stepped by `step`, stops
/// within `UNROLL_TRIPS` trips.
fn within_unroll(
    program: &ResidualProgram,
    row: &[Option<Value>],
    condition: WideInstruction,
    counter: Option<u16>,
    step: f64,
) -> bool {
    let (Some(counter), mut values) = (counter, row.to_vec()) else {
        return false;
    };
    for _ in 0..=UNROLL_TRIPS {
        match test(program, &values, condition) {
            Some(false) => return true,
            Some(true) => {}
            None => return false,
        }
        let next = values
            .get(usize::from(counter))
            .copied()
            .flatten()
            .and_then(Value::as_number)
            .map(|value| Value::number(value + step));
        values[usize::from(counter)] = next;
    }
    false
}

/// The Jones census of a residual `unit` entered at `entry` (user rule, 2026-11-29: no residual
/// operation may compute something determined by the static input): the computations whose every
/// input the constant flow proves Static, which a Jones-optimal specializer would have folded.
pub(crate) fn static_rows(
    program: &ResidualProgram,
    unit: &Unit,
    entry: usize,
) -> (Vec<usize>, Vec<usize>) {
    let trips = rotated_loops(&unit.instructions)
        .filter(|&shape| static_trip(program, unit, entry, shape))
        .map(|(header, ..)| header)
        .collect();
    (static_computations(program, unit, entry), trips)
}

/// `static_rows`' straight computations: rows the constant flow proves Static-only.
fn static_computations(program: &ResidualProgram, unit: &Unit, entry: usize) -> Vec<usize> {
    census(program, unit, &unit.instructions, entry)
        .into_iter()
        .map(|(pc, _)| pc)
        .collect()
}

/// The rows of `instructions` whose inputs are all Static, ascending, each with its decided outcome
/// where it is a `CompareJump` (whether its test holds).
fn census(
    program: &ResidualProgram,
    unit: &Unit,
    instructions: &[WideInstruction],
    entry: usize,
) -> Vec<(usize, Option<bool>)> {
    let (known, mut flow) = constants(program, unit, instructions, entry, NO_LATCH, NO_LATCH);
    flow.census = Some(Vec::new());
    for (block, row) in known.rows.iter().enumerate() {
        if let Some(row) = row {
            quench_runtime::dataflow::Dataflow::transfer(&mut flow, block, row);
        }
    }
    let mut rows = flow.census.take().unwrap_or_default();
    rows.sort_unstable_by_key(|(pc, _)| *pc);
    rows.dedup_by_key(|(pc, _)| *pc);
    rows
}

/// A `CompareJump`'s outcome under `values`, where the flow knows it.
// HAND-WRITTEN [Operation CompareJump; dispatches per opcode or row]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
fn decided_test(
    program: &ResidualProgram,
    values: &[Option<Value>],
    instruction: WideInstruction,
) -> Option<bool> {
    matches!(Operation::<u64, ()>::of(instruction), Some(Operation::CompareJump { .. }) if instruction.result_flags() == 0)
        .then(|| test(program, values, instruction)).flatten()
}

// HAND-WRITTEN [Operation CompareJump; Operation Jump; dispatches per opcode or row]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
pub(crate) fn specialize(
    program: &ResidualProgram,
    unit: &Unit,
    entry: usize,
) -> Option<Vec<WideInstruction>> {
    let mut residual: Option<Vec<WideInstruction>> = None;
    for (latch, instruction) in unit.instructions.iter().copied().enumerate() {
        if !matches!(Operation::<u64, ()>::of(instruction), Some(Operation::Jump))
            || instruction.result_flags() != 0
        {
            continue;
        }
        let header = instruction.jump_target() as usize;
        if header >= latch {
            continue;
        }
        let instructions = residual.as_deref().unwrap_or(&unit.instructions);
        let condition = instructions[header];
        if !matches!(
            Operation::<u64, ()>::of(condition),
            Some(Operation::CompareJump { .. })
        ) || condition.result_flags() != 0
        {
            continue;
        }
        let exit = condition.jump_target() as usize;
        if !loop_shape_admitted(program, unit, instructions, (header, latch), exit) {
            continue;
        }
        let (known, _) = constants(program, unit, instructions, entry, latch, exit);
        if !loop_test_decided(program, &known, condition, (header, latch)) {
            continue;
        }
        let residual = residual.get_or_insert_with(|| unit.instructions.clone());
        residual[header] = super::meaning_compiled::nop_record();
        residual[latch] = super::meaning_compiled::jump_record(exit as u32);
    }
    fold_static_tests(program, unit, entry, residual)
}

/// Rule (1), fact elimination, on branches: a test whose operands the constant flow proves
/// Static at every path to it is decided by the plan, so the residual takes its arm directly
/// (a rotated loop's pre-test of constant bounds, `for (i = 0; i < 6511; i++)`).
fn fold_static_tests(
    program: &ResidualProgram,
    unit: &Unit,
    entry: usize,
    residual: Option<Vec<WideInstruction>>,
) -> Option<Vec<WideInstruction>> {
    let instructions = residual.as_deref().unwrap_or(&unit.instructions);
    let decided: Vec<(usize, Option<u32>)> = census(program, unit, instructions, entry)
        .into_iter()
        .filter_map(|(pc, outcome)| Some((pc, (!outcome?).then(|| instructions[pc].jump_target()))))
        .collect();
    if decided.is_empty() {
        return residual;
    }
    let mut residual = residual.unwrap_or_else(|| unit.instructions.clone());
    for (pc, target) in decided {
        residual[pc] = target.map_or_else(
            super::meaning_compiled::nop_record,
            super::meaning_compiled::jump_record,
        );
    }
    Some(residual)
}

#[cfg(test)]
#[path = "static_loops/tests.rs"]
mod tests;
