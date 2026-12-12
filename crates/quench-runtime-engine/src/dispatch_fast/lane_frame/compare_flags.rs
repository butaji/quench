//! The flags of a comparison jump's instances: operators, nullish and Boolean tests, and operand forms.

use super::*;

/// The first `FLAG` of a comparison jump whose operator its instance fixes (`compare_jump_row`):
/// `FLAG_COMPARE + compare_slot(operator)`, past every other flag.
pub(super) const FLAG_COMPARE: u8 = 180;
/// The operators a comparison jump's instance fixes: the comparison operator codes (`binary_operator`):
/// the equalities and relations (0 to 7), `in`, `instanceof`, and value equalities (10, 11).
pub(super) const COMPARE_OPERATORS: u8 = 12;

/// The slots of `in`, `instanceof`, `VALUE_EQUAL`, and `VALUE_NOT_EQUAL` among `COMPARE_OPERATORS`.
pub(super) const IN_SLOT: u8 = 8;
pub(super) const INSTANCEOF_SLOT: u8 = 9;
pub(super) const VALUE_EQUAL_SLOT: u8 = 10;
pub(super) const VALUE_NOT_EQUAL_SLOT: u8 = 11;

/// The slot of comparison `operator` among `COMPARE_OPERATORS`; `None` for an arithmetic operator,
/// which no comparison jump tests.
pub(super) const fn compare_slot(operator: u32) -> Option<u8> {
    ComparisonCode::operator_slot(operator)
}

/// `compare_slot`'s inverse.
pub(super) const fn slot_operator(slot: u8) -> u32 {
    ComparisonCode::slot_operator(slot)
}

/// The comparisons whose jumps also have instances that fix their operand kinds (`FLAG_COMPARE_FORMED`):
/// the relations and the equalities a loop, a recursion or a state test (`this.state == STATE_X`) makes.
pub(super) const FORMED_COMPARISONS: [u32; 10] = {
    use oxc_ast::ast::BinaryOperator as B;
    use quench_runtime::vm::operations::{BINARY_OP_VALUE_EQUAL, BINARY_OP_VALUE_NOT_EQUAL};
    [
        B::LessThan as u32,
        B::LessEqualThan as u32,
        B::GreaterThan as u32,
        B::GreaterEqualThan as u32,
        B::StrictEquality as u32,
        B::StrictInequality as u32,
        B::Equality as u32,
        B::Inequality as u32,
        BINARY_OP_VALUE_EQUAL,
        BINARY_OP_VALUE_NOT_EQUAL,
    ]
};
/// The first `FLAG` of a comparison jump that fixes its operator, a `FORMED_COMPARISONS` entry, and its
/// operand kinds: `FLAG_COMPARE_FORMED + 2 * entry + form`, where form 0 is two registers and 1 a register
/// and a constant (`compare_operands`).
pub(super) const FLAG_COMPARE_FORMED: u8 = FLAG_COMPARE + COMPARE_OPERATORS;
const _: () = assert!(FLAG_COMPARE_FORMED as usize + 2 * FORMED_COMPARISONS.len() <= 256);

/// The nullish tests a comparison jump's instance fixes (`FLAG_COMPARE_NULLISH + entry`): an equality of a
/// register and a constant `null` or `undefined` (`x == null`, `v === undefined`, `??`'s two tests), as
/// `(strict, negated, null)`. Loose equality holds for either constant alike, so its entries name `null`.
pub(super) const NULLISH_TESTS: [(bool, bool, bool); 6] = [
    (false, false, true),
    (false, true, true),
    (true, false, false),
    (true, true, false),
    (true, false, true),
    (true, true, true),
];
/// The first `FLAG` of a nullish test's instance: past the formed instances.
pub(super) const FLAG_COMPARE_NULLISH: u8 =
    FLAG_COMPARE_FORMED + 2 * FORMED_COMPARISONS.len() as u8;
const _: () = assert!(FLAG_COMPARE_NULLISH as usize + NULLISH_TESTS.len() <= 256);

/// The nullish test `(strict, negated, null)` a comparison jump's `flag` fixes, `None` for any other flag.
pub(super) const fn nullish_flag(flag: u8) -> Option<(bool, bool, bool)> {
    if flag >= FLAG_COMPARE_NULLISH
        && ((flag - FLAG_COMPARE_NULLISH) as usize) < NULLISH_TESTS.len()
    {
        Some(NULLISH_TESTS[(flag - FLAG_COMPARE_NULLISH) as usize])
    } else {
        None
    }
}

