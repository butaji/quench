//! Jump threading and unrolling: copies of a path to a branch table along a known selector, and unrollable loops.

use super::*;
use quench_runtime::bitset::BitSet;
/// The smallest unroll factor that is worth a loop's copies.
const MIN_UNROLL_FACTOR: usize = 2;

/// Where a threaded copy continues once its path is done.
#[derive(Clone, Copy)]
pub(super) enum ThreadEnd {
    /// The branch table's case for the constant.
    Case(usize),
    /// The successor the constant decided a branch to.
    Exit(usize),
    /// The table at the path's end, run for real: a jump that knows no
    /// selector gets its own copy of the dispatch (`dispatch_path`), so each
    /// case's back edge predicts its own successor.
    Dispatch,
}

/// Bytecodes up to which a compiled Wasm program unrolls its innermost loops. Every function
/// compiles eagerly, and each copy is compiled whether its loop runs or not: in programs of
/// 17K to 70K bytecodes the copies cost more compile time than they saved (TSF's first
/// iteration +6%, gcc-loops +2.5%, HashSet +1.2% per iteration from spills), so only smaller
/// programs pay for them.
const UNROLL_PROGRAM_BYTECODES: usize = 16_384;

/// Whether `program` is small enough to unroll its innermost loops (`UNROLL_PROGRAM_BYTECODES`).
pub(super) fn program_unrolls(program: &ResidualProgram) -> bool {
    // A function whose record has not been read yet (compiled again or decoded on first
    // read) is not counted.
    program
        .functions
        .iter()
        .filter_map(quench_runtime::bytecode::FunctionSlot::record)
        .map(|function| function.code.len())
        .sum::<usize>()
        <= UNROLL_PROGRAM_BYTECODES
}

/// An innermost loop unrolled at its latch: the back edge enters the next of `factor - 1`
/// copies of the body, and the last copy's back edge returns to `header` with the loop's
/// interrupt check (`Emitter::backedge`).
#[derive(Clone, Copy)]
pub(super) struct UnrolledLoop {
    pub(super) header: usize,
    pub(super) factor: usize,
}

/// Whether `op` may sit in an unrolled body: no call, and no operation that calls out to the
/// VM or ends the body other than by a branch out of the loop.
fn unrollable_op(op: Op) -> bool {
    !op.traits()
        .has(quench_runtime::bytecode::Traits::UNROLL_EXCLUDED)
}

/// The innermost loops to unroll, by latch: a back edge from `latch` to `header` whose body
/// `header..=latch` runs straight through but for branches that leave the loop, has no other
/// entry, and fits the budget at least twice.
pub(super) fn unrollable_loops(
    instructions: &[WideInstruction],
    plan: &Plan,
) -> Vec<Option<UnrolledLoop>> {
    let entered = entered_targets(instructions, plan);
    let mut loops = vec![None; instructions.len()];
    for (latch, instruction) in instructions.iter().enumerate() {
        let layout = instruction.op().control_flow_layout();
        if !plan.reachable(latch) || !layout.jumps() {
            continue;
        }
        let header = instruction.jump_target() as usize;
        if header > latch {
            continue;
        }
        let length = latch - header + 1;
        let factor = (UNROLL_BUDGET / length).min(MAX_UNROLL_FACTOR);
        if factor < MIN_UNROLL_FACTOR {
            continue;
        }
        if straight_body(instructions, plan, header, latch)
            && !(header + 1..=latch).any(|pc| entered.contains(pc))
        {
            loops[latch] = Some(UnrolledLoop { header, factor });
        }
    }
    loops
}

/// Per PC (and past the last), whether a reachable jump or branch-table entry leads to it.
fn entered_targets(instructions: &[WideInstruction], plan: &Plan) -> BitSet {
    let mut entered = BitSet::new(instructions.len() + 1);
    for (pc, instruction) in instructions.iter().enumerate() {
        if !plan.reachable(pc) {
            continue;
        }
        match instruction.op().control_flow_layout() {
            ControlFlowLayout::Jump | ControlFlowLayout::ConditionalJump => {
                entered.insert(instruction.jump_target() as usize);
            }
            ControlFlowLayout::BranchTable => {
                for entry in quench_runtime::bytecode::branch_table_entries(pc, *instruction) {
                    entered.insert(instructions[entry].jump_target() as usize);
                }
            }
            _ => {}
        }
    }
    entered
}

