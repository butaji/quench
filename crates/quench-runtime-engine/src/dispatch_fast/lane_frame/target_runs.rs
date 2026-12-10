//! Backward jumps' target runs: the fixed comparison codes and the shared target tests.

use super::*;

/// The bits of a target run's back edge record's `mode` holding its test's code (`target_comparison`; written by `target_test_word`).
pub(crate) const TARGET_TEST_SHIFT: u32 = 2;
const _: () = assert!(
    quench_runtime::staged::MODE_DEAD_FIRST < 1 << TARGET_TEST_SHIFT
        && quench_runtime::staged::MODE_BACKWARD < 1 << TARGET_TEST_SHIFT
        && 16 << TARGET_TEST_SHIFT <= quench_runtime::staged::raw_bit(0)
);
/// The comparisons a target run's test may fix at install (`target_comparison`), in code order.
pub(super) const TARGET_COMPARISONS: [u32; 6] = {
    use oxc_ast::ast::BinaryOperator as B;
    [
        B::LessThan as u32,
        B::LessEqualThan as u32,
        B::GreaterThan as u32,
        B::GreaterEqualThan as u32,
        B::StrictEquality as u32,
        B::StrictInequality as u32,
    ]
};

/// Whether the fixed comparison `operator` (one of `TARGET_COMPARISONS`) holds of the int32s `left` and `right`.
#[inline(always)]
pub(crate) const fn int32_comparison_holds(operator: u32, left: i32, right: i32) -> bool {
    use oxc_ast::ast::BinaryOperator as B;
    match operator {
        o if o == B::LessThan as u32 => left < right,
        o if o == B::LessEqualThan as u32 => left <= right,
        o if o == B::GreaterThan as u32 => left > right,
        o if o == B::GreaterEqualThan as u32 => left >= right,
        o if o == B::StrictEquality as u32 => left == right,
        _ => left != right,
    }
}

/// The `mode` bits a proven loop step's back edge over `test` adds (`PROVEN_STEP`): none for a
/// register-register test; a register-constant test's int32 constant from `EQUALITY_IMMEDIATE_SHIFT`,
/// which the step compares its counter with. `None` for a test of any other constant.
pub(crate) fn proven_step_word(
    test: &crate::dispatch_fast::LaneInstruction,
    constants: &[Value],
) -> Option<u64> {
    let right = Operand(test.c);
    match right.kind()? {
        quench_runtime::bytecode::OperandKind::Register => Some(0),
        quench_runtime::bytecode::OperandKind::Constant => constants
            .get(usize::from(right.payload()))?
            .as_int()
            .map(|int| u64::from(int as u32) << EQUALITY_IMMEDIATE_SHIFT),
        _ => None,
    }
}

/// The operator and operand form (`true`: a register and a constant; `false`: two registers) of the
/// fixed comparison code `code` (1 to 12, `target_comparison`).
/// The bit of a target run's comparison code (`target_comparison`) that marks a proven loop step
/// (`fused_rows`' `PROVEN_STEP`, `prove_loop_steps`).
pub(crate) const PROVEN_STEP: u8 = 0x40;

pub(crate) const fn target_comparison_of(code: u8) -> (u32, bool) {
    // Code 0 (no fixed comparison) is evaluated too where its arm is not taken: it reads the first.
    let index = code.saturating_sub(1) as usize;
    (
        TARGET_COMPARISONS[index / OPERAND_FORMS_INDEX],
        index % OPERAND_FORMS_INDEX == 1,
    )
}

