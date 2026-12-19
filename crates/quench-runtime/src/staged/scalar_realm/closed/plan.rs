use super::{ClosedProgram, number};
use crate::Value;
use crate::bytecode::for_each_instruction_successor;
use crate::bytecode::{ResidualProgram, WideInstruction};
use crate::staged::{DecodeContext, LoopPhase, Operation};

pub(crate) fn prepare_with_proof(proof: &super::super::ScalarProof) -> Option<ClosedProgram<'_>> {
    let entry = proof.entry_kind();
    let program = proof.program();
    prepare_admitted(program, entry, proof.lua_parser())
}

fn prepare_admitted<'a>(
    program: &'a ResidualProgram,
    entry: crate::staged::scalar_realm::ScalarEntryKind,
    lua_parser: Option<&'static crate::staged::host_rows::NumberParser>,
) -> Option<ClosedProgram<'a>> {
    let rows = rows(program, entry)?;
    if !entry_rows_are_closed(entry, &rows) {
        return None;
    }
    let (lua_constants, lua_parser) = entry_constants(program, entry, lua_parser)?;
    let constants = constants(program);
    let loops = loops(&rows);
    let counted_adds = counted_add_plans(entry, &rows, &lua_constants);
    Some(ClosedProgram {
        program,
        rows,
        constants,
        lua_constants,
        lua_parser,
        loops,
        counted_adds,
    })
}

fn entry_rows_are_closed(
    entry: crate::staged::scalar_realm::ScalarEntryKind,
    rows: &[(WideInstruction, Operation<u64, ()>)],
) -> bool {
    if matches!(
        entry,
        crate::staged::scalar_realm::ScalarEntryKind::Bare { .. }
    ) && !safe_lua_loops(rows)
    {
        return false;
    }
    if matches!(entry, crate::staged::scalar_realm::ScalarEntryKind::Module)
        && !returns_undefined(&rows)
    {
        return false;
    }

    true
}

fn entry_constants(
    program: &ResidualProgram,
    entry: crate::staged::scalar_realm::ScalarEntryKind,
    parser: Option<&'static crate::staged::host_rows::NumberParser>,
) -> Option<(
    Vec<Option<super::exact::ExactNumber>>,
    Option<&'static crate::staged::host_rows::NumberParser>,
)> {
    if matches!(
        entry,
        crate::staged::scalar_realm::ScalarEntryKind::Bare { .. }
    ) {
        Some((exact_constants(program)?, Some(parser?)))
    } else {
        Some((Vec::new(), parser))
    }
}

fn counted_add_plans(
    entry: crate::staged::scalar_realm::ScalarEntryKind,
    rows: &[(WideInstruction, Operation<u64, ()>)],
    constants: &[Option<super::exact::ExactNumber>],
) -> Vec<Option<super::exact::CountedAddPlan>> {
    if matches!(
        entry,
        crate::staged::scalar_realm::ScalarEntryKind::Bare { .. }
    ) {
        counted_adds(rows, constants)
    } else {
        vec![None; rows.len()]
    }
}

fn rows(
    program: &ResidualProgram,
    entry: crate::staged::scalar_realm::ScalarEntryKind,
) -> Option<Vec<(WideInstruction, Operation<u64, ()>)>> {
    let function = program.function(0);
    let constant_at = |index| super::super::transfer::typed_constant(program, index);
    let context = DecodeContext {
        constants: &[],
        constant_at: Some(&constant_at),
        method_sites: &program.method_sites,
    };
    function
        .instructions()
        .map(|instruction| {
            let row = Operation::decode_projected(instruction, context, (|| (), ()), true)?;
            admitted(program, entry, row).then_some((instruction, row))
        })
        .collect()
}

fn constants(program: &ResidualProgram) -> Vec<Value> {
    (0..program.constants.len())
        .map(|index| {
            super::super::transfer::typed_constant(program, index)
                .map_or(Value::UNDEFINED, |c| c.value)
        })
        .collect()
}

