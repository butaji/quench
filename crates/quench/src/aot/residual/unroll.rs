//! A counted loop whose trip count is static unrolls into copies of its body: static control unfolds (Futamura/Ershov).
//! The loop is `head: if !(counter OP bound) goto exit; body; latch: goto head`. Its body branches only forward, inside
//! itself, and changes the counter by one `IncDec` that every path through it makes. The entry value of the counter and
//! the bound are static when the straight-line code before the head computes them from constants and from the argument
//! count of a copy of one count (`Shape::argc`). Each copy sets the counter to its iteration's value first
//! (`constant_load`), so every read of the counter in that copy is a constant there: an `ArgumentGet` at one takes
//! exactly that argument's kind. Every fact is proven or the loop stays. The copies are capped (`RESIDUAL_UNROLL_TRIPS`,
//! `RESIDUAL_UNROLL_INSTRUCTIONS`), so code size is bounded.
use super::bodies::{ProgramPc, is_literal, retargeted};
use super::kinds::{self, Val};
use oxc_ast::ast::BinaryOperator as B;
use quench_runtime::bytecode::unfold::constant_load;
use quench_runtime::bytecode::{
    Operand, OperandKind, Register, ResidualProgram, WideInstruction,
    for_each_instruction_successor,
};
use quench_runtime::staged::meaning::performed;
use quench_runtime::staged::meaning_facts::copied_register;
use quench_runtime::staged::meaning_facts::is_binary_instruction;
use quench_runtime::staged::meaning_residual::{
    is_arguments_length_opcode, is_inc_dec_opcode, is_jump_binary_false_opcode, is_jump_opcode,
    is_load_const_opcode, is_make_closure_opcode,
};
use quench_runtime::vm::tier_policy::{
    RESIDUAL_UNROLL_INSTRUCTIONS, RESIDUAL_UNROLL_LOOPS, RESIDUAL_UNROLL_TRIPS,
};

/// What the unroll knows of a function: its register count, the argument count its calls all pass (`None` where they
/// pass several, or none is known), and whether it has handlers (its pcs are its handlers' ranges, which an unroll moves).
#[derive(Clone, Copy)]
pub(super) struct Shape {
    pub(super) registers: u16,
    pub(super) argc: Option<u16>,
    pub(super) guarded: bool,
}

/// The counter of an unrolled loop and the values it takes at the start of each iteration.
struct Plan {
    counter: Register,
    values: Vec<i64>,
}

type Code = (Vec<WideInstruction>, Vec<ProgramPc>);

/// `code` with each loop whose trip count is static unrolled, its sites following; `None` where no loop unrolls.
pub(super) fn unrolled(
    program: &mut ResidualProgram,
    code: &[WideInstruction],
    sites: &[ProgramPc],
    shape: Shape,
) -> Option<Code> {
    let mut current: Code = (code.to_vec(), sites.to_vec());
    let mut any = false;
    for _ in 0..RESIDUAL_UNROLL_LOOPS {
        let Some(next) = unroll_once(program, &current, shape) else {
            break;
        };
        current = next;
        any = true;
    }
    any.then_some(current)
}

/// The code with the last loop that unrolls replaced by its copies.
fn unroll_once(program: &mut ResidualProgram, (code, sites): &Code, shape: Shape) -> Option<Code> {
    let sources = sources_of(code);
    (0..code.len()).rev().find_map(|latch| {
        let head = back_edge(code, latch)?;
        unroll_loop(program, (code, sites), (&sources, shape), (head, latch))
    })
}

/// For each pc, the pcs that jump to it other than by falling through from the one before it.
fn sources_of(code: &[WideInstruction]) -> Vec<Vec<usize>> {
    let mut sources = vec![Vec::new(); code.len() + 1];
    for (pc, instruction) in code.iter().enumerate() {
        for target in successors(pc, *instruction)
            .into_iter()
            .filter(|target| *target != pc + 1)
        {
            if let Some(list) = sources.get_mut(target) {
                list.push(pc);
            }
        }
    }
    sources
}

/// The head of the loop `latch` closes: an unconditional jump back to an earlier pc.
fn back_edge(code: &[WideInstruction], latch: usize) -> Option<usize> {
    let instruction = code[latch];
    if !is_jump_opcode(instruction) {
        return None;
    }
    let head = usize::try_from(instruction.jump_target()).ok()?;
    (head < latch).then_some(head)
}

/// `code` with the loop `head..=latch` replaced by its copies, `None` where the loop does not unroll.
fn unroll_loop(
    program: &mut ResidualProgram,
    (code, sites): (&[WideInstruction], &[ProgramPc]),
    (sources, shape): (&[Vec<usize>], Shape),
    (head, latch): (usize, usize),
) -> Option<Code> {
    if !enters_at_head(sources, (head, latch)) {
        return None;
    }
    let plan = plan(program, code, (sources, shape), (head, latch))?;
    let block = copies(program, (code, sites), &plan, (head, latch))?;
    Some(splice(code, sites, block, (head, latch)))
}

