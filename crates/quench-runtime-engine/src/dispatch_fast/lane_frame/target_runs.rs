//! Backward jumps' target runs: the fixed comparison codes and the shared target tests.

use super::*;

/// The bits of a target run's back edge record's `mode` holding its test's code (`ComparisonCode::target`; written by `target_test_word`).
pub(crate) const TARGET_TEST_SHIFT: u32 = 2;
const _: () = assert!(
    quench_runtime::staged::MODE_DEAD_FIRST < 1 << TARGET_TEST_SHIFT
        && quench_runtime::staged::MODE_BACKWARD < 1 << TARGET_TEST_SHIFT
        && 16 << TARGET_TEST_SHIFT <= quench_runtime::staged::raw_bit(0)
);
/// The comparisons a target run's test may fix at install (`ComparisonCode::target`), in code order.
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

/// The right operand form of a formed comparison or fixed equality.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum RightForm {
    Register = 0,
    Int32 = 1,
    Constant = 2,
}

/// A statically fixed comparison operator paired with its right operand form (`target_runs` and
/// fixed equalities in `fused`), packed into `u8` only at template/bitfield boundaries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ComparisonCode {
    pub(crate) operator: u32,
    pub(crate) form: RightForm,
}

impl ComparisonCode {
    /// Slot of any comparison `operator` among `COMPARE_OPERATORS` (`==, !=, ===, !==, <, <=, >, >=, in,
    /// instanceof`, then the value equalities).
    pub(crate) const fn operator_slot(operator: u32) -> Option<u8> {
        use oxc_ast::ast::BinaryOperator as B;
        use quench_runtime::vm::operations::{BINARY_OP_VALUE_EQUAL, BINARY_OP_VALUE_NOT_EQUAL};
        if operator <= B::GreaterEqualThan as u32 {
            Some(operator as u8)
        } else if operator == B::In as u32 {
            Some(IN_SLOT)
        } else if operator == B::Instanceof as u32 {
            Some(INSTANCEOF_SLOT)
        } else if operator == BINARY_OP_VALUE_EQUAL {
            Some(VALUE_EQUAL_SLOT)
        } else if operator == BINARY_OP_VALUE_NOT_EQUAL {
            Some(VALUE_NOT_EQUAL_SLOT)
        } else {
            None
        }
    }

    /// Inverse of `operator_slot`.
    pub(crate) const fn slot_operator(slot: u8) -> u32 {
        use oxc_ast::ast::BinaryOperator as B;
        use quench_runtime::vm::operations::{BINARY_OP_VALUE_EQUAL, BINARY_OP_VALUE_NOT_EQUAL};
        match slot {
            IN_SLOT => B::In as u32,
            INSTANCEOF_SLOT => B::Instanceof as u32,
            VALUE_EQUAL_SLOT => BINARY_OP_VALUE_EQUAL,
            VALUE_NOT_EQUAL_SLOT => BINARY_OP_VALUE_NOT_EQUAL,
            slot => slot as u32,
        }
    }

    /// Fixed comparison of the `JumpBinaryFalse` record `test` (`target_run`'s `$cmp`): its
    /// operator among `TARGET_COMPARISONS` and operands a register and a register or constant.
    pub(crate) fn target(test: &crate::dispatch_fast::LaneInstruction) -> Option<Self> {
        use quench_runtime::bytecode::OperandKind::{Constant, Register};
        let operator = u32::from(test.a);
        target_operator_index(operator)?;
        let form = match (Operand(test.b).kind(), Operand(test.c).kind()) {
            (Some(Register), Some(Register)) => RightForm::Register,
            (Some(Register), Some(Constant)) => RightForm::Constant,
            _ => return None,
        };
        Some(Self { operator, form })
    }

    /// Whether the right operand is a constant (`Constant` or `Int32`).
    pub(crate) const fn is_constant(self) -> bool {
        !matches!(self.form, RightForm::Register)
    }