fn exact_constants(program: &ResidualProgram) -> Option<Vec<Option<super::exact::ExactNumber>>> {
    program
        .constants
        .iter()
        .map(|constant| match constant {
            crate::bytecode::Constant::Number(value)
            | crate::bytecode::Constant::Float64(value) => {
                Some(Some(super::exact::ExactNumber::Float(*value)))
            }
            crate::bytecode::Constant::ExactInt64(value) => {
                Some(Some(super::exact::ExactNumber::Int(*value)))
            }
            crate::bytecode::Constant::Undefined | crate::bytecode::Constant::Null => Some(None),
            _ => None,
        })
        .collect()
}

fn loops(rows: &[(WideInstruction, Operation<u64, ()>)]) -> Vec<Option<number::RelationalPlan>> {
    let code: Vec<_> = rows.iter().map(|(instruction, _)| *instruction).collect();
    let mut plans = vec![None; rows.len()];
    for latch in 3..rows.len() {
        plan_loop(rows, &code, latch, &mut plans);
    }
    plans
}

fn counted_adds(
    rows: &[(WideInstruction, Operation<u64, ()>)],
    constants: &[Option<super::exact::ExactNumber>],
) -> Vec<Option<super::exact::CountedAddPlan>> {
    (0..rows.len())
        .map(|pc| counted_add_at(rows, constants, pc))
        .collect()
}

fn safe_lua_loops(rows: &[(WideInstruction, Operation<u64, ()>)]) -> bool {
    for (step_pc, (_, row)) in rows.iter().enumerate() {
        let Operation::CountedLoop(step) = row else {
            continue;
        };
        if !matches!(step.phase, LoopPhase::Step { .. }) {
            continue;
        }
        let Some((prep_pc, (_, Operation::CountedLoop(prep)))) = rows[..step_pc].iter().enumerate().rev()
            .find(|(_, (_, candidate))| matches!(candidate, Operation::CountedLoop(edge) if edge.phase == LoopPhase::Prep && edge.window == step.window)) else { return false };
        if prep.target as usize <= step_pc {
            return false;
        }
        if !no_jump_into_loop(rows, prep_pc, step_pc)
            || !no_window_writes(rows, prep_pc, step_pc, step.window)
        {
            return false;
        }
    }
    true
}

fn no_jump_into_loop(
    rows: &[(WideInstruction, Operation<u64, ()>)],
    prep: usize,
    step: usize,
) -> bool {
    rows.iter().enumerate().all(|(source, (instruction, _))| {
        let mut safe = true;
        for_each_instruction_successor(source, *instruction, |target| {
            let enters = target > prep && target <= step;
            let internal = source > prep && source <= step;
            let prep_fallthrough = source == prep && target == prep + 1;
            if enters && !internal && !prep_fallthrough {
                safe = false;
            }
        });
        safe
    })
}

fn no_window_writes(
    rows: &[(WideInstruction, Operation<u64, ()>)],
    prep: usize,
    step: usize,
    window: crate::bytecode::LoopWindow,
) -> bool {
    rows.iter()
        .take(step)
        .skip(prep + 1)
        .all(|(instruction, _)| {
            !instruction
                .written_registers()
                .any(|written| window.registers().contains(&written))
        })
}

fn counted_add_at(
    rows: &[(WideInstruction, Operation<u64, ()>)],
    constants: &[Option<super::exact::ExactNumber>],
    pc: usize,
) -> Option<super::exact::CountedAddPlan> {
    let (step, visible, sum, delta_operand) = counted_add_body(rows, pc)?;
    let delta = exact_delta(delta_operand, constants)?;
    let window = step.window;
    if window.registers().contains(&sum) || window.registers().contains(&visible) {
        return None;
    }
    let add_pc = pc.checked_sub(1)?;
    let (prep_pc, (_, Operation::CountedLoop(prep))) = rows[..add_pc].iter().enumerate().rev().find(|(_, (_, row))| matches!(row, Operation::CountedLoop(edge) if edge.phase == LoopPhase::Prep && edge.window == window))? else { return None };
    let start = exact_register_definition(rows, prep_pc, window.counter(), constants)?;
    let step_value = exact_register_definition(rows, prep_pc, window.step(), constants)?;
    if !matches!(start, super::exact::ExactNumber::Int(n) if (0..=i32::MAX as i64).contains(&n))
        || step_value != super::exact::ExactNumber::Int(1)
        || prep.target as usize <= pc
    {
        return None;
    }
    Some(super::exact::CountedAddPlan {
        window,
        visible,
        sum,
        delta,
    })
}