/// The copies of the body, one per trip: each sets the counter to its value, then runs the body with its branches
/// moved to the copy's own pcs (`start + pc`, `start` the copy's place in the block).
fn copies(
    program: &mut ResidualProgram,
    (code, sites): (&[WideInstruction], &[ProgramPc]),
    plan: &Plan,
    (head, latch): (usize, usize),
) -> Option<Vec<(WideInstruction, ProgramPc)>> {
    let body = &code[head + 1..latch];
    let mut block: Vec<(WideInstruction, ProgramPc)> = Vec::new();
    for value in &plan.values {
        let constant = program.number_constant(*value as f64)?;
        let start = block.len();
        block.push((constant_load(plan.counter, constant), sites[head]));
        let inner = |target: u32| (start + target as usize) as u32;
        block.extend(
            body.iter()
                .zip(&sites[head + 1..latch])
                .map(|(instruction, site)| (retargeted(*instruction, &inner), *site)),
        );
    }
    Some(block)
}

/// `code` with the loop `head..=latch` replaced by `block`, the instructions after it and the jumps to them moved.
fn splice(
    code: &[WideInstruction],
    sites: &[ProgramPc],
    block: Vec<(WideInstruction, ProgramPc)>,
    (head, latch): (usize, usize),
) -> Code {
    let removed = latch - head + 1;
    let added = block.len();
    let map = |target: u32| -> u32 {
        let target = target as usize;
        if target < head {
            target as u32
        } else if target <= latch {
            head as u32
        } else {
            (target + added - removed) as u32
        }
    };
    let mut out: Vec<(WideInstruction, ProgramPc)> = Vec::with_capacity(code.len() + added);
    for (pc, (instruction, site)) in code.iter().zip(sites).enumerate() {
        if pc == head {
            out.extend(block.iter().copied());
        } else if pc < head || pc > latch {
            out.push((retargeted(*instruction, &map), *site));
        }
    }
    out.into_iter().unzip()
}

/// Whether control enters `head..=latch` only at the head, from the code before it or from the latch.
fn enters_at_head(sources: &[Vec<usize>], (head, latch): (usize, usize)) -> bool {
    let inside = (head + 1..=latch).all(|pc| {
        sources[pc]
            .iter()
            .all(|source| *source > head && *source < pc)
    });
    let entered = sources[head].iter().all(|source| *source == latch);
    inside && entered
}

/// The loop's counter plan: a test that exits when false, a body the counter steps once through, a static start and
/// bound, and the trip values (`None` where any of that is not proven).
fn plan(
    program: &ResidualProgram,
    code: &[WideInstruction],
    (sources, shape): (&[Vec<usize>], Shape),
    (head, latch): (usize, usize),
) -> Option<Plan> {
    let test = code[head];
    if !is_jump_binary_false_opcode(test) || shape.guarded {
        return None;
    }
    let exit = usize::try_from(test.jump_target()).ok()?;
    if exit != latch + 1 {
        return None;
    }
    let holds = comparison(test.binary_operator_field())?;
    let counter = test.operand_b().register_index()?;
    let body = &code[head + 1..latch];
    let (at, step) = induction(body, counter)?;
    let plain = body.iter().enumerate().all(|(offset, instruction)| {
        !is_make_closure_opcode(*instruction)
            && !is_literal(*instruction)
            && forward(code, latch, (head + 1 + offset, head + 1 + at))
    });
    if !plain {
        return None;
    }
    let regs = entry_registers(program, code, (sources, shape), (head, latch))?;
    let start = regs.get(usize::from(counter)).copied().flatten()?;
    let bound = match test.operand_c().register_index() {
        Some(register) if writes(body).contains(&register) => return None,
        Some(register) => regs.get(usize::from(register)).copied().flatten()?,
        None => operand_value(program, &regs, test.operand_c())?,
    };
    let values = trips(start, step, bound, holds)?;
    (values.len() * (body.len() + 1) <= RESIDUAL_UNROLL_INSTRUCTIONS)
        .then_some(Plan { counter, values })
}

/// The registers at the head, from the straight-line code that leads to it from its last entry point (a pc control
/// enters from elsewhere than the one before it starts the run; none is known there).
fn entry_registers(
    program: &ResidualProgram,
    code: &[WideInstruction],
    (sources, shape): (&[Vec<usize>], Shape),
    (head, latch): (usize, usize),
) -> Option<Vec<Option<i64>>> {
    let start = (1..=head)
        .rev()
        .find(|target| {
            sources[*target]
                .iter()
                .any(|source| !(*target == head && *source == latch))
        })
        .unwrap_or(0);
    let straight = (start..head).all(|pc| successors(pc, code[pc]) == [pc + 1]);
    if !straight {
        return None;
    }
    let mut regs = vec![None; usize::from(shape.registers)];
    for instruction in &code[start..head] {
        evaluate(program, shape, &mut regs, *instruction);
    }
    Some(regs)
}