/// Whether the body `header..latch` runs straight through: each instruction is unrollable, not a
/// tail call, and falls through or branches out past the latch.
fn straight_body(
    instructions: &[WideInstruction],
    plan: &Plan,
    header: usize,
    latch: usize,
) -> bool {
    (header..latch).all(|pc| {
        let body = instructions[pc];
        plan.reachable(pc)
            && unrollable_op(body.op())
            && !wasm_call_stage::is_tail_call(body)
            && match body.op().control_flow_layout() {
                ControlFlowLayout::Fallthrough => true,
                ControlFlowLayout::ConditionalJump => body.jump_target() as usize > latch,
                _ => false,
            }
    })
}

/// A copy of the instructions from a jump target to a branch table, for a
/// jump that leaves the table's selector holding a known constant: along
/// the copy the selector cannot change, so branches on it are decided and
/// the table becomes a direct jump (jump threading; a state machine's
/// dispatch on the state it just set disappears). The copy repeats each
/// instruction at its own PC and exits only to block leaders.
pub(super) struct Thread {
    pub(super) selector: u16,
    pub(super) value: i32,
    pub(super) path: Vec<usize>,
    pub(super) end: ThreadEnd,
}

/// Whether `instruction` may write `register`; windows and other register
/// groups count as writing every register.
fn writes_register(instruction: WideInstruction, register: u16) -> bool {
    use quench_runtime::bytecode::{FieldLayout, InstructionField};
    InstructionField::ALL.iter().any(|field| {
        let operand = match field {
            InstructionField::A => instruction.a(),
            InstructionField::B => instruction.b(),
            InstructionField::C => instruction.c(),
        };
        match instruction.op().field_layout(*field) {
            FieldLayout::ResultRegister
            | FieldLayout::WriteRegister
            | FieldLayout::ReadWriteRegister => operand == register,
            FieldLayout::RegisterWindowBase
            | FieldLayout::RegisterCount
            | FieldLayout::ConstructArguments
            | FieldLayout::NumericLocalTarget => true,
            _ => false,
        }
    })
}

/// Whether conditional jump `instruction` is taken when `register` holds
/// `value`, if that alone decides it.
pub(super) fn decided_branch(
    instruction: WideInstruction,
    register: u16,
    value: i32,
) -> Option<bool> {
    if instruction.a() != register {
        return None;
    }
    match WasmOperation::of(instruction.op(), instruction.imm())? {
        WasmOperation::Test { nonzero } => Some((value != 0) == nonzero),
        WasmOperation::Binary {
            operator,
            width: Width::I32,
            form: Form::BranchImmediate,
        } => {
            let Right::Constant(right) = Form::BranchImmediate.right(instruction) else {
                return None;
            };
            let (left, right) = (
                ConcreteWasm.constant(Width::I32, i64::from(value)),
                ConcreteWasm.constant(Width::I32, right),
            );
            let holds = integer_binary(&mut ConcreteWasm, operator, Width::I32, left, right);
            holds.ok().map(|holds| holds != 0)
        }
        _ => None,
    }
}

/// The threaded copy from `start` for `selector` holding `value`, when one
/// reaches a branch table on the selector, or a branch the value decides,
/// within the budget.
pub(super) fn thread_path(
    instructions: &[WideInstruction],
    plan: &Plan,
    start: usize,
    selector: u16,
    value: i32,
) -> Option<Thread> {
    let mut path = Vec::new();
    let end = thread_walk(instructions, plan, start, selector, value, &mut path)?;
    Some(Thread {
        selector,
        value,
        path,
        end,
    })
}

/// `thread_path`'s walk from `pc`, the instructions it has passed in `path`.
fn thread_walk(
    instructions: &[WideInstruction],
    plan: &Plan,
    pc: usize,
    selector: u16,
    value: i32,
    path: &mut Vec<usize>,
) -> Option<ThreadEnd> {
    if path.len() == THREAD_BUDGET || !plan.reachable(pc) {
        return None;
    }
    let instruction = *instructions.get(pc)?;
    // A tail call ends its function: a copy cannot continue past it.
    if writes_register(instruction, selector) || wasm_call_stage::is_tail_call(instruction) {
        return None;
    }
    path.push(pc);
    let end = match instruction.op().control_flow_layout() {
        ControlFlowLayout::BranchTable if instruction.a() == selector => {
            return branch_table_end(instructions, pc, instruction, value);
        }
        layout => thread_successor(
            instructions,
            plan,
            (pc, instruction, layout),
            (selector, value),
            path,
        ),
    };
    if end.is_none() {
        path.pop();
    }
    end
}