/// The nullish test instance of a comparison jump of `operator` whose right operand is the constant
/// `constant`, its left a register: `None` for any other operator or constant.
pub(super) fn nullish_jump_row<const BACKWARD: bool>(
    operator: u32,
    constant: Value,
) -> Option<LaneRow> {
    macro_rules! row {
        ($flag:expr) => {
            lane_row!(
                row_jump;
                quench_runtime::staged::COMPARE_JUMP_ROW,
                BACKWARD,
                $flag,
                quench_runtime::staged::NO_LINK,
                quench_runtime::staged::NO_LINK,
                quench_runtime::staged::NO_LINK
            )
        };
    }
    macro_rules! tests { ($($n:literal)+) => { [$(row!(FLAG_COMPARE_NULLISH + $n)),+] } }
    let (strict, negated) = primitive_equality_operator(operator, constant.is_undefined())?;
    let null = if constant.is_null() {
        true
    } else if constant.is_undefined() {
        false
    } else {
        return None;
    };
    let entry = NULLISH_TESTS
        .iter()
        .position(|&test| test == (strict, negated, null || !strict))?;
    let table: [LaneRow; NULLISH_TESTS.len()] = tests!(0 1 2 3 4 5);
    Some(table[entry])
}

/// The Boolean tests a comparison jump's instance fixes (`FLAG_COMPARE_BOOLEAN + entry`): an identity test of a
/// register and a constant `true` or `false` (`x === true`, `x !== false`), as `(expected, negated)`.
pub(super) const BOOLEAN_TESTS: [(bool, bool); 4] =
    [(true, false), (true, true), (false, false), (false, true)];
/// The first `FLAG` of a Boolean test's instance: past the nullish instances.
pub(super) const FLAG_COMPARE_BOOLEAN: u8 = FLAG_COMPARE_NULLISH + NULLISH_TESTS.len() as u8;
const _: () = assert!(FLAG_COMPARE_BOOLEAN as usize + BOOLEAN_TESTS.len() <= 256);

/// The Boolean test `(expected, negated)` a comparison jump's `flag` fixes, `None` for any other flag.
pub(super) const fn boolean_flag(flag: u8) -> Option<(bool, bool)> {
    if flag >= FLAG_COMPARE_BOOLEAN
        && ((flag - FLAG_COMPARE_BOOLEAN) as usize) < BOOLEAN_TESTS.len()
    {
        Some(BOOLEAN_TESTS[(flag - FLAG_COMPARE_BOOLEAN) as usize])
    } else {
        None
    }
}

/// The Boolean test instance of a comparison jump of `operator` whose right operand is the constant `constant`,
/// its left a register: `None` for any other operator (only strict equality) or constant (only a Boolean).
pub(super) fn boolean_jump_row<const BACKWARD: bool>(
    operator: u32,
    constant: Value,
) -> Option<LaneRow> {
    macro_rules! row {
        ($flag:expr) => {
            lane_row!(
                row_jump;
                quench_runtime::staged::COMPARE_JUMP_ROW,
                BACKWARD,
                $flag,
                quench_runtime::staged::NO_LINK,
                quench_runtime::staged::NO_LINK,
                quench_runtime::staged::NO_LINK
            )
        };
    }
    macro_rules! tests { ($($n:literal)+) => { [$(row!(FLAG_COMPARE_BOOLEAN + $n)),+] } }
    let (strict, negated) = primitive_equality_operator(operator, true)?;
    if !strict {
        return None;
    }
    let expected = constant.as_bool()?;
    let entry = BOOLEAN_TESTS
        .iter()
        .position(|&test| test == (expected, negated))?;
    let table: [LaneRow; BOOLEAN_TESTS.len()] = tests!(0 1 2 3);
    Some(table[entry])
}

/// The first `FLAG` of a comparison jump whose operands the view's int32 kinds prove int32s (`proven_compare_jump`):
/// `FLAG_COMPARE_PROVEN + 2 * entry + form`, the operator and operand form of `FLAG_COMPARE_FORMED`. It ends at 241,
/// followed by `FLAG_COMPARE_INSTANCEOF` at 242.
pub(super) const FLAG_COMPARE_PROVEN: u8 = FLAG_COMPARE_BOOLEAN + BOOLEAN_TESTS.len() as u8;
const _: () = assert!(FLAG_COMPARE_PROVEN as usize + 2 * FORMED_COMPARISONS.len() <= 256);

/// The operand forms of a comparison jump's operator instance: two registers, then a register and a constant
/// (`compare_operands`); `OPERAND_FORMS_INDEX` is the same count as a `usize`.
pub(super) const OPERAND_FORMS: u8 = 2;
pub(super) const OPERAND_FORMS_INDEX: usize = 2;

/// The `2 * entry + form` offset of a comparison jump's operator-and-operands instance, formed or proven
/// (`FLAG_COMPARE_FORMED`, `FLAG_COMPARE_PROVEN`); `None` for any other flag.
pub(super) const fn operand_fixed_offset(flag: u8) -> Option<u8> {
    let len = OPERAND_FORMS_INDEX * FORMED_COMPARISONS.len();
    if flag >= FLAG_COMPARE_FORMED && ((flag - FLAG_COMPARE_FORMED) as usize) < len {
        Some(flag - FLAG_COMPARE_FORMED)
    } else if flag >= FLAG_COMPARE_PROVEN && ((flag - FLAG_COMPARE_PROVEN) as usize) < len {
        Some(flag - FLAG_COMPARE_PROVEN)
    } else {
        None
    }
}

