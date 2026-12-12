//! Lane helper records of the compiled tiers: the native lane helpers' signature and the nullish comparison they fold.

use super::*;

#[derive(Clone, Copy)]
pub(crate) struct NullishComparison {
    pub(super) source: Register,
    pub(super) negated: bool,
}

/// Resolve the constant operand and equality denotation before execution.
pub(crate) fn nullish_comparison(
    constants: &[quench_runtime::bytecode::Constant],
    instruction: WideInstruction,
    register_type: impl Fn(Register) -> typed_ir::Type,
) -> Option<NullishComparison> {
    if !meaning_compiled::is_jump_binary_false(instruction) {
        return None;
    }
    let nullish = |operand: Operand| {
        let ty = facts::operand_type(constants, operand, &register_type);
        ty == typed_ir::Type::language(quench_runtime::ValueType::Null)
            || ty == typed_ir::Type::language(quench_runtime::ValueType::Undefined)
    };
    let (left, right) = (instruction.operand_b(), instruction.operand_c());
    let source = if nullish(left) {
        right.register_index()
    } else {
        None
    }
    .or_else(|| {
        if nullish(right) {
            left.register_index()
        } else {
            None
        }
    })?;
    let negated =
        quench_runtime::vm::operations::equality_operator(instruction.binary_operator_field())?.1;
    Some(NullishComparison { source, negated })
}