/// Whether the body instruction at `pc` reaches only later pcs up to the latch, and no jump from before the step at
/// `step` lands past it: so every path through the body makes that step.
fn forward(code: &[WideInstruction], latch: usize, (pc, step): (usize, usize)) -> bool {
    let next = successors(pc, code[pc]);
    !next.is_empty()
        && next.iter().all(|target| *target > pc && *target <= latch)
        && next.iter().all(|target| !(pc < step && *target > step))
}

/// The offset and step of the one `IncDec` the body makes of `counter`, `+1` or `-1`.
fn induction(body: &[WideInstruction], counter: Register) -> Option<(usize, i64)> {
    let mut steps = body
        .iter()
        .enumerate()
        .filter(|(_, instruction)| instruction.written_registers().any(|r| r == counter));
    let (at, step) = steps.next()?;
    if steps.next().is_some()
        || !is_inc_dec_opcode(*step)
        || step.register_b() != counter
        || step.result_register() != counter
    {
        return None;
    }
    Some((at, if step.boolean_flag()? { -1 } else { 1 }))
}

/// The registers `body` writes.
fn writes(body: &[WideInstruction]) -> Vec<Register> {
    body.iter()
        .flat_map(|instruction| instruction.written_registers())
        .collect()
}

/// The values the counter takes while `holds(counter, bound)`: `start`, `start + step`, and so on, at most `RESIDUAL_UNROLL_TRIPS`.
fn trips(start: i64, step: i64, bound: i64, holds: fn(i64, i64) -> bool) -> Option<Vec<i64>> {
    let mut values = Vec::new();
    let mut at = start;
    while holds(at, bound) {
        if values.len() == RESIDUAL_UNROLL_TRIPS {
            return None;
        }
        values.push(at);
        at += step;
    }
    Some(values)
}

/// The comparison a loop's test holds the counter to the bound by (`counter OP bound`, the loop continues while it holds).
fn comparison(operator: u32) -> Option<fn(i64, i64) -> bool> {
    let holds: [(B, fn(i64, i64) -> bool); 4] = [
        (B::LessThan, |a, b| a < b),
        (B::LessEqualThan, |a, b| a <= b),
        (B::GreaterThan, |a, b| a > b),
        (B::GreaterEqualThan, |a, b| a >= b),
    ];
    holds
        .iter()
        .find(|(op, _)| *op as u32 == operator)
        .map(|(_, holds)| *holds)
}

/// The pcs control may go to after `instruction` at `pc`.
fn successors(pc: usize, instruction: WideInstruction) -> Vec<usize> {
    let mut out = Vec::new();
    for_each_instruction_successor(pc, instruction, |target| out.push(target));
    out
}

/// The value `instruction`'s register or constant operand holds in `regs`, if it is a known int.
fn operand_value(program: &ResidualProgram, regs: &[Option<i64>], operand: Operand) -> Option<i64> {
    match operand.register_index() {
        Some(register) => regs.get(usize::from(register)).copied().flatten(),
        None if operand.kind() == Some(OperandKind::Constant) => {
            integer_constant(program, usize::from(operand.payload()))
        }
        None => None,
    }
}

/// The int program constant `index` holds, if it holds one.
fn integer_constant(program: &ResidualProgram, index: usize) -> Option<i64> {
    match kinds::constant(program, index) {
        Val::Int(range) if range.min == range.max => Some(range.min),
        _ => None,
    }
}

/// Runs `instruction` over the known int registers `regs`: a constant, the argument count, a copy or an int sum or
/// difference is known; any other write forgets the register it writes.
fn evaluate(
    program: &ResidualProgram,
    shape: Shape,
    regs: &mut [Option<i64>],
    instruction: WideInstruction,
) {
    let value = if is_load_const_opcode(instruction) {
        integer_constant(program, instruction.constant_index())
    } else if is_arguments_length_opcode(instruction) {
        shape.argc.map(i64::from)
    } else if let Some(source) = copied_register(performed(instruction).as_ref()) {
        operand_value(program, regs, Operand::register(source))
    } else if is_binary_instruction(instruction) {
        binary_value(program, regs, instruction)
    } else {
        None
    };
    let written: Vec<Register> = instruction.written_registers().collect();
    for register in &written {
        if let Some(slot) = regs.get_mut(usize::from(*register)) {
            *slot = None;
        }
    }
    if let [result] = written[..] {
        if let Some(slot) = regs.get_mut(usize::from(result)) {
            *slot = value;
        }
    }
}

/// The int sum or difference a binary instruction computes from known operands, within int32.
fn binary_value(
    program: &ResidualProgram,
    regs: &[Option<i64>],
    instruction: WideInstruction,
) -> Option<i64> {
    let left = operand_value(program, regs, instruction.operand_b())?;
    let right = operand_value(program, regs, instruction.operand_c())?;
    let operator = instruction.binary_operator();
    let value = if operator == B::Addition as u32 {
        left + right
    } else if operator == B::Subtraction as u32 {
        left - right
    } else {
        return None;
    };
    i32::try_from(value).ok().map(i64::from)
}