fn counted_add_body(
    rows: &[(WideInstruction, Operation<u64, ()>)],
    pc: usize,
) -> Option<(
    crate::staged::CountedLoop,
    crate::bytecode::Register,
    crate::bytecode::Register,
    crate::bytecode::Operand,
)> {
    let (instruction, Operation::CountedLoop(step)) = *rows.get(pc)? else {
        return None;
    };
    let LoopPhase::Step { register: visible } = step.phase else {
        return None;
    };
    let add_pc = pc.checked_sub(1)?;
    if instruction.jump_target() as usize != add_pc {
        return None;
    }
    let row = rows[add_pc].1;
    let (sum, delta) = row.additive_recurrence()?;
    let Operation::Number(crate::staged::NumberOperation::Arithmetic(op)) = row else {
        return None;
    };
    (op.mode == crate::staged::ArithmeticMode::Exact
        && op.operation == crate::vm::operations::NumberArithmetic::Add)
        .then_some((step, visible, sum, delta))
}

fn exact_delta(
    operand: crate::bytecode::Operand,
    constants: &[Option<super::exact::ExactNumber>],
) -> Option<i32> {
    let crate::bytecode::OperandRef::Constant(index) = operand.decode()? else {
        return None;
    };
    match constants.get(usize::from(index))?.as_ref()? {
        super::exact::ExactNumber::Int(value) => i32::try_from(*value).ok(),
        _ => None,
    }
}

fn exact_register_definition(
    rows: &[(WideInstruction, Operation<u64, ()>)],
    before: usize,
    register: crate::bytecode::Register,
    constants: &[Option<super::exact::ExactNumber>],
) -> Option<super::exact::ExactNumber> {
    let (pc, (instruction, row)) =
        rows[..before]
            .iter()
            .enumerate()
            .rev()
            .find(|(_, (instruction, _))| {
                instruction
                    .written_registers()
                    .any(|written| written == register)
            })?;
    if rows.iter().enumerate().any(|(source, (edge, row))| {
        source != pc
            && edge.jump_target() as usize > pc
            && matches!(
                row,
                Operation::Jump | Operation::JumpIf { .. } | Operation::CompareJump { .. }
            )
            && edge.jump_target() as usize <= before
    }) {
        return None;
    }
    let Operation::LoadConst { destination, .. } = row else {
        return None;
    };
    (*destination == register)
        .then(|| {
            constants
                .get(instruction.constant_index())
                .copied()
                .flatten()
        })
        .flatten()
}

fn plan_loop(
    rows: &[(WideInstruction, Operation<u64, ()>)],
    code: &[WideInstruction],
    latch: usize,
    plans: &mut [Option<number::RelationalPlan>],
) {
    let (jump, row) = rows[latch];
    if !matches!(row, Operation::Jump) || jump.jump_target() as usize != latch - 3 {
        return;
    }
    let test = rows[latch - 3].0;
    if test.jump_target() as usize <= latch || test.jump_target() as usize > rows.len() {
        return;
    }
    plans[latch] = number::relational_plan(code, latch - 1);
}

fn returns_undefined(rows: &[(WideInstruction, Operation<u64, ()>)]) -> bool {
    rows.iter().enumerate().all(|(pc, (_, row))| {
        let Operation::Return { source } = row else {
            return true;
        };
        let Some((
            _,
            Operation::LoadConst {
                destination,
                constant,
            },
        )) = pc.checked_sub(1).and_then(|previous| rows.get(previous))
        else {
            return false;
        };
        *destination == *source && constant.value.is_undefined() && !jump_targets(rows, pc)
    })
}

fn jump_targets(rows: &[(WideInstruction, Operation<u64, ()>)], target: usize) -> bool {
    rows.iter().enumerate().any(|(pc, (instruction, row))| {
        pc.checked_add(1) != Some(target)
            && matches!(
                row,
                Operation::Jump | Operation::JumpIf { .. } | Operation::CompareJump { .. }
            )
            && instruction.jump_target() as usize == target
    })
}

#[cfg(test)]
mod loop_edge_tests {
    use super::*;
    use crate::bytecode::Op;