    /// Packed target comparison code (`1..=12`) for template/mode storage.
    pub(crate) const fn target_code(self) -> u8 {
        let Some(index) = target_operator_index(self.operator) else {
            return 0;
        };
        1 + (index * OPERAND_FORMS_INDEX) as u8 + self.is_constant() as u8
    }

    /// Decodes a packed target comparison code (`1..=12`, defaulting code `0` to the first entry).
    pub(crate) const fn from_target_code(code: u8) -> Self {
        let index = code.saturating_sub(1) as usize;
        let form = if index % OPERAND_FORMS_INDEX == 1 {
            RightForm::Constant
        } else {
            RightForm::Register
        };
        Self {
            operator: TARGET_COMPARISONS[index / OPERAND_FORMS_INDEX],
            form,
        }
    }

    /// Fixed equality of `operator` (one of `EQUALITY_OPERATORS`) and operand `form`.
    pub(crate) const fn equality(operator: u32, form: RightForm) -> Option<Self> {
        if equality_operator_index(operator).is_some() {
            Some(Self { operator, form })
        } else {
            None
        }
    }

    /// Packed fixed-equality code (`1..=12`) for `EQUALITY_JUMPS` indexing.
    pub(crate) const fn equality_code(self) -> u8 {
        let Some(index) = equality_operator_index(self.operator) else {
            return 0;
        };
        1 + EQUALITY_FORMS * index + (self.form as u8)
    }

    /// Decodes a packed fixed-equality `CMP` code (`1..=12`); `None` for `0`.
    pub(crate) const fn from_equality_code(code: u8) -> Option<Self> {
        if code == 0 {
            return None;
        }
        let index = (code - 1) / EQUALITY_FORMS;
        let form = match (code - 1) % EQUALITY_FORMS {
            0 => RightForm::Register,
            1 => RightForm::Int32,
            _ => RightForm::Constant,
        };
        Some(Self {
            operator: EQUALITY_OPERATORS[index as usize],
            form,
        })
    }
}

const fn target_operator_index(operator: u32) -> Option<usize> {
    let mut i = 0;
    while i < TARGET_COMPARISONS.len() {
        if TARGET_COMPARISONS[i] == operator {
            return Some(i);
        }
        i += 1;
    }
    None
}

const fn equality_operator_index(operator: u32) -> Option<u8> {
    let mut i = 0;
    while i < EQUALITY_OPERATORS.len() {
        if EQUALITY_OPERATORS[i] == operator {
            return Some(i as u8);
        }
        i += 1;
    }
    None
}

pub(crate) const PROVEN_STEP: u8 = 0x40;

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

/// The number of right operand forms of a fixed equality (`RightForm`).
pub(crate) const EQUALITY_FORMS: u8 = 3;

/// Where a fixed equality's int32 constant sits in its record's `mode`, above every settings bit (`MODE_RAW_OUT` is the highest).
pub(crate) const EQUALITY_IMMEDIATE_SHIFT: u32 = 32;
const _: () = assert!(quench_runtime::staged::MODE_RAW_OUT < 1 << EQUALITY_IMMEDIATE_SHIFT);

/// The `FUSED_TARGET` copy slot of no row: `target_run`'s `$copy` for a target run with no copy.
pub(super) const NO_COPY: u16 = quench_runtime::staged::NO_LINK;
lane_handler! {
    /// A target run's comparison test at its record `ip` with code `CMP` (`ComparisonCode::target`), shared by every target run (`TARGET_TESTS`).
    #[inline(never)]
    pub(crate) fn target_test_row<CMP: u8>(cx, r, ip, i, view) {
        let cmp = const { ComparisonCode::from_target_code(CMP) };
        const TEST: u16 = quench_runtime::staged::COMPARE_JUMP_ROW;
        target_test!(cx, r, ip, i, view, TEST, Some(Comparison::of_operator(cmp.operator)), Some(cmp.is_constant()), None::<u64>)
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
