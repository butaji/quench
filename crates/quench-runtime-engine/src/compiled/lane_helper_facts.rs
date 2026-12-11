//! Lane helper records of the compiled tiers: the native lane helpers' signature and the nullish comparison they fold.

use super::*;

// Test counters the compiled tiers' helpers bump, which the tier modules share (`use super::*`).
#[cfg(test)]
thread_local! {
    pub(crate) static FIELD_WRITE_ADMISSIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static FIELD_HELPER_CALLS: std::cell::Cell<[usize; 2]> = const { std::cell::Cell::new([0; 2]) };
    pub(crate) static FUNCTION_BINDING_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static CALL_BUDGET_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static FIELD_VALUE_FORWARDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static FIELD_FORWARD_SITE: std::cell::Cell<Option<(u16, usize)>> = const { std::cell::Cell::new(None) };
    pub(crate) static LOOP_INT32_READ_SITE: std::cell::Cell<Option<(u16, usize)>> = const { std::cell::Cell::new(None) };
    pub(crate) static LOOP_INT32_PHIS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static LOOP_SLOT_STORES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static PACKED_RANGE_PROOFS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static PACKED_RANGE_SITE: std::cell::Cell<Option<(u16, usize)>> = const { std::cell::Cell::new(None) };
    pub(crate) static INT32_PROJECTION_REUSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// An object's atom table is the data symbol after its narrow table.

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