    fn code() -> Vec<(WideInstruction, Operation<u64, ()>)> {
        (0..7)
            .map(|_| (WideInstruction::new(Op::Nop, 0, 0, 0, 0), Operation::Nop))
            .collect()
    }

    #[test]
    fn rejects_other_counted_prep_edge_into_loop_body() {
        let mut rows = code();
        rows[6].0 = WideInstruction::new(Op::CountedLoopPrep, 8, 0, 0, 3);
        assert!(!no_jump_into_loop(&rows, 1, 4));
    }

    #[test]
    fn rejects_other_counted_step_edge_into_loop_body() {
        let mut rows = code();
        rows[6].0 = WideInstruction::new(Op::CountedLoopStep, 1, 8, 0, 3);
        assert!(!no_jump_into_loop(&rows, 1, 4));
    }

    #[test]
    fn permits_internal_nested_edges_after_matching_prep() {
        let mut rows = code();
        rows[1].0 = WideInstruction::new(Op::CountedLoopPrep, 8, 0, 0, 5);
        rows[2].0 = WideInstruction::new(Op::JumpFalse, 0, 0, 0, 3);
        rows[4].0 = WideInstruction::new(Op::CountedLoopStep, 1, 8, 0, 2);
        assert!(no_jump_into_loop(&rows, 1, 4));
    }
}

fn admitted(
    program: &ResidualProgram,
    entry: crate::staged::scalar_realm::ScalarEntryKind,
    row: Operation<u64, ()>,
) -> bool {
    if matches!(
        entry,
        crate::staged::scalar_realm::ScalarEntryKind::Bare { .. }
    ) {
        return admitted_exact(row) || admitted_bare(program, row);
    }
    number::admit(row) || admitted_module(program, row)
}

fn admitted_module(program: &ResidualProgram, row: Operation<u64, ()>) -> bool {
    match row {
        Operation::LoadName { atom, receiver, .. } => {
            receiver.is_some_and(|_| program.atoms.get(atom.index()) == Some("Number"))
                || receiver.is_none()
                    && matches!(program.atoms.get(atom.index()), Some("process" | "console"))
        }
        Operation::GetField {
            lookup: crate::staged::FieldLookup::Atom { atom, .. },
            ..
        } => matches!(program.atoms.get(atom.index()), Some("argv" | "log")),
        Operation::ElementRead { .. }
        | Operation::Call(crate::staged::CallOperation::Site(_))
        | Operation::LoadLocalPlain { .. }
        | Operation::StoreLocalPlain { .. } => true,
        _ => false,
    }
}

fn admitted_exact(row: Operation<u64, ()>) -> bool {
    use crate::staged::{ArithmeticMode, NumberOperation};
    match row {
        Operation::Number(NumberOperation::Arithmetic(op)) => {
            op.mode == ArithmeticMode::Exact
                && op.operation == crate::vm::operations::NumberArithmetic::Add
        }
        Operation::Number(NumberOperation::IncDec(_))
        | Operation::CountedLoop(_)
        | Operation::Jump
        | Operation::JumpIf { .. }
        | Operation::Move { .. }
        | Operation::Nop
        | Operation::Return { .. } => true,
        Operation::LoadConst { constant, .. } => {
            constant.value.is_undefined()
                || constant.value.is_null()
                || constant.value.as_number().is_some()
        }
        _ => false,
    }
}

fn admitted_bare(program: &ResidualProgram, row: Operation<u64, ()>) -> bool {
    match row {
        Operation::LoadName {
            atom,
            receiver: None,
            ..
        } => {
            matches!(
                program.atoms.get(atom.index()),
                Some("_G" | "arg" | "tonumber" | "print")
            )
        }
        Operation::GetField {
            lookup: crate::staged::FieldLookup::Atom { atom, .. },
            ..
        } => {
            matches!(
                program.atoms.get(atom.index()),
                Some("arg" | "tonumber" | "print")
            )
        }
        Operation::ElementRead { .. }
        | Operation::Call(crate::staged::CallOperation::Site(_))
        | Operation::LoadEnvLocal { .. }
        | Operation::StoreEnvLocal { .. }
        | Operation::CountedLoop(_) => true,
        _ => false,
    }
}