/// The operator a comparison jump's `flag` fixes, `None` for any other flag.
pub(super) const fn compare_flag(flag: u8) -> Option<u32> {
    if flag >= FLAG_COMPARE && flag < FLAG_COMPARE + COMPARE_OPERATORS {
        return Some(slot_operator(flag - FLAG_COMPARE));
    }
    if let Some(offset) = operand_fixed_offset(flag) {
        return Some(FORMED_COMPARISONS[(offset / OPERAND_FORMS) as usize]);
    }
    if flag == FLAG_COMPARE_INSTANCEOF {
        return Some(slot_operator(INSTANCEOF_SLOT));
    }
    None
}

/// Whether a comparison jump's `flag` fixes its right operand as a register (`Some(false)`) or a constant
/// (`Some(true)`), its left one being a register; `None` where it fixes no operand kinds.
pub(super) const fn compare_operands(flag: u8) -> Option<bool> {
    match operand_fixed_offset(flag) {
        Some(offset) => Some(offset % OPERAND_FORMS == 1),
        None if flag == FLAG_COMPARE_INSTANCEOF => Some(false),
        None => None,
    }
}

/// The `FLAG` of an `instanceof` jump over two registers (`compare_jump_row`): past the proven instances.
pub(super) const FLAG_COMPARE_INSTANCEOF: u8 =
    FLAG_COMPARE_PROVEN + 2 * FORMED_COMPARISONS.len() as u8;
/// The `FLAG`s of a strict/value equality jump against a constant string (`FLAG_COMPARE_STRING_EQ` / `_NE`).
pub(super) const FLAG_COMPARE_STRING_EQ: u8 = FLAG_COMPARE_INSTANCEOF + 1;
pub(super) const FLAG_COMPARE_STRING_NE: u8 = FLAG_COMPARE_INSTANCEOF + 2;
const _: () = assert!(FLAG_COMPARE_STRING_NE as usize + 1 <= 256);

/// Constant-string equality instance of a comparison jump whose right operand is a direct string constant
/// and whose operator is strict equality or Lua value equality (`===`, `!==`, `==` / `~=` in Lua); `None`
/// for loose JS `==`/`!=` or non-equality operators.
pub(super) fn string_constant_jump_row<const BACKWARD: bool>(operator: u32) -> Option<LaneRow> {
    let (strict, negated) = primitive_equality_operator(operator, true)?;
    if !strict {
        return None;
    }
    macro_rules! row {
        ($flag:expr) => {
            lane_row!(
                row_jump;
                quench_runtime::staged::COMPARE_JUMP_ROW,
                BACKWARD,
                $flag,
                quench_runtime::staged::NO_LINK,
                quench_runtime::staged::NO_LINK,
                quench_runtime::staged::NO_LINK
            )
        };
    }
    Some(if negated {
        row!(FLAG_COMPARE_STRING_NE)
    } else {
        row!(FLAG_COMPARE_STRING_EQ)
    })
}

/// Whether a comparison jump's `flag` is a proven instance (`FLAG_COMPARE_PROVEN`), whose operands are int32s.
pub(super) const fn proven_compare_flag(flag: u8) -> bool {
    flag >= FLAG_COMPARE_PROVEN
        && ((flag - FLAG_COMPARE_PROVEN) as usize) < OPERAND_FORMS_INDEX * FORMED_COMPARISONS.len()
}

/// Whether a comparison jump row `OP` of `flag` notes the operand pair of a comparison it decides
/// (`row_jump`): the generic and operator instances of the equalities and relations, not the proven
/// instances (int32s), the nullish and Boolean tests (one tag), nor `in` and `instanceof`.
pub(super) const fn notes_compare_operands(op: u16, flag: u8) -> bool {
    if op != quench_runtime::staged::COMPARE_JUMP_ROW || proven_compare_flag(flag) {
        return false;
    }
    match compare_flag(flag) {
        Some(operator) => {
            matches!(compare_slot(operator), Some(slot) if slot != IN_SLOT && slot != INSTANCEOF_SLOT)
        }
        None => flag == FLAG_UNREAD,
    }
}

pub(super) fn primitive_equality_operator(
    operator: u32,
    allow_value_equality: bool,
) -> Option<(bool, bool)> {
    use quench_runtime::vm::operations::{
        BINARY_OP_VALUE_EQUAL, BINARY_OP_VALUE_NOT_EQUAL, equality_operator,
    };
    if let Some(pair) = equality_operator(operator) {
        return Some(pair);
    }
    if allow_value_equality
        && (operator == BINARY_OP_VALUE_EQUAL || operator == BINARY_OP_VALUE_NOT_EQUAL)
    {
        return Some((true, operator == BINARY_OP_VALUE_NOT_EQUAL));
    }
    None
}
