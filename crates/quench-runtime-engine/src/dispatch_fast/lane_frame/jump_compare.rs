//! Comparison jump specialization and const fn step selection.

use super::*;

pub(crate) type CompareStepFn = fn(
    &LaneInstruction,
    *mut LaneContext,
    &mut OperatorFrame<ACC_NONE>,
) -> Step<u64, LaneControl>;

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn compare_pair<const FLAG: u8>(i: &LaneInstruction) -> [Operand; 2] {
    use quench_runtime::bytecode::OperandKind::{Constant, Register};
    let (left, right) = (Operand(i.b), Operand(i.c));
    let reg = Operand::new(Register, left.payload());
    if const {
        test_flag(&NULLISH_TESTS, FLAG_COMPARE_NULLISH, FLAG).is_some()
            || test_flag(&BOOLEAN_TESTS, FLAG_COMPARE_BOOLEAN, FLAG).is_some()
    } {
        [reg, right]
    } else if const { compare_operands(FLAG).is_some() } {
        let kind = if const { matches!(compare_operands(FLAG), Some(true)) } {
            Constant
        } else {
            Register
        };
        [reg, Operand::new(kind, right.payload())]
    } else {
        [left, right]
    }
}

const fn fixed_comparison<const FLAG: u8>() -> Option<quench_runtime::staged::compare::Comparison> {
    match compare_flag(FLAG) {
        Some(code) => Some(quench_runtime::staged::compare::Comparison::of_operator(code)),
        None => None,
    }
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn step_nullish_row<
    const STRICT: bool,
    const NEGATED: bool,
    const NULL: bool,
    const FLAG: u8,
>(
    i: &LaneInstruction,
    cx: *mut LaneContext,
    operator: &mut OperatorFrame<ACC_NONE>,
) -> Step<u64, LaneControl> {
    use quench_runtime::ValueType::{Null, Undefined};
    use quench_runtime::staged::compare::step_compare_nullish_of;
    let expected = if NULL { Null } else { Undefined };
    step_compare_nullish_of::<STRICT, NEGATED, _, _>(
        &mut read_stage(cx),
        operator,
        compare_pair::<FLAG>(i),
        expected,
        true,
    )
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn step_boolean_row<const EXPECTED: bool, const NEGATED: bool, const FLAG: u8>(
    i: &LaneInstruction,
    cx: *mut LaneContext,
    operator: &mut OperatorFrame<ACC_NONE>,
) -> Step<u64, LaneControl> {
    use quench_runtime::staged::compare::step_compare_boolean_of;
    step_compare_boolean_of::<NEGATED, _, _>(
        &mut read_stage(cx),
        operator,
        compare_pair::<FLAG>(i),
        EXPECTED,
        true,
    )
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn step_relation_row<const FLAG: u8>(
    i: &LaneInstruction,
    cx: *mut LaneContext,
    operator: &mut OperatorFrame<ACC_NONE>,
) -> Step<u64, LaneControl> {
    use quench_runtime::staged::compare::{Comparison, step_compare_relation_of};
    let (relation, domain) = const {
        match fixed_comparison::<FLAG>() {
            Some(Comparison::Relation { relation, domain }) => (relation, domain),
            _ => unreachable!(),
        }
    };
    step_compare_relation_of(
        &mut read_stage(cx),
        operator,
        compare_pair::<FLAG>(i),
        relation,
        domain,
        true,
    )
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn step_equality_row<const STRICT: bool, const NEGATED: bool, const FLAG: u8>(
    i: &LaneInstruction,
    cx: *mut LaneContext,
    operator: &mut OperatorFrame<ACC_NONE>,
) -> Step<u64, LaneControl> {
    use quench_runtime::staged::compare::step_compare_equality_of;
    step_compare_equality_of::<STRICT, NEGATED, _, _>(
        &mut read_stage(cx),
        operator,
        compare_pair::<FLAG>(i),
        true,
    )
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn step_value_equality_row<const NEGATED: bool, const FLAG: u8>(
    i: &LaneInstruction,
    cx: *mut LaneContext,
    operator: &mut OperatorFrame<ACC_NONE>,
) -> Step<u64, LaneControl> {
    use quench_runtime::staged::compare::step_compare_value_equality_of;
    step_compare_value_equality_of::<NEGATED, _, _>(
        &mut read_stage(cx),
        operator,
        compare_pair::<FLAG>(i),
        true,
    )
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn step_bitwise_row<const FLAG: u8>(
    i: &LaneInstruction,
    cx: *mut LaneContext,
    operator: &mut OperatorFrame<ACC_NONE>,
) -> Step<u64, LaneControl> {
    use quench_runtime::staged::compare::{Comparison, step_compare_bitwise_of};
    let operation = const {
        match fixed_comparison::<FLAG>() {
            Some(Comparison::Bitwise(operation)) => operation,
            _ => unreachable!(),
        }
    };
    step_compare_bitwise_of(
        &mut read_stage(cx),
        operator,
        compare_pair::<FLAG>(i),
        operation,
        true,
    )
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn step_general_compare_row<const FLAG: u8>(
    i: &LaneInstruction,
    cx: *mut LaneContext,
    operator: &mut OperatorFrame<ACC_NONE>,
) -> Step<u64, LaneControl> {
    comparison_fields::<FLAG>(i).step(&mut read_stage(cx), operator)
}

const fn select_nullish_with_strict<const STRICT: bool, const FLAG: u8>(
    negated: bool,
    null: bool,
) -> CompareStepFn {
    match (negated, null) {
        (false, false) => step_nullish_row::<STRICT, false, false, FLAG>,
        (false, true) => step_nullish_row::<STRICT, false, true, FLAG>,
        (true, false) => step_nullish_row::<STRICT, true, false, FLAG>,
        (true, true) => step_nullish_row::<STRICT, true, true, FLAG>,
    }
}

const fn select_nullish_step<const FLAG: u8>(
    strict: bool,
    negated: bool,
    null: bool,
) -> CompareStepFn {
    if strict {
        select_nullish_with_strict::<true, FLAG>(negated, null)
    } else {
        select_nullish_with_strict::<false, FLAG>(negated, null)
    }
}

const fn select_boolean_step<const FLAG: u8>(expected: bool, negated: bool) -> CompareStepFn {
    match (expected, negated) {
        (false, false) => step_boolean_row::<false, false, FLAG>,
        (false, true) => step_boolean_row::<false, true, FLAG>,
        (true, false) => step_boolean_row::<true, false, FLAG>,
        (true, true) => step_boolean_row::<true, true, FLAG>,
    }
}

const fn select_equality_step<const FLAG: u8>(strict: bool, negated: bool) -> CompareStepFn {
    match (strict, negated) {
        (false, false) => step_equality_row::<false, false, FLAG>,
        (false, true) => step_equality_row::<false, true, FLAG>,
        (true, false) => step_equality_row::<true, false, FLAG>,
        (true, true) => step_equality_row::<true, true, FLAG>,
    }
}

const fn select_fixed_comparison_step<const FLAG: u8>(
    comparison: Option<quench_runtime::staged::compare::Comparison>,
) -> CompareStepFn {
    use quench_runtime::staged::compare::Comparison;
    match comparison {
        Some(Comparison::Relation { .. }) => step_relation_row::<FLAG>,
        Some(Comparison::Equality { strict, negated }) => {
            select_equality_step::<FLAG>(strict, negated)
        }
        Some(Comparison::ValueEquality { negated }) => {
            if negated {
                step_value_equality_row::<true, FLAG>
            } else {
                step_value_equality_row::<false, FLAG>
            }
        }
        Some(Comparison::Bitwise(_)) => step_bitwise_row::<FLAG>,
        _ => step_general_compare_row::<FLAG>,
    }
}

pub(crate) const fn select_compare_step<const FLAG: u8>() -> CompareStepFn {
    if let Some((test, negated)) = test_flag(&NULLISH_TESTS, FLAG_COMPARE_NULLISH, FLAG) {
        use quench_runtime::staged::compare::NullishTest;
        let strict = !matches!(test, NullishTest::Loose);
        let null = !matches!(test, NullishTest::Undefined);
        return select_nullish_step::<FLAG>(strict, negated, null);
    }
    if let Some((expected, negated)) = test_flag(&BOOLEAN_TESTS, FLAG_COMPARE_BOOLEAN, FLAG) {
        return select_boolean_step::<FLAG>(expected, negated);
    }
    select_fixed_comparison_step::<FLAG>(fixed_comparison::<FLAG>())
}

/// The installed instance fixes the comparison and any known operand tags.
/// Only the initial, unformed record reads the operator from its instruction.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn comparison_fields<const FLAG: u8>(
    i: &LaneInstruction,
) -> quench_runtime::staged::op_kind::kind_types::CompareJumpFields {
    use quench_runtime::bytecode::OperandKind::{Constant, Register};
    use quench_runtime::staged::Comparison;
    let left = Operand(i.b);
    let right = Operand(i.c);
    let register = || Operand::new(Register, left.payload());
    let comparison = match const { compare_flag(FLAG) } {
        Some(code) => Comparison::of_operator(code),
        None => Comparison::of_operator(u32::from(i.a)),
    };
    match const { compare_operands(FLAG) } {
        Some(constant) => {
            let kind = if constant { Constant } else { Register };
            comparison.when_false(register(), Operand::new(kind, right.payload()))
        }
        None => comparison.when_false(left, right),
    }
}