/// The fixed comparison code of the `JumpBinaryFalse` record `test` (`target_run`'s `$cmp`): its
/// operator among `TARGET_COMPARISONS` and its operands a register and a register or a constant.
/// `0` (the record's own comparison, switched on at run time) for any other.  // AUDIT(TOD-2539 #59) open work order (do it, then delete this comment; never delete it unfixed): Return one ComparisonCode(operator, form) type instead of a raw u8, shared with equality_code and compare_slot.
pub(crate) fn target_comparison(test: &crate::dispatch_fast::LaneInstruction) -> u8 {
    use quench_runtime::bytecode::OperandKind::{Constant, Register};
    let Some(index) = TARGET_COMPARISONS
        .iter()
        .position(|operator| *operator == u32::from(test.a))
    else {
        return 0;
    };
    let constant = match (Operand(test.b).kind(), Operand(test.c).kind()) {
        (Some(Register), Some(Register)) => false,
        (Some(Register), Some(Constant)) => true,
        _ => return 0,
    };
    1 + (index * OPERAND_FORMS_INDEX) as u8 + u8::from(constant)
}

/// The operators a `Binary` fused with a truth jump fixes at install (`fused::equality_fusion`), by index: `==`, `!=`, `===`, `!==`.
pub(super) const EQUALITY_OPERATORS: [u32; 4] = {
    use oxc_ast::ast::BinaryOperator as B;
    [
        B::Equality as u32,
        B::Inequality as u32,
        B::StrictEquality as u32,
        B::StrictInequality as u32,
    ]
};

/// The right operand forms of a fixed equality: two registers (0); a register and an int32 constant (1), which
/// the record's `mode` holds from `EQUALITY_IMMEDIATE_SHIFT`; a register and any other constant (2), read from the context.
pub(crate) const EQUALITY_FORMS: u8 = 3;

/// Where a fixed equality's int32 constant sits in its record's `mode`, above every settings bit (`MODE_RAW_OUT` is the highest).
pub(crate) const EQUALITY_IMMEDIATE_SHIFT: u32 = 32;
const _: () = assert!(quench_runtime::staged::MODE_RAW_OUT < 1 << EQUALITY_IMMEDIATE_SHIFT);

/// The `CMP` code of a fixed equality: operator index `index` in `EQUALITY_OPERATORS`, operand form `form`. 1 to 12; 0 is none.  // AUDIT(TOD-2539 #59) open work order (do it, then delete this comment; never delete it unfixed): Return ComparisonCode(operator, form) rather than the packed 1 + EQUALITY_FORMS*index + form code; one type for every comparison.
pub(crate) const fn equality_code(index: u8, form: u8) -> u8 {
    1 + EQUALITY_FORMS * index + form
}

/// The operator (a `BinaryOperator`'s value) and operand form a fixed-equality `CMP` code names (`equality_code`); `None` for 0.
pub(crate) const fn equality_fixed(code: u8) -> Option<(u32, u8)> {
    if code == 0 {
        return None;
    }
    let index = (code - 1) / EQUALITY_FORMS;
    Some((
        EQUALITY_OPERATORS[index as usize],
        (code - 1) % EQUALITY_FORMS,
    ))
}

/// The `FUSED_TARGET` copy slot of no row: `target_run`'s `$copy` for a target run with no copy.
pub(super) const NO_COPY: u16 = quench_runtime::staged::NO_LINK;
lane_handler! {
    /// A target run's comparison test at its record `ip` with code `CMP` (`target_comparison`), shared by every target run (`TARGET_TESTS`).
    #[inline(never)]
    pub(crate) fn target_test_row<CMP: u8>(cx, r, ip, i, view) {
        let (operator, constant) = const { target_comparison_of(CMP) };
        const TEST: u16 = quench_runtime::staged::COMPARE_JUMP_ROW;
        target_test!(cx, r, ip, i, view, TEST, Some(Comparison::of_operator(operator)), Some(constant), None::<u64>)
    }
}

/// The shared target run tests (`target_test_row`) by code, from code 1.
pub(super) const TARGET_TESTS: [Handler; 12] = [
    target_test_row::<1> as Handler,
    target_test_row::<2>,
    target_test_row::<3>,
    target_test_row::<4>,
    target_test_row::<5>,
    target_test_row::<6>,
    target_test_row::<7>,
    target_test_row::<8>,
    target_test_row::<9>,
    target_test_row::<10>,
    target_test_row::<11>,
    target_test_row::<12>,
];
