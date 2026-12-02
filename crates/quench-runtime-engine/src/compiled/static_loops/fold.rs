use super::*;

pub(super) fn operand(
    program: &ResidualProgram,
    values: &[Option<Value>],
    operand: Operand,
) -> Option<Value> {
    match operand.kind()? {
        OperandKind::Constant => {
            facts::immediate(program.constants.get(usize::from(operand.payload()))?)
        }
        OperandKind::Register => values
            .get(usize::from(operand.payload()))
            .copied()
            .flatten(),
        _ => None,
    }
}

/// Static evaluation uses the interpreter's Number denotations. Unknown operands
/// remain dynamic; no guest conversion or effect is executed by the compiler.
// HAND-WRITTEN [Operation LoadLocalChecked; Operation LoadLocalPlain; dispatches per opcode or row]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
pub(super) fn scalar(
    program: &ResidualProgram,
    values: &mut [Option<Value>],
    instruction: WideInstruction,
) {
    if !scalar_body(program, instruction) {
        if matches!(
            Operation::<u64, ()>::of(instruction),
            Some(Operation::LoadLocalPlain { .. } | Operation::LoadLocalChecked { .. })
        ) && instruction.numeric_local_target().is_none()
        {
            // Reading a guest local defines its result without changing other
            // register homes. Its contents remain dynamic, including TDZ exits.
            for register in super::super::lane_region::writes(instruction) {
                values[usize::from(register)] = None;
            }
        } else if !Operation::<u64, ()>::is_nop(instruction)
            && !instruction.op().control_flow_layout().jumps()
        {
            values.fill(None);
        }
        return;
    }
    let value = scalar_value(program, values, instruction);
    for register in super::super::lane_region::writes(instruction) {
        values[usize::from(register)] = if register == instruction.result_register() {
            value
        } else {
            None
        };
    }
}

/// The value a numeric record of the static tier computes from `values`, or `None` where it stays dynamic.
// HAND-WRITTEN [Operation Move; Operation Number; dispatches per opcode or row]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
pub(super) fn scalar_value(
    program: &ResidualProgram,
    values: &mut [Option<Value>],
    instruction: WideInstruction,
) -> Option<Value> {
    let decoded = super::super::decoded(instruction);
    match () {
        _ if quench_runtime::staged::Operation::<(), ()>::decode_constant_load(instruction)
            .is_some() =>
        {
            program
                .constants
                .get(instruction.constant_index())
                .and_then(facts::immediate)
        }
        _ if matches!(
            decoded,
            Some(quench_runtime::staged::Operation::Move { .. })
        ) =>
        {
            values
                .get(usize::from(instruction.register_b()))
                .copied()
                .flatten()
        }
        _ if matches!(
            decoded,
            Some(quench_runtime::staged::Operation::Number(
                quench_runtime::staged::NumberOperation::IncDec { .. }
            ))
        ) =>
        {
            values
                .get(usize::from(instruction.register_b()))
                .copied()
                .flatten()
                .and_then(Value::as_number)
                .zip(instruction.boolean_flag())
                .map(|(value, decrement)| {
                    Value::number(if decrement { value - 1.0 } else { value + 1.0 })
                })
        }
        _ if super::super::meaning_compiled::is_numeric_binary(instruction)
            && instruction.numeric_local_target().is_none() =>
        {
            let inputs = operand(program, values, instruction.operand_b())
                .and_then(Value::as_number)
                .zip(operand(program, values, instruction.operand_c()).and_then(Value::as_number));
            inputs.and_then(|(left, right)| {
                match BinaryClass::of_operator(instruction.binary_operator()) {
                    BinaryClass::Arithmetic(operation) => Some(Value::number(operation.apply(
                        &mut NumberF64Stage,
                        left,
                        right,
                    ))),
                    BinaryClass::Bitwise(operation) => {
                        Some(quench_runtime::vm::operations::number_bitwise_result(
                            operation,
                            quench_runtime::value::number_to_i32(left),
                            quench_runtime::value::number_to_i32(right),
                        ))
                    }
                    BinaryClass::Relation(operation) => Some(Value::boolean(operation.apply(
                        &mut PartialOrderStage,
                        left,
                        right,
                    ))),
                    BinaryClass::Remainder | BinaryClass::Other => None,
                }
            })
        }
        _ => None,
    }
}

// HAND-WRITTEN [Operation Move; Operation Number; dispatches per opcode or row]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
pub(super) fn scalar_body(_program: &ResidualProgram, instruction: WideInstruction) -> bool {
    instruction.result_flags() == 0
        && instruction.numeric_local_target().is_none()
        && (quench_runtime::staged::Operation::<(), ()>::decode_constant_load(instruction)
            .is_some()
            || matches!(
                crate::compiled::decoded(instruction),
                Some(quench_runtime::staged::Operation::Move { .. })
            )
            || matches!(
                crate::compiled::decoded(instruction),
                Some(quench_runtime::staged::Operation::Number(
                    quench_runtime::staged::NumberOperation::IncDec { .. }
                ))
            )
            || (super::super::meaning_compiled::is_numeric_binary(instruction)
                && !matches!(
                    BinaryClass::of_operator(instruction.binary_operator()),
                    BinaryClass::Remainder | BinaryClass::Other
                )))
}

pub(super) fn test(
    program: &ResidualProgram,
    values: &[Option<Value>],
    instruction: WideInstruction,
) -> Option<bool> {
    let relation = NumberRelation::from_operator(instruction.binary_operator_field())?;
    let left = operand(program, values, instruction.operand_b())?.as_number()?;
    let right = operand(program, values, instruction.operand_c())?.as_number()?;
    Some(relation.apply(&mut PartialOrderStage, left, right))
}