/// The end of a thread through a `pc` that is not a branch table on the selector: its fall-through, jump or
/// conditional successor.
fn thread_successor(
    instructions: &[WideInstruction],
    plan: &Plan,
    (pc, instruction, layout): (usize, WideInstruction, ControlFlowLayout),
    (selector, value): (u16, i32),
    path: &mut Vec<usize>,
) -> Option<ThreadEnd> {
    match layout {
        ControlFlowLayout::Fallthrough => {
            thread_walk(instructions, plan, pc + 1, selector, value, path)
        }
        ControlFlowLayout::Jump => thread_walk(
            instructions,
            plan,
            instruction.jump_target() as usize,
            selector,
            value,
            path,
        ),
        ControlFlowLayout::ConditionalJump => {
            conditional_end(instructions, plan, pc, instruction, selector, value, path)
        }
        _ => None,
    }
}

/// The end of a threaded copy at the branch table `instruction` at `pc`, on a selector holding
/// `value`: the case it takes, or its default.
fn branch_table_end(
    instructions: &[WideInstruction],
    pc: usize,
    instruction: WideInstruction,
    value: i32,
) -> Option<ThreadEnd> {
    let entries: Vec<usize> = quench_runtime::bytecode::branch_table_entries(pc, instruction)
        .map(|entry| instructions[entry].jump_target() as usize)
        .collect();
    let (default, cases) = entries.split_last()?;
    let case = usize::try_from(value as u32).ok();
    Some(ThreadEnd::Case(
        *case.and_then(|case| cases.get(case)).unwrap_or(default),
    ))
}

/// The end of a threaded copy at the conditional jump `instruction` at `pc`: the branch the value
/// decides, else whichever branch a copy reaches first.
fn conditional_end(
    instructions: &[WideInstruction],
    plan: &Plan,
    pc: usize,
    instruction: WideInstruction,
    selector: u16,
    value: i32,
    path: &mut Vec<usize>,
) -> Option<ThreadEnd> {
    let target = instruction.jump_target() as usize;
    match decided_branch(instruction, selector, value) {
        Some(taken) => {
            let next = if taken { target } else { pc + 1 };
            let length = path.len();
            thread_walk(instructions, plan, next, selector, value, path).or_else(|| {
                path.truncate(length);
                Some(ThreadEnd::Exit(next))
            })
        }
        None => [target, pc + 1].into_iter().find_map(|next| {
            let length = path.len();
            thread_walk(instructions, plan, next, selector, value, path).or_else(|| {
                path.truncate(length);
                None
            })
        }),
    }
}

/// The straight-line copy from jump target `start` to the branch table it
/// reaches, within the threading budget; the table is the path's last
/// instruction.
pub(super) fn dispatch_path(
    instructions: &[WideInstruction],
    plan: &Plan,
    start: usize,
) -> Option<Thread> {
    let mut path = Vec::new();
    let mut pc = start;
    loop {
        if path.len() == THREAD_BUDGET || !plan.reachable(pc) {
            return None;
        }
        let instruction = *instructions.get(pc)?;
        // A tail call ends its function: a copy cannot continue past it.
        if wasm_call_stage::is_tail_call(instruction) {
            return None;
        }
        path.push(pc);
        pc = match instruction.op().control_flow_layout() {
            ControlFlowLayout::Fallthrough => pc + 1,
            ControlFlowLayout::Jump => instruction.jump_target() as usize,
            ControlFlowLayout::BranchTable => {
                // The copy repeats every edge of the table, each a jump with its own moves.
                let edges = quench_runtime::bytecode::branch_table_entries(pc, instruction).count();
                if path.len() - 1 + edges > THREAD_BUDGET {
                    return None;
                }
                return Some(Thread {
                    selector: instruction.a(),
                    value: 0,
                    path,
                    end: ThreadEnd::Dispatch,
                });
            }
            _ => return None,
        };
    }
}

/// Whether a Wasm function is a leaf: every reachable step is arithmetic, control flow, a
/// register, constant or global, or a plain memory access, so it calls no function and re-enters
/// no VM, and its frame is small (`LEAF_REGISTERS`). Its stack use is bounded by that frame and
/// its running time by its loops' back edges, which poll themselves.
pub(super) fn is_leaf(instructions: &[WideInstruction], plan: &Plan, registers: u16) -> bool {
    use quench_runtime::staged::wasm_memory::Memory;
    /// The most registers a leaf's frame holds: a few KiB, well inside the stack budget's margin.
    const LEAF_REGISTERS: u16 = 256;
    registers <= LEAF_REGISTERS
        && instructions.iter().enumerate().all(|(pc, instruction)| {
            !plan.reachable(pc)
                || matches!(
                    Step::of(instruction.op(), instruction.imm()),
                    Some(
                        Step::Numeric(_)
                            | Step::Flow(_)
                            | Step::Instance(_)
                            | Step::Memory(Memory::Load(_) | Memory::Store(_) | Memory::Size)
                    )
                )
        })
}
