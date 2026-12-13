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
    let (comparison, left, right) = quench_runtime::staged::meaning_facts::compared_operands(
        quench_runtime::staged::meaning::performed(instruction).as_ref(),
    )?;
    let quench_runtime::staged::Comparison::Equality { negated, .. } = comparison else {
        return None;
    };
    let nullish = |operand: Operand| {
        let ty = facts::operand_type(constants, operand, &register_type);
        ty == typed_ir::Type::language(quench_runtime::ValueType::Null)
            || ty == typed_ir::Type::language(quench_runtime::ValueType::Undefined)
    };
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
    Some(NullishComparison { source, negated })
}
