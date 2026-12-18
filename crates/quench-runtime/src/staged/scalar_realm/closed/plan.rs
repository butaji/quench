use super::{ClosedProgram, number};
use crate::Value;
use crate::bytecode::{ResidualProgram, WideInstruction};
use crate::staged::{DecodeContext, Operation};

pub(crate) fn prepare_with_proof(proof: &super::super::ScalarProof) -> Option<ClosedProgram<'_>> {
    prepare_admitted(proof.program())
}

fn prepare_admitted(program: &ResidualProgram) -> Option<ClosedProgram<'_>> {
    let rows = rows(program)?;
    if !returns_undefined(&rows) {
        return None;
    }
    let constants = constants(program);
    let loops = loops(&rows);
    Some(ClosedProgram {
        program,
        rows,
        constants,
        loops,
    })
}

fn rows(program: &ResidualProgram) -> Option<Vec<(WideInstruction, Operation<u64, ()>)>> {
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
            let row = Operation::decode_routed(instruction, context)?;
            admitted(program, row).then_some((instruction, row))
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

fn loops(rows: &[(WideInstruction, Operation<u64, ()>)]) -> Vec<Option<number::RelationalPlan>> {
    let code: Vec<_> = rows.iter().map(|(instruction, _)| *instruction).collect();
    let mut plans = vec![None; rows.len()];
    for latch in 3..rows.len() {
        plan_loop(rows, &code, latch, &mut plans);
    }
    plans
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

fn admitted(program: &ResidualProgram, row: Operation<u64, ()>) -> bool {
    if number::admit(row) {
        return true;
    }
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
