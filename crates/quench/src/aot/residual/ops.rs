//! The value each residual instruction defines (`kinds::transfer`), and the numeric operators'
//! kinds, which the lowering emits by the same rules (`lower`).
use super::builtins;
use super::heap::Facts;
use super::integral;
use super::kinds::{
    constant, operand, register, Argc, Bound, Context, Cut, Intrinsic, Piece, Val, INT32, RANK_INT32,
    RANK_NUMBER,
};
use super::reals;
use super::trails::{self, LeTable};
use oxc_ast::ast::{BinaryOperator as B, UnaryOperator as U};
use quench_layers::engine::closed::Absence;
use quench_runtime::bytecode::{
    ImmediateRole, Operand, OperandKind, Register, Traits, WideInstruction,
};
use quench_runtime::staged::meaning_facts::is_binary_instruction;
use quench_runtime::staged::meaning_residual::{
    is_argument_get_opcode, is_arguments_length_opcode, is_get_field_opcode, is_get_index_opcode,
    is_inc_dec_opcode, is_load_const_opcode, is_load_this_opcode, is_move_opcode, is_unary_opcode,
};
use quench_runtime::staged::{
    numeric, Allocation, Domain, NegativeZero, NumberOperation, Operation, Overflow,
};
use quench_runtime::tier_surface::Native;
use quench_runtime::typed_ir::IntRange;
use quench_runtime::vm::native_rows::math_function_rows;
use quench_runtime::vm::operations::{NumberArithmetic, NumberBitwise};
use std::borrow::Cow;
use std::sync::LazyLock;

/// The staged Number operation a numeric `Binary` is (`staged::numeric::binary_operation`, the one
/// decode every tier takes), with the domain and overflow its operands' kinds decide, and the kind it
/// defines. `truncated`: every use of its value applies ToInt32 (`aot_facts::truncated`). `None` for
/// an operation whose row would leave on these facts (a zero-fill shift by a count that
/// may be zero), which residual images do not keep.
pub(super) fn number(
    instruction: WideInstruction,
    kinds: (&Val, &Val),
    constants: [Option<f64>; 2],
    truncated: bool,
) -> Option<(NumberOperation, Val)> {
    kinds.0.rank().zip(kinds.1.rank())?;
    let decoded = numeric::binary_operation(
        instruction.binary_operator(),
        instruction.result_register(),
        instruction.operand_b(),
        instruction.operand_c(),
    )?;
    match decoded {
        NumberOperation::Arithmetic(numeric::ArithmeticOperation {
            destination,
            left,
            right,
            operation,
            mode: mode @ quench_runtime::staged::ArithmeticMode::Canonical,
            ..
        }) => {
            if let Some(identity) = reals::unit_factor(
                (operation, destination),
                [left, right],
                [kinds.0, kinds.1],
                constants,
            ) {
                return Some(identity);
            }
            let integral = |domain, overflow, zero| {
                NumberOperation::Arithmetic(numeric::ArithmeticOperation {
                    destination,
                    left,
                    right,
                    operation,
                    domain,
                    overflow,
                    zero,
                    mode,
                })
            };
            // A product of an int32 and a positive constant is never -0; a truncated one's sign is never read.
            let zero = if truncated || constants.iter().flatten().all(|constant| *constant > 0.0) {
                NegativeZero::Ignore
            } else {
                NegativeZero::Exit
            };
            // Every integer of `IntRange::EXACT` is a binary64, so a truncated operation whose exact result stays
            // within it computes as the wrapping int32 one.
            Some(match integer_range(operation, kinds, constants, range) {
                Some(range) if range.fits_int32() => (
                    integral(Domain::Int32, Overflow::Impossible, zero),
                    Val::Int(range),
                ),
                Some(range)
                    if truncated && IntRange::EXACT.contains(range) && int32_words(kinds) =>
                {
                    (
                        integral(Domain::Int32, Overflow::Wrap, NegativeZero::Ignore),
                        Val::Wrapped(range),
                    )
                }
                // Two int32s whose result may leave int32, where the run has an exact fallback: the int32 result,
                // checked (an overflow restarts the run as the engine's, `Emitter::trap_block`).
                _ if checked_int32(operation, kinds) => (
                    integral(Domain::Int32, Overflow::Exit, zero),
                    Val::Int(IntRange::FULL),
                ),
                _ => (
                    decoded,
                    exact_integer(operation, kinds, constants)
                        .or_else(|| quotient(operation, (kinds.0, kinds.1), constants))
                        .or_else(|| reals::scaled(operation, kinds, constants))
                        .unwrap_or(Val::Number),
                ),
            })
        }
        // `a % b` of a dividend in `0..` and a divisor in `1..`: an int32 below both, never `-0` nor NaN. Any other
        // pair of Numbers takes the binary64 row, which never leaves.
        NumberOperation::Remainder(numeric::RemainderOperation {
            destination,
            left,
            right,
            mode: numeric::ArithmeticMode::Canonical,
            ..
        }) => Some(
            integral_remainder(destination, (left, right), kinds, constants)
                .unwrap_or((decoded, Val::Number)),
        ),
        NumberOperation::Bitwise(numeric::BitwiseOperation { operation, .. }) => {
            let kind = match folded_bitwise(operation, kinds, constants) {
                Some(value) => Val::Int(IntRange::singleton(value)),
                None => reals::bitwise_range(operation, kinds, constants)
                    .or_else(|| bitwise(operation, constants))?,
            };
            Some((decoded, kind))
        }
        _ => None,
    }
}

/// Whether both operands are held as int32 words, which an int32 row reads (a binary64 constant is not one).
fn int32_words((left, right): (&Val, &Val)) -> bool {
    left.rank() == Some(super::kinds::RANK_INT32) && right.rank() == Some(super::kinds::RANK_INT32)
}

/// The widest product of int32 operands' range magnitudes (as powers of two) that computes as a checked int32 product:
/// one past it multiplies past int32 on purpose (crypto's 28-bit digit times `1<<24`, or times its 16-bit inverse, a
/// binary64 product exact to 2^53), where a check would restart every run, so it stays a binary64 product. Within it,
/// a product's operands are counters and digits whose products a program keeps in int32 (`2*i`, `xh*h` of 14-bit
/// halves the ranges see as 17 bits).
const CHECKED_PRODUCT_BITS: u32 = 40;

/// Whether `operation` of two int32s computes as the int32 one with its overflow checked, where the run has an exact
/// fallback to restart from: a sum, a difference, or a product within `CHECKED_PRODUCT_BITS`.
fn checked_int32(operation: NumberArithmetic, kinds: (&Val, &Val)) -> bool {
    let bits = |kind: &Val| {
        kind.range().map_or(i32::BITS, |range| {
            u64::BITS
                - range
                    .min
                    .unsigned_abs()
                    .max(range.max.unsigned_abs())
                    .leading_zeros()
        })
    };
    let checked = match operation {
        NumberArithmetic::Add | NumberArithmetic::Subtract => true,
        NumberArithmetic::Multiply => bits(kinds.0) + bits(kinds.1) <= CHECKED_PRODUCT_BITS,
        NumberArithmetic::Divide => false,
    };
    checked && int32_words(kinds) && super::heap::assume()
}

/// `a % b` of a dividend in `0..` and a divisor in `1..`, as the int32 remainder below both.
fn integral_remainder(
    destination: Register,
    (left, right): (Operand, Operand),
    kinds: (&Val, &Val),
    constants: [Option<f64>; 2],
) -> Option<(NumberOperation, Val)> {
    let (dividend, divisor) = (range(kinds.0, constants[0])?, range(kinds.1, constants[1])?);
    (dividend.min >= 0 && divisor.min >= 1 && dividend.fits_int32() && divisor.fits_int32())
        .then_some(())?;
    let kind = Val::Int(IntRange::bounds(0, dividend.max.min(divisor.max - 1))?);
    let remainder = NumberOperation::Remainder(numeric::RemainderOperation {
        destination,
        left,
        right,
        domain: Domain::Int32,
        zero: NegativeZero::Ignore,
        divisor_nonzero: true,
        mode: numeric::ArithmeticMode::Canonical,
    });
    Some((remainder, kind))
}

/// The Number a `/` of an integer range by an integer range of one sign (no 0) is, as the interval it lies in
/// (`Val::Real`), or by a nonzero constant: for a divisor of one sign, `x / y` is monotone in `x` and, at each end of `x`, in `y`, and binary64
/// rounding is monotone too, so the rounded quotients of the four corners bound every quotient. A constant divisor is
/// the range of its one value, and so is a divisor whose kind is one integer (a global the program sets once). `-0`
/// is the quotient of 0 by a negative divisor, and of no other integer (`negative_zero`).
fn quotient(
    operation: NumberArithmetic,
    (left, right): (&Val, &Val),
    constants: [Option<f64>; 2],
) -> Option<Val> {
    if operation != NumberArithmetic::Divide {
        return None;
    }
    let dividend = range(left, constants[0])?;
    let (low, high) = match constants[1] {
        Some(divisor) => (divisor, divisor),
        None => right
            .range()
            .map(|divisor| (divisor.min as f64, divisor.max as f64))?,
    };
    if !(low.is_finite() && high.is_finite() && (low > 0.0 || high < 0.0)) {
        return None;
    }
    let corners = [
        dividend.min as f64 / low,
        dividend.min as f64 / high,
        dividend.max as f64 / low,
        dividend.max as f64 / high,
    ];
    let negative_zero = high < 0.0 && dividend.min <= 0 && dividend.max >= 0;
    // A corner's 0 is `+0` unless a negative divisor makes `-0` a quotient (`0 / -y`, the corner then `-0` already).
    let zero = |value: f64| {
        if value == 0.0 && !negative_zero {
            0.0
        } else {
            value
        }
    };
    let low = corners
        .iter()
        .map(|corner| zero(*corner))
        .fold(f64::INFINITY, super::kinds::total_min);
    let high = corners
        .iter()
        .map(|corner| zero(*corner))
        .fold(f64::NEG_INFINITY, super::kinds::total_max);
    Some(Val::real(low, high, negative_zero))
}

/// The integers an integer `+`, `-` or `*` of two kinds may be (`typed_ir::IntRange`'s own arithmetic), where `operand`
/// reads each operand's integers.
fn integer_range(
    operation: NumberArithmetic,
    (left, right): (&Val, &Val),
    constants: [Option<f64>; 2],
    operand: fn(&Val, Option<f64>) -> Option<IntRange>,
) -> Option<IntRange> {
    let (a, b) = (operand(left, constants[0])?, operand(right, constants[1])?);
    match operation {
        NumberArithmetic::Add => a.add(b),
        NumberArithmetic::Subtract => a.subtract(b),
        NumberArithmetic::Multiply => a.multiply(b),
        _ => None,
    }
}

/// The Number an integer `+`, `-` or `*` of integer operands (int32s or `Integer`s) is, as an `Integer`: binary64
/// rounds it to an integer or overflows to an infinity (`integral::arithmetic`). `None` where it may be NaN.
fn exact_integer(
    operation: NumberArithmetic,
    (left, right): (&Val, &Val),
    constants: [Option<f64>; 2],
) -> Option<Val> {
    let (a, b) = (
        integer_operand(left, constants[0])?,
        integer_operand(right, constants[1])?,
    );
    integral::arithmetic(operation, a, b).map(Val::Integer)
}

/// The integers an operand may be where an `Integer` counts: its constant where it is a whole one, else its kind's
/// `integer` range.
fn integer_operand(kind: &Val, constant: Option<f64>) -> Option<IntRange> {
    match constant {
        Some(_) => range(kind, constant),
        None => kind.integer(),
    }
}

/// The integers an operand may be: its constant where it is a whole one, else its kind's.
fn range(kind: &Val, constant: Option<f64>) -> Option<IntRange> {
    match constant {
        Some(constant) if constant == constant.trunc() && constant.abs() <= f64::from(u32::MAX) => {
            Some(IntRange::singleton(constant as i64))
        }
        Some(_) => None,
        None => kind.range(),
    }
}

/// The value a bitwise operation of two Static int32 operands defines, as the interpreter computes it
/// (`NumberBitwise::fold`, the Concrete stage); `None` unless both are one integer each, or for a zero-fill shift
/// whose result is no int32.
fn folded_bitwise(
    operation: NumberBitwise,
    (left, right): (&Val, &Val),
    constants: [Option<f64>; 2],
) -> Option<i64> {
    let static_int32 = |kind: &Val, constant: Option<f64>| {
        let range = range(kind, constant)?;
        // ToInt32 of an integer is its low 32 bits.
        (range.min == range.max).then_some(range.min as u32 as i32)
    };
    let value = operation.fold(
        static_int32(left, constants[0])?,
        static_int32(right, constants[1])?,
    );
    match operation {
        NumberBitwise::ShiftRightUnsigned => (value >= 0).then_some(i64::from(value)),
        _ => Some(i64::from(value)),
    }
}

/// The kind a bitwise operation defines: an int32 in `0..=k` for a mask by a constant `k` of
/// `0..=i32::MAX` on either side (`x & k`), an int32 of the range `IntRange::shift_right` gives for a signed shift by
/// a constant count (`x >> 14` of any int32 is within 18 bits), else an int32. A zero-fill shift is an int32 (of the
/// range `IntRange::shift_right_unsigned` gives) only by a constant count of 1 to 31, where the row's test of a
/// zero count folds away (`None` otherwise).
fn bitwise(operation: NumberBitwise, constants: [Option<f64>; 2]) -> Option<Val> {
    let whole = |constant: &f64| *constant == constant.trunc();
    Some(match operation {
        NumberBitwise::And => match constants[1].or(constants[0]) {
            Some(mask) if whole(&mask) && (0.0..=f64::from(i32::MAX)).contains(&mask) => {
                Val::Int(IntRange::bounds(0, mask as i64)?)
            }
            _ => INT32,
        },
        NumberBitwise::ShiftRight => match constants[1] {
            Some(count) if whole(&count) => IntRange::FULL
                .shift_right(IntRange::singleton(count as i64))
                .map_or(INT32, Val::Int),
            _ => INT32,
        },
        NumberBitwise::ShiftRightUnsigned => match constants[1] {
            Some(count) if whole(&count) && (1.0..f64::from(u32::BITS)).contains(&count) => {
                Val::Int(IntRange::FULL.shift_right_unsigned(IntRange::singleton(count as i64))?)
            }
            _ => return None,
        },
        _ => INT32,
    })
}

/// The comparison codes a residual jump keeps: the relations and the equalities, which on
/// Numbers agree whether strict or loose.
/// The answer of an equality the kinds decide without any value: `null` against a value never absent (a Number that is
/// an int or a binary64, never `undefined` nor an `Optional` that may hold it; a text; a boolean), two texts the
/// build holds, and two int32s whose ranges decide it. Null equals only `null` and `undefined`, and two strings are equal where their units are, so `==` and
/// `===` answer alike; the relations convert `null` to 0 and are left to their own rows.
pub(super) fn decided_comparison(operator: u32, left: &Val, right: &Val) -> Option<bool> {
    let equal = affirms_equality(operator);
    let unequal = [B::Inequality, B::StrictInequality]
        .iter()
        .any(|op| *op as u32 == operator);
    if !equal && !unequal {
        // `undefined` is NaN to ToNumber: a relation of it with a Number holds for no value.
        let undefined_number = matches!((left, right), (Val::Undefined, other) | (other, Val::Undefined)
            if is_number(other) || *other == Val::Undefined);
        return (undefined_number && relational(operator)).then_some(false);
    }
    let same = match (left, right) {
        (Val::Null | Val::Undefined, other) | (other, Val::Null | Val::Undefined)
            if super::types::never_absent(other) =>
        {
            false
        }
        (Val::Text(a), Val::Text(b)) => a.get() == b.get(),
        (Val::Bool(a), Val::Bool(b)) => a == b,
        // A value is strictly equal to no value of another type.
        (left, right)
            if strict(operator)
                && super::types::types(left).zip(super::types::types(right)).is_some_and(|(a, b)| a & b == 0) =>
        {
            false
        }
        // Two int32s (never NaN) are unequal where their ranges are disjoint, equal where both are one int.
        (Val::Int(a), Val::Int(b)) if a.max < b.min || b.max < a.min => false,
        (Val::Int(a), Val::Int(b)) if a.min == a.max && a == b => true,
        _ => return None,
    };
    Some(same != unequal)
}

/// Whether `operator` holds where its operands are equal (`==`, `===`).
pub(super) fn affirms_equality(operator: u32) -> bool {
    [B::Equality, B::StrictEquality]
        .iter()
        .any(|op| *op as u32 == operator)
}

/// Whether `operator` is an equality of two strings the build does not decide (`decided_comparison` decides two texts
/// it holds), one of which may be absent (`Val::NullishStr`, unequal to every string): their string values are
/// compared by unit, never by address, and `==` and `===` answer alike.
pub(super) fn string_equality(operator: u32, left: &Val, right: &Val) -> bool {
    let string =
        |kind: &Val, other: &Val| kind.string() || (*kind == Val::NullishStr && other.string());
    EQUALITIES.iter().any(|op| *op as u32 == operator)
        && string(left, right)
        && string(right, left)
        && !matches!((left, right), (Val::Text(_), Val::Text(_)))
}

/// Whether `operator` is a relation (`<`, `<=`, `>`, `>=`) of two strings: the order of their units
/// (`lower::Edge::StringsOrder`) against 0 answers it.
pub(super) fn string_order(operator: u32, left: &Val, right: &Val) -> bool {
    relational(operator) && left.string() && right.string()
}

/// Whether a comparison jump by `operator` is answered by a test of its operands' values rather than a row: an
/// equality of strings, a relation of strings, an absence test, an identity of dynamic words (`dynamic::identity`), or an `instanceof`
/// a word's tag answers (`tag_test`).
pub(super) fn tested_by_value(facts: &Facts, operator: u32, left: &Val, right: &Val) -> bool {
    string_equality(operator, left, right)
        || string_order(operator, left, right)
        || absence_test(operator, left, right)
        || boolean_equality(operator, left, right).is_some()
        || super::dynamic::identity(operator, left, right).is_some()
        || tag_test(facts, operator, left, right).is_some()
        || super::instance::by_class(facts, operator, left, right).is_some()
}

/// The constant an equality by `operator` compares a boolean with (`true` or `false`), where one side is a boolean the
/// build does not hold: its byte answers it.
pub(super) fn boolean_equality(operator: u32, left: &Val, right: &Val) -> Option<bool> {
    let ((Val::Boolean, Val::Bool(known)) | (Val::Bool(known), Val::Boolean)) = (left, right)
    else {
        return None;
    };
    EQUALITIES
        .iter()
        .any(|op| *op as u32 == operator)
        .then_some(*known)
}

/// The tag whose address a word holds exactly where an `instanceof` by `operator` holds (`instance::Instance::Tagged`).
pub(super) fn tag_test(facts: &Facts, operator: u32, left: &Val, right: &Val) -> Option<i64> {
    match super::instance::instance(facts, operator, left, right)? {
        super::instance::Instance::Tagged(tag) => Some(tag),
        super::instance::Instance::Decided(_) => None,
    }
}

/// The answer of a comparison by `operator` of `left` and `right` that their kinds decide (`decided_comparison`), an
/// `instanceof` the classes of an object decide included (`instance::instance`).
pub(super) fn decided(facts: &Facts, operator: u32, left: &Val, right: &Val) -> Option<bool> {
    decided_comparison(operator, left, right)
        .or_else(|| super::instance::decided(facts, operator, left, right))
}

/// Whether `operator` is a loose equality of an int32-or-absent value (`Val::Optional`) with `null`: whether the value
/// is absent, `null` and `undefined` alike, read off its word (`closed_code::optional_present`).
pub(super) fn absence_test(operator: u32, left: &Val, right: &Val) -> bool {
    [B::Equality, B::Inequality]
        .iter()
        .any(|op| *op as u32 == operator)
        && matches!(
            (left, right),
            (Val::Optional(..), Val::Null) | (Val::Null, Val::Optional(..))
        )
}

/// Whether `operator` is a strict (in)equality, which compares values of two types as unequal.
pub(super) fn strict(operator: u32) -> bool {
    operator == B::StrictEquality as u32 || operator == B::StrictInequality as u32
}

/// Whether a relation (`<`, `<=`, `>`, `>=`) compares `null` with a Number: ToNumber reads `null` as 0, so the
/// relation is the Number one with `null` an int32 zero (`numeric_pair`, `register_emit`).
pub(super) fn null_relation(operator: u32, left: &Val, right: &Val) -> bool {
    relational(operator)
        && matches!((left, right), (Val::Null, other) | (other, Val::Null) if is_number(other))
}

/// Whether `operator` is a relation (`<`, `<=`, `>`, `>=`).
fn relational(operator: u32) -> bool {
    [
        B::LessThan,
        B::LessEqualThan,
        B::GreaterThan,
        B::GreaterEqualThan,
    ]
    .iter()
    .any(|op| *op as u32 == operator)
}

/// Whether a kind is a Number: an int32, an integer or a binary64.
fn is_number(kind: &Val) -> bool {
    matches!(
        kind,
        Val::Number | Val::Real(..) | Val::Integer(_) | Val::Int(_)
    )
}

/// The equality operators, which tell `undefined` and `null` from a Number by identity.
const EQUALITIES: [B; 4] = [
    B::StrictEquality,
    B::StrictInequality,
    B::Equality,
    B::Inequality,
];

/// How the operator of `instruction` reads its operands that may be absent (`closed::Absence`): an equality of two
/// such operands by the absence-aware equality, any other operator `null` as 0 where an operand may hold it, else
/// absent as NaN.
pub(super) fn absence(instruction: WideInstruction, operands: [&Val; 2]) -> Absence {
    let equality = instruction.op().immediate_role() == ImmediateRole::BinaryOperator
        && EQUALITIES
            .iter()
            .any(|op| *op as u32 == instruction.binary_operator());
    let null = operands
        .iter()
        .any(|kind| matches!(kind, Val::NumberOptional(true) | Val::Optional(_, true)));
    match equality {
        true if operands.iter().all(|kind| kind.may_be_absent()) => Absence::Equal,
        false if null => Absence::NullZero,
        _ => Absence::Nan,
    }
}

/// The rank a comparison by `operator` reads `left` and `right` at (`compared_rank`), or why it reads them at none.
pub(super) fn comparison(operator: u32, left: &Val, right: &Val) -> Result<u8, String> {
    compared_rank(operator, left, right)
        .ok_or_else(|| format!("comparison operator {operator} of {left:?} and {right:?}"))
}

/// The rank a comparison by `operator` reads `left` and `right` at: their numeric kinds' wider, or an address's
/// (`heap::pointer_rank`); `None` where it compares them as neither.
pub(super) fn compared_rank(operator: u32, left: &Val, right: &Val) -> Option<u8> {
    if *left == Val::Unset || *right == Val::Unset {
        return Some(0);
    }
    if null_relation(operator, left, right) {
        let (left, right) = numeric_pair(operator, left, right);
        return left.rank().zip(right.rank()).map(|(a, b)| a.max(b));
    }
    if string_equality(operator, left, right) {
        return None;
    }
    if left.is_pointer()
        || right.is_pointer()
        || *left == Val::Undefined
        || *right == Val::Undefined
    {
        return super::heap::pointer_rank(operator, left, right);
    }
    let (left, right) = &numeric_pair(operator, left, right);
    let rank = left.rank().zip(right.rank()).map(|(a, b)| a.max(b))?;
    let known = [
        B::LessThan,
        B::LessEqualThan,
        B::GreaterThan,
        B::GreaterEqualThan,
        B::StrictEquality,
        B::StrictInequality,
        B::Equality,
        B::Inequality,
    ];
    known
        .iter()
        .any(|op| *op as u32 == operator)
        .then_some(rank)
}

/// The kind binary operator `operator` reads an operand of kind `kind` as: a Date's time value, a Number, where the
/// operator converts it with hint number (ToPrimitive calls the Date's `valueOf`): every operator but `+` (whose
/// hint is default: a Date's string) and the equalities (which compare a Date as the object it is).
pub(super) fn numeric(operator: u32, kind: &Val) -> Val {
    let by_identity = [
        B::Addition,
        B::StrictEquality,
        B::StrictInequality,
        B::Equality,
        B::Inequality,
    ];
    match kind {
        Val::Date if !by_identity.iter().any(|op| *op as u32 == operator) => Val::Number,
        // A text the build holds, read by an arithmetic operator, is its StringToNumber (`text_number`).
        Val::Text(text) if reads_text_as_number(operator) => {
            text_number(&text.get()).map_or_else(|| kind.clone(), super::kinds::number_kind)
        }
        // An int32 or `undefined` (NaN) as an operator that reads `undefined` as NaN reads it (`Val::Optional`); a
        // binary64 Number-or-absent holds `null` apart (`closed_code::NULL_NUMBER`), which the row reads as 0
        // (`absence`).
        Val::Optional(..) | Val::NumberOptional(_)
            if !by_identity.iter().any(|op| *op as u32 == operator) =>
        {
            Val::Number
        }
        kind => kind.clone(),
    }
}

/// Whether binary operator `operator` reads each operand by ToNumber whatever the other is: arithmetic other than `+`.
pub(super) fn reads_text_as_number(operator: u32) -> bool {
    [
        B::Subtraction,
        B::Multiplication,
        B::Division,
        B::Remainder,
        B::Exponential,
        B::ShiftLeft,
        B::ShiftRight,
        B::ShiftRightZeroFill,
        B::BitwiseOR,
        B::BitwiseXOR,
        B::BitwiseAnd,
    ]
    .iter()
    .any(|op| *op as u32 == operator)
}

/// StringToNumber of the text `text` the build holds; `None` past ASCII, which the build does not fold.
pub(super) fn text_number(text: &str) -> Option<f64> {
    quench_runtime::vm::number::ascii_string_number(text)
}

/// The kinds binary operator `operator` reads its two operands as (`numeric`), where `+` of an int32 or `undefined`
/// (`Val::Optional`) and a Number is a Number too: with no string or object on either side, ToPrimitive leaves both
/// as they are and `+` adds (`undefined` NaN). An equality of an int32-or-absent and a Number is the binary64
/// comparison too: `undefined` and `null` equal no Number, strictly or loosely, as their NaN equals none.
pub(super) fn numeric_pair(operator: u32, left: &Val, right: &Val) -> (Val, Val) {
    // A relation's `null` is the int32 zero ToNumber reads it as (`null_relation`).
    if null_relation(operator, left, right) {
        let zero = Val::Int(IntRange::singleton(0));
        let convert = |kind: &Val| {
            if *kind == Val::Null {
                zero.clone()
            } else {
                kind.clone()
            }
        };
        return (convert(left), convert(right));
    }
    let present = |kind: &Val, other: &Val| {
        checked_present(operator, kind, other).unwrap_or_else(|| kind.clone())
    };
    let (left, right) = (present(left, right), present(right, left));
    let (left, right) = (numeric(operator, &left), numeric(operator, &right));
    let equalities = [
        B::StrictEquality,
        B::StrictInequality,
        B::Equality,
        B::Inequality,
    ];
    let adds = |kind: &Val, other: &Val| {
        operator == B::Addition as u32
            && kind.may_be_absent()
            && !matches!(other, Val::Date)
            && numeric(B::Subtraction as u32, other).rank().is_some()
    };
    let equals = |kind: &Val, other: &Val| {
        equalities.iter().any(|op| *op as u32 == operator)
            && kind.may_be_absent()
            && other.numeric_or_undefined()
    };
    let as_number = |kind: Val, other: &Val| {
        if adds(&kind, other) || equals(&kind, other) {
            Val::Number
        } else {
            kind
        }
    };
    (
        as_number(left.clone(), &right),
        as_number(right.clone(), &left),
    )
}

/// Whether `instruction` is arithmetic: a `Binary` of an arithmetic operator or its specialized form (`NumericAdd`,
/// `NumericMultiply`), which `number` types alike.
pub(super) fn arithmetic(instruction: WideInstruction) -> bool {
    matches!(
        Operation::<u64, ()>::number_of(instruction),
        Some(NumberOperation::Arithmetic(
            quench_runtime::staged::numeric::ArithmeticOperation { .. }
        ))
    )
}

/// The int32 a sum, difference or product reads an int32-or-hole `kind` (`Val::Optional`, never `null`) as beside a
/// numeric `other`, where the run has an exact fallback: the row checks the hole once where it reads it and restarts
/// the run as the engine's on one (`Emitter::present_operands`). Read as NaN instead, a sum of an array's elements
/// with holes is a Number, which stored back widens the array's elements to Numbers for good.
pub(super) fn checked_present(operator: u32, kind: &Val, other: &Val) -> Option<Val> {
    let arithmetic = [B::Addition, B::Subtraction, B::Multiplication];
    let Val::Optional(range, false) = kind else {
        return None;
    };
    let numeric = other.rank().is_some() || matches!(other, Val::Optional(..));
    (arithmetic.iter().any(|op| *op as u32 == operator) && numeric && super::heap::assume())
        .then_some(Val::Int(*range))
}

/// The constant number `operand` names, if it is one.
pub(super) fn constant_number(cx: &Context<'_>, operand: Operand) -> Option<f64> {
    match (
        operand.kind(),
        cx.program.constants.get(usize::from(operand.payload())),
    ) {
        (Some(OperandKind::Constant), Some(quench_runtime::bytecode::Constant::Number(number))) => {
            Some(*number)
        }
        _ => None,
    }
}

/// The value `instruction` at `pc` defines in its result register.
pub(super) fn value(
    cx: &Context<'_>,
    (pc, performed): (usize, Option<&Operation<u64, ()>>),
    instruction: WideInstruction,
    state: &[Val],
    rels: &LeTable,
) -> Result<Val, String> {
    // A read of a local slot, a frame's or its environment's (the catalog's slot-load columns).
    if instruction.op().traits().has(Traits::FRAME_LOCAL_LOAD)
        || instruction.op().traits().has(Traits::ENV_LOCAL_LOAD)
    {
        return local(cx, state, instruction);
    }
    // ToNumeric of a number (a postfix update's old value) is the number, its kind kept.
    if let Some(source) = quench_runtime::staged::meaning_facts::to_numeric_source(performed) {
        return match register(state, source)? {
            kind if kind.rank().is_some() => Ok(kind),
            // A Number-or-`undefined` with no `null` is held as its binary64, `undefined` as NaN: ToNumeric of it is
            // that Number, the same word.
            Val::NumberOptional(false) => Ok(Val::Number),
            Val::Unset => Ok(Val::Unset),
            other => Err(format!("ToNumeric of {other:?}")),
        };
    }
    // The case slot of a dense `switch` (`IntCaseIndex`): an int32 discriminant's slot among the labels, or the
    // no-match slot past them.
    if let Some(NumberOperation::IntCase(numeric::IntCaseOperation { source, count, .. })) =
        quench_runtime::staged::Operation::<u64, ()>::number_of(instruction)
    {
        return match operand(cx, state, source)? {
            Val::Unset => Ok(Val::Unset),
            kind if kind.rank() == Some(RANK_INT32) => Ok(Val::Int(
                IntRange::bounds(0, i64::from(count)).unwrap_or(IntRange::FULL),
            )),
            other => Err(format!("a switch on {other:?}")),
        };
    }
    // An array literal is its site's words; an empty object literal an object of its site's class (`Bodies::literals`).
    match Allocation::decode(instruction, &[]) {
        Some((_, Allocation::Array { .. } | Allocation::ConstArray { .. })) => {
            return Ok(Val::Array(cx.function, pc as u32));
        }
        Some((_, Allocation::RegExp { site, .. })) => {
            return super::regexp::literal(cx.program, site);
        }
        // A concatenation of a window of parts (`a + b + c` of strings): its pieces, each part's own (`pieces_of`).
        Some((_, Allocation::Concat { window })) => {
            let parts = (0..window.count)
                .map(|at| register(state, window.base + at))
                .collect::<Result<Vec<_>, _>>()?;
            if parts.contains(&Val::Unset) {
                return Ok(Val::Unset);
            }
            let mut pieces = Vec::new();
            for (side, part) in parts.into_iter().enumerate() {
                let side = u8::try_from(side).map_err(|_| "a concatenation of too many parts")?;
                pieces.extend(pieces_of(pc, side, part)?);
            }
            return Ok(Val::Concat(pieces.into()));
        }
        Some((_, Allocation::Empty)) => {
            return cx
                .bodies
                .literal_class(cx.function, pc)
                .map(Val::Object)
                .ok_or_else(|| "an object literal at no site".into());
        }
        _ => {}
    }
    Ok(match instruction.op() {
        _ if is_load_const_opcode(instruction) => {
            constant(cx.program, instruction.constant_index())
        }
        _ if is_move_opcode(instruction) => register(state, instruction.register_b())?,
        _ if is_unary_opcode(instruction) => unary(
            instruction.unary_operator(),
            register(state, instruction.register_b())?,
        )?,
        _ if is_inc_dec_opcode(instruction) => inc_dec(state, instruction)?,
        // The specialized numeric rows (`NumericAdd`, `NumericMultiply`) are `Binary` of their operator.
        _ if is_binary_instruction(instruction) => binary(cx, pc, instruction, state)?,
        _ if quench_runtime::staged::meaning::is_numeric_add(instruction)
            || quench_runtime::staged::meaning::is_numeric_multiply(instruction) =>
        {
            binary(cx, pc, instruction, state)?
        }
        _ if is_load_this_opcode(instruction) => cx.this.clone(),
        _ if is_arguments_length_opcode(instruction) => arguments_length(cx)?,
        _ if is_argument_get_opcode(instruction) => argument_get(cx, state, instruction)?,
        _ => host_value(cx, pc, state, rels, instruction)?,
    })
}

/// The argument count of the function `cx` is in (`Argc`): `None` where no call has reached it.
fn argument_count(cx: &Context<'_>) -> Result<Option<usize>, String> {
    match cx
        .functions
        .get(cx.function as usize)
        .and_then(Option::as_ref)
        .map(|kinds| kinds.argc)
    {
        Some(Argc::Count(count)) => Ok(Some(count)),
        Some(Argc::Varies) => {
            Err("an arguments read of a function its calls pass several counts to".into())
        }
        Some(Argc::Unset) | None => Ok(None),
    }
}

/// `f.apply(t, arguments)` (`CallForwardingArguments`) of a closure `f`: `f`'s call with `t` as `this` and the
/// arguments the function was called with, its parameters at its count (a constant of each copy, `Argc`).
pub(super) fn forwarding_call(
    cx: &Context<'_>,
    state: &[Val],
    pc: usize,
    instruction: WideInstruction,
    out: &mut super::kinds::Out,
) -> Result<Val, String> {
    let function = match register(state, instruction.register_b())? {
        Val::Apply(function) => cx.bodies.callee(cx.function, pc, function),
        Val::Unset => return Ok(Val::Unset),
        other => return Err(format!("a forwarding call of {other:?}")),
    };
    let Some(arguments) = forwarded_arguments(cx, function)? else {
        return Ok(Val::Unset);
    };
    let window = instruction.call_window();
    let this = match (reads_this(cx, function), window.count) {
        (false, _) => Val::Undefined,
        (true, 0) => return Err("a forwarding call with no receiver".into()),
        (true, _) => register(state, window.base)?,
    };
    out.calls
        .push((function, arguments, this, Some((cx.function, pc as u32))));
    Ok(cx
        .functions
        .get(function as usize)
        .and_then(Option::as_ref)
        .map_or(Val::Unset, |known| known.returns.clone()))
}

/// The kinds a forwarding call in the function `cx` is in passes `function` (`FunctionKinds::forwarded_count`): its
/// parameters at the count it forwards; `None` where no call has reached it.
fn forwarded_arguments(cx: &Context<'_>, function: u32) -> Result<Option<Vec<Val>>, String> {
    let Some(known) = cx
        .functions
        .get(cx.function as usize)
        .and_then(Option::as_ref)
    else {
        return Ok(None);
    };
    let count = match (known.argc, known.forwarded_count(cx.bodies, function)) {
        (Argc::Unset, _) => return Ok(None),
        (_, Some(count)) => count,
        (_, None) => {
            return Err(
                "a forwarding call of a function that reads arguments at several counts".into(),
            );
        }
    };
    Ok(Some(
        known
            .params
            .get(..count)
            .ok_or("an argument past the parameters")?
            .to_vec(),
    ))
}

/// `ArgumentsLength`: the count the function's calls pass, a constant of each copy (`group_by_count`).
fn arguments_length(cx: &Context<'_>) -> Result<Val, String> {
    Ok(match argument_count(cx)? {
        Some(count) => Val::Int(IntRange::singleton(count as i64)),
        None => Val::Unset,
    })
}

/// `ArgumentGet` at an index the analysis bounds within the count: the join of the parameters it may read (each
/// positional argument is one of the function's parameters).
fn argument_get(
    cx: &Context<'_>,
    state: &[Val],
    instruction: WideInstruction,
) -> Result<Val, String> {
    let Some(count) = argument_count(cx)? else {
        return Ok(Val::Unset);
    };
    let index = match register(state, instruction.register_b())? {
        Val::Int(index) => index,
        Val::Unset => return Ok(Val::Unset),
        other => return Err(format!("an argument index of {other:?}")),
    };
    if index.min < 0 || index.max >= count as i64 {
        return Err("an argument index the analysis does not bound by the count".into());
    }
    let params = &cx.functions[cx.function as usize]
        .as_ref()
        .ok_or("an argument read of no function")?
        .params;
    (index.min..=index.max).try_fold(Val::Unset, |joined, at| {
        let param = params
            .get(at as usize)
            .ok_or("an argument past the parameters")?;
        Ok(joined.join(param))
    })
}

/// An element of a union of growing arrays: the join of their values, or `undefined`, at an int32 or Number key (its
/// records' length words test it, as `Emitter::unbounded_element_plan`); a Number that may be absent is held as its
/// NaN, which names no element, as `undefined` and `null` name none. No bound a comparison proved for one member
/// holds for the others, so no key is taken as bounded.
fn union_element(cx: &Context<'_>, sites: &[(u32, u32)], key: Val) -> Result<Val, String> {
    match key {
        Val::Unset => Ok(Val::Unset),
        Val::Int(_) | Val::Number | Val::Real(..) | Val::Integer(_) | Val::NumberOptional(_) => {
            let values = super::union::union_values(cx.facts, sites)?;
            Ok(values.join(&Val::Undefined))
        }
        other => Err(format!("an element of a union of arrays at {other:?}")),
    }
}

/// The value of a local, which the frame holds past its registers.
fn local(cx: &Context<'_>, state: &[Val], instruction: WideInstruction) -> Result<Val, String> {
    let slot = usize::from(quench_runtime::staged::window_slot(instruction.imm()));
    // A shared record's slot holds what any store wrote, its closures' too: the join of every store to it.
    if instruction.op().traits().has(Traits::ENV_LOCAL_LOAD) && cx.facts.is_boxed(cx.function) {
        return Ok(cx
            .facts
            .env
            .get(cx.function as usize)
            .and_then(|locals| locals.get(slot))
            .cloned()
            .unwrap_or(Val::Unset));
    }
    state
        .get(cx.registers + slot)
        .cloned()
        .ok_or_else(|| "a local past the frame".into())
}

/// The value of a read of the host: a global name, a field of a host object, or an element of
/// `process.argv`.
fn host_value(
    cx: &Context<'_>,
    pc: usize,
    state: &[Val],
    rels: &LeTable,
    instruction: WideInstruction,
) -> Result<Val, String> {
    match instruction.op() {
        _ if instruction.op().loads_name() => load_name(cx, instruction),
        _ if is_get_field_opcode(instruction) => {
            field(cx, pc, instruction, state).map(|value| held(cx, pc, instruction, value))
        }
        _ if is_get_index_opcode(instruction) => element(cx, pc, state, rels, instruction),
        _ if quench_runtime::staged::meaning_residual::is_for_in_start_opcode(instruction) => {
            super::enumerate::request(cx, pc, state, instruction)
        }
        _ if quench_runtime::staged::meaning::is_get_async_iterator(instruction) => {
            super::stdin_lines::async_iterator(&register(state, instruction.register_b())?)
        }
        op => Err(format!("the instruction {op:?}")),
    }
}

/// The functions of the intrinsic `Math` a residual image calls as edge rows, by native. Their names and the Numbers
/// a call reads (a missing one is NaN, as ToNumber makes `undefined`) are the rows' (`math_function_rows`).
const MATH_EDGES: [(Native, super::lower::Edge); 2] = [
    (Native::MathLog, super::lower::Edge::MathLog),
    (Native::MathPow, super::lower::Edge::MathPow),
];

/// The rows of the intrinsic `Math` (`math_function_rows`), read once: a lookup by name or native scans them.
static MATH_ROWS: LazyLock<Vec<(&'static str, Native, u8)>> =
    LazyLock::new(|| math_function_rows().collect());

/// The edge row `Math` function `native` calls, and how many Numbers it reads.
pub(super) fn math_edge(native: Native) -> Option<(super::lower::Edge, usize)> {
    let (_, edge) = MATH_EDGES
        .iter()
        .find(|(function, _)| *function == native)?;
    let (.., reads) = MATH_ROWS
        .iter()
        .find(|(_, function, _)| *function == native)?;
    Some((*edge, usize::from(*reads)))
}

/// The value properties of the intrinsic `Math` (non-writable, non-configurable): Numbers the build holds.
pub(super) const MATH_CONSTANTS: [(&str, f64); 8] = [
    ("E", std::f64::consts::E),
    ("LN10", std::f64::consts::LN_10),
    ("LN2", std::f64::consts::LN_2),
    ("LOG10E", std::f64::consts::LOG10_E),
    ("LOG2E", std::f64::consts::LOG2_E),
    ("PI", std::f64::consts::PI),
    ("SQRT1_2", std::f64::consts::FRAC_1_SQRT_2),
    ("SQRT2", std::f64::consts::SQRT_2),
];

/// The methods of `Number.prototype` a residual image calls as edge rows, by name: the row, the least and most
/// argument it takes (`toFixed` takes 0..=100 fraction digits, `toPrecision` 1..=100 significant ones, `toString` a
/// radix of 2..=36; outside that they throw a RangeError, which the residual declines), and the argument an absent
/// (`undefined`) one stands for (`toPrecision`'s formats as `ToString`, which the residual declines).
pub(super) const NUMBER_METHODS: [(&str, super::lower::Edge, i64, i64, Option<i64>); 3] = [
    (
        "toFixed",
        super::lower::Edge::NumberFixed,
        0,
        MOST_FORMAT_DIGITS,
        Some(ABSENT_FRACTION_DIGITS),
    ),
    (
        "toPrecision",
        super::lower::Edge::NumberPrecision,
        1,
        MOST_FORMAT_DIGITS,
        None,
    ),
    (
        "toString",
        super::lower::Edge::NumberRadix,
        LEAST_RADIX,
        MOST_RADIX,
        Some(ABSENT_RADIX),
    ),
];
/// The radixes `toString` takes, and the one an absent radix is.
const LEAST_RADIX: i64 = 2;
const MOST_RADIX: i64 = 36;
const ABSENT_RADIX: i64 = 10;
/// The fraction digits an absent argument of `toFixed` is (ToIntegerOrInfinity of `undefined`).
const ABSENT_FRACTION_DIGITS: i64 = 0;
/// The most digits `toFixed` and `toPrecision` take.
pub(super) const MOST_FORMAT_DIGITS: i64 = 100;

/// The index of method `name` of `Number.prototype` in `NUMBER_METHODS`.
pub(super) fn number_method(name: &str) -> Option<usize> {
    NUMBER_METHODS
        .iter()
        .position(|(method, ..)| *method == name)
}

/// The value of intrinsic property `name` of `Math`, where no store replaced it: a constant's Number, or a
/// function: one the image calls as an edge row, else a builtin, whose call is a row's or declines (`builtins::call`).
pub(super) fn math_intrinsic(name: &str) -> Option<Val> {
    if MATH_CONSTANTS.iter().any(|(constant, _)| *constant == name) {
        return Some(Val::Number);
    }
    let &(_, native, _) = MATH_ROWS.iter().find(|(function, ..)| *function == name)?;
    Some(match math_edge(native) {
        Some(_) => Val::MathFunction(native),
        None => Val::Builtin(native),
    })
}

/// The `valueOf` an object of `class` reads: its prototype's method (a Static closure of the closed program) where no
/// own field shadows it; `None` where the class has none of its own (`Object.prototype`'s answers the object itself).
pub(super) fn value_of(
    program: &quench_runtime::ResidualProgram,
    facts: &super::heap::Facts,
    class: u32,
) -> Option<u32> {
    let atom = program.atoms.iter().position(|atom| atom == "valueOf")? as u32;
    match (facts.method(class, atom), facts.field(class, atom)) {
        (Some(Val::Closure(function)), None) => Some(*function),
        _ => None,
    }
}

/// ToNumber of a value of `kind` a Math function reads: a Number's own; a Date's time value; an object's by
/// ToPrimitive with hint number, its class's `valueOf` (`value_of`) called with it as `this`, which must answer a
/// Number (one answering an object goes on to `toString`, outside the forms). No class here defines
/// `Symbol.toPrimitive`: a symbol-keyed store is outside the residual's forms.
pub(super) fn to_number(
    cx: &Context<'_>,
    kind: &Val,
    calls: &mut Vec<super::kinds::Call>,
) -> Result<Val, String> {
    match kind {
        kind if kind.held_rank().is_some() => Ok(Val::Number),
        Val::Unset => Ok(Val::Unset),
        Val::Object(class) => {
            // No round has joined the class's `valueOf` yet (its prototype store), or it has none: the emitter
            // declines one it never finds (`Emitter::math_call`).
            let Some(function) = value_of(cx.program, cx.facts, *class) else {
                return Ok(Val::Unset);
            };
            calls.push((function, Vec::new(), kind.clone(), None));
            match cx.functions.get(function as usize).and_then(Option::as_ref) {
                Some(known) if known.returns.rank().is_some() || known.returns == Val::Unset => {
                    Ok(known.returns.clone())
                }
                Some(known) => Err(format!("a valueOf that answers {:?}", known.returns)),
                None => Ok(Val::Unset),
            }
        }
        other => Err(format!("ToNumber of {other:?}")),
    }
}

/// The global names of the intrinsic constructors (`Val::Constructor`).
pub(super) const INTRINSICS: [(&str, Intrinsic); 7] = [
    ("Date", Intrinsic::Date),
    ("Array", Intrinsic::Array),
    ("Object", Intrinsic::Object),
    ("Error", Intrinsic::Error),
    ("TypeError", Intrinsic::TypeError),
    ("RangeError", Intrinsic::RangeError),
    ("String", Intrinsic::String),
];

/// The intrinsic constructor global `name` binds.
fn intrinsic(name: &str) -> Option<Intrinsic> {
    INTRINSICS
        .iter()
        .find(|(global, _)| *global == name)
        .map(|(_, intrinsic)| *intrinsic)
}

/// The Numbers the non-writable, non-configurable globals name (`Val::Frozen`).
pub(super) const FROZEN_NUMBERS: [(&str, f64); 2] =
    [("Infinity", f64::INFINITY), ("NaN", f64::NAN)];

/// The value a name the residual holds reads: an import binding's (`stdin_lines::import`), or a global host object's.
pub(super) fn host_name(name: &str) -> Option<Val> {
    match name {
        "process" => Some(Val::Process),
        "console" => Some(Val::Console),
        "Math" => Some(Val::Math),
        // The global object's `undefined`, a property no program can write (non-writable, non-configurable).
        "undefined" => Some(Val::Undefined),
        name => FROZEN_NUMBERS
            .iter()
            .position(|(global, _)| *global == name)
            .map(|at| Val::Frozen(at as u8))
            .or_else(|| intrinsic(name).map(Val::Constructor))
            .or_else(|| builtins::global(name)),
    }
}

/// The value a global name reads: a host object the residual holds, or, for a name no binding of the realm holds
/// (`kinds::unbound`), `undefined` under `typeof` and the ReferenceError its read raises otherwise.
fn load_name(cx: &Context<'_>, instruction: WideInstruction) -> Result<Val, String> {
    let atom = instruction.atom_index();
    let name = cx.program.atoms.get(atom as usize);
    match name.and_then(|name| host_name(name)) {
        Some(value) => Ok(value),
        None if super::kinds::unbound(atom) && instruction.op().loads_name_for_typeof() => {
            Ok(Val::Undefined)
        }
        None if super::kinds::unbound(atom) => Ok(Val::Failure),
        None => Err(format!("the global {name:?}")),
    }
}

/// A method a constructor's `this` reads before anything may write it (`Bodies::reads_fresh_this`): the object a
/// construction just made holds no own field, so the read is its prototype chain's closure, Static. Only where every
/// call constructs (`FunctionKinds::plain`), so `this` is that new object.
fn fresh_method(cx: &Context<'_>, pc: usize, base: &Val, atom: u32) -> Option<Val> {
    let Val::Object(class) = base else {
        return None;
    };
    let constructed = cx
        .functions
        .get(cx.function as usize)?
        .as_ref()
        .is_some_and(|known| !known.plain);
    if !constructed || !cx.bodies.reads_fresh_this(cx.function, pc) {
        return None;
    }
    cx.facts
        .inherited(*class, atom)
        .filter(|kind| matches!(kind, Val::Closure(_)))
        .cloned()
}

/// The host object or number a field read names.
fn field(
    cx: &Context<'_>,
    pc: usize,
    instruction: WideInstruction,
    state: &[Val],
) -> Result<Val, String> {
    let Some(quench_runtime::bytecode::FieldLookup::Atom { atom, base, .. }) =
        instruction.field_lookup()
    else {
        return Err("a field read by site".into());
    };
    let base = super::unread::read_base((&cx.this, cx.registers), state, base)?;
    if let Some(method) = fresh_method(cx, pc, &base, atom) {
        return Ok(method);
    }
    if let Some(method) = string_method(cx, &base, atom) {
        return Ok(method);
    }
    if let Some(value) = string_field(&base, cx.program.atoms.get(atom as usize)) {
        return Ok(value);
    }
    let name = cx.program.atoms.get(atom as usize);
    if let Some(value) = name.and_then(|name| super::regexp::method(&base, name)) {
        return Ok(value);
    }
    if let Some(probe) = string_probe(cx, &base, atom) {
        return Ok(probe);
    }
    if absent_from_primitive(cx, &base, atom) {
        return Ok(Val::Undefined);
    }
    if base.is_pointer() || base == Val::Undefined {
        return super::heap::load_field(cx, &base, atom);
    }
    if let Some(value) = super::stdin_lines::field(&base, cx.program.atoms.get(atom as usize))? {
        return Ok(value);
    }
    Ok(match (base, cx.program.atoms.get(atom as usize)) {
        // A closure's prototype: its own, or the class's whose prototype replaced it (`heap::Facts::prototype`).
        (Val::Closure(class), Some("prototype")) => Val::Prototype(cx.facts.prototype(class)),
        // A text the build holds: its length in UTF-16 code units, Static.
        (Val::Text(text), Some("length")) => {
            Val::Int(IntRange::singleton(text.get().encode_utf16().count() as i64))
        }
        // A closure's own field: the kind its stores joined (`heap::Facts::statics`); else `call` of
        // `Function.prototype`, which no program writes; else a method the program stored on `Object.prototype`
        // (the next link of `Function.prototype`'s chain); nothing before any store.
        (Val::Closure(function), name) => match cx.facts.static_field(function, atom) {
            Some((_, kind)) => kind.clone(),
            None if name == Some("call") => Val::Invoke(function),
            None if name == Some("apply") => Val::Apply(function),
            None => cx
                .facts
                .method(cx.facts.object_prototype(), atom)
                .cloned()
                .unwrap_or(Val::Unset),
        },
        // A method read off a prototype (`C.prototype.m`, a super call's method): the closure its chain holds, Static.
        (Val::Prototype(class), _) => cx.facts.method(class, atom).cloned().unwrap_or(Val::Unset),
        // `Object.prototype`: the prototype past every class's, which holds the methods the program stores there.
        (Val::Constructor(Intrinsic::Object), Some("prototype")) => {
            Val::Prototype(cx.facts.object_prototype())
        }
        // `Array.prototype` or `String.prototype`, which holds the methods the program stores there.
        (Val::Constructor(intrinsic), Some("prototype"))
            if let Some(prototype) = cx.facts.intrinsic_prototype(intrinsic) =>
        {
            Val::Prototype(prototype)
        }
        // A field the program stored on `Math`, nothing before its store is joined; an intrinsic no store writes
        // (`Math.floor`) has no place, so its read declines where it is emitted (`Emitter::static_place`).
        (Val::Math, name) => match cx
            .facts
            .record(&Val::Math)
            .and_then(|record| cx.facts.static_field(record, atom))
        {
            Some((_, kind)) => kind.clone(),
            None => name.and_then(math_intrinsic).unwrap_or(Val::Unset),
        },
        // A field the program stored on an intrinsic constructor (`Object.extend`), nothing before its store is joined;
        // `String.fromCharCode`, where no store replaced it.
        (base @ Val::Constructor(intrinsic), name) => match cx
            .facts
            .record(&base)
            .and_then(|record| cx.facts.static_field(record, atom))
        {
            Some((_, kind)) => kind.clone(),
            None if intrinsic == Intrinsic::String && name == Some("fromCharCode") => {
                Val::FromCharCode
            }
            None if intrinsic == Intrinsic::Date => match name.and_then(builtins::date_static) {
                Some(kind) => kind,
                None => return Err(format!("the Date static {name:?}")),
            },
            None => Val::Unset,
        },
        // A base no round has solved yet (an element before its definitions are joined).
        (Val::Unset, _) => Val::Unset,
        (Val::Process, Some("argv")) => Val::Argv,
        (Val::Argv, Some("length")) => {
            Val::Int(IntRange::bounds(0, IntRange::FULL.max).unwrap_or(IntRange::FULL))
        }
        (Val::Console, Some("log")) => Val::Log,
        // A Date's fields are `Date.prototype`'s (no program writes a Date): the methods that read its time value.
        (Val::Date, Some(name)) => match builtins::date_method(name) {
            Some(kind) => kind,
            None => return Err(format!("the Date field {name}")),
        },
        (Val::Log, Some("bind")) => Val::LogBind,
        // A method of `Number.prototype` read from a Number (no program writes the intrinsic prototype).
        (base, Some(name)) if base.rank().is_some() && number_method(name).is_some() => {
            number_method(name).map_or(Val::Unset, |index| Val::NumberMethod(index as u8))
        }
        (Val::Text(_), Some("charCodeAt")) => Val::CharCodeAt,
        (Val::Text(_), Some("charAt")) => Val::CharAt,
        (Val::Bytes, Some("substr")) => Val::Substr,
        // An edge row's ASCII string: its byte count is its unit count.
        (Val::Bytes, Some("length")) => {
            Val::Int(IntRange::bounds(0, IntRange::FULL.max).unwrap_or(IntRange::FULL))
        }
        (base, name) => return Err(format!("the field {name:?} of {base:?}")),
    })
}

/// Whether a field read of `atom` from `base`, a primitive (a Number, a string, or a dynamic word that holds no object
/// or array), reads `undefined`: neither the engine nor the program put the field on the primitive's chain. A dynamic
/// word may hold `null` or `undefined`, whose read throws: its read checks the word (`Emitter::non_nullish`), the run
/// restarting as the engine's where it holds either.
fn absent_from_primitive(cx: &Context<'_>, base: &Val, atom: u32) -> bool {
    let string = cx.facts.intrinsic_prototype(Intrinsic::String);
    let chain = match base {
        base if base.primitive_word() && super::heap::assume() => string,
        Val::Str | Val::Text(_) => string,
        base if base.rank().is_some() => None,
        _ => return false,
    };
    let stored = [Some(cx.facts.object_prototype()), chain]
        .into_iter()
        .flatten()
        .any(|prototype| cx.facts.method(prototype, atom).is_some());
    !stored
        && cx
            .program
            .atoms
            .get(atom as usize)
            .is_some_and(quench_runtime::vm::native_rows::primitive_chain_lacks)
}

/// A field read of `atom` from `base`, a dynamic word that holds a primitive, where the program stored the field on
/// `String.prototype`: a probe of the word's tag (`Val::StringProbe`), once the read checks it holds no nullish.
fn string_probe(cx: &Context<'_>, base: &Val, atom: u32) -> Option<Val> {
    let primitive = base.primitive_word() && super::heap::assume();
    match string_method(cx, &Val::Str, atom)? {
        Val::Closure(method) if primitive => Some(Val::StringProbe(method)),
        _ => None,
    }
}

/// The method the program stored on `String.prototype` as field `atom`, read from a string `base`.
pub(super) fn string_method(cx: &Context<'_>, base: &Val, atom: u32) -> Option<Val> {
    let prototype = cx.facts.intrinsic_prototype(Intrinsic::String)?;
    matches!(base, Val::Str | Val::Text(_))
        .then(|| cx.facts.method(prototype, atom).cloned())
        .flatten()
}

/// A field of a run-time string value (`Val::Str`) where the run has an exact fallback: its `length` and the
/// methods that read a unit, each of which checks the string is ASCII as it reads (`Emitter::string_length`); the
/// `length` of one that may be absent (`Val::NullishStr`), which checks it is present too.
fn string_field(base: &Val, name: Option<&str>) -> Option<Val> {
    let value = match (base, name?) {
        (Val::Str | Val::NullishStr, "length") => {
            Val::Int(IntRange::bounds(0, IntRange::FULL.max)?)
        }
        (Val::Str, name) => match name {
            "charCodeAt" => Val::CharCodeAt,
            "charAt" => Val::CharAt,
            "substring" => Val::Substring(Cut::Substring),
            "slice" => Val::Substring(Cut::Slice),
            "toString" | "valueOf" => Val::OwnString,
            _ => return None,
        },
        _ => return None,
    };
    super::heap::assume().then_some(value)
}

/// Whether a cut `cut` of a run-time string between `start` and `end` (one bound or none) is `substring`'s between
/// int32-narrowed bounds: a `slice` is where its only bound is an int32 at least 0.
fn cuts_alike(cut: Cut, start: &Val, end: &[Val]) -> bool {
    match cut {
        Cut::Substring => end.len() <= 1 && narrows_to_int32(start) && end.iter().all(narrows_to_int32),
        Cut::Slice => end.is_empty() && start.range().is_some_and(|range| range.min >= 0),
    }
}

/// Whether a value of kind `kind` serves as a string's unit or its index: an int32, or a Number whose read checks it
/// holds one (`Emitter::int32_or_restart`).
fn narrows_to_int32(kind: &Val) -> bool {
    matches!(kind.rank(), Some(RANK_INT32 | RANK_NUMBER))
}

/// `charCodeAt` of the Static `text` at an index of kind `index` (`None`: 0): the unit there, Static, at an index the
/// build holds; at an int32 index within the text, an int32 among its units; at any other int32 one, a Number (NaN
/// past either end).
fn text_unit(text: &str, index: Option<&Val>) -> Result<Val, String> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let range = match index {
        None => IntRange::singleton(0),
        Some(kind) if kind.rank() == Some(RANK_INT32) => kind.range().unwrap_or(IntRange::FULL),
        Some(kind) => return Err(format!("charCodeAt of {text:?} at {kind:?}")),
    };
    let within = usize::try_from(range.min)
        .ok()
        .zip(usize::try_from(range.max).ok())
        .filter(|(_, max)| *max < units.len());
    Ok(match within {
        Some((min, max)) => {
            let held = &units[min..=max];
            let (low, high) = (held.iter().min(), held.iter().max());
            low.zip(high)
                .and_then(|(low, high)| IntRange::bounds(i64::from(*low), i64::from(*high)))
                .map_or(Val::Number, Val::Int)
        }
        None => Val::Number,
    })
}

/// `charAt` of the Static `text` at an index of kind `index` (`None`: 0): the one-unit text there (`""` past either
/// end), Static, at an index the build holds; at any other int32 index of an ASCII text, a string value.
fn text_char(text: &str, index: Option<&Val>) -> Result<Val, String> {
    let range = match index {
        None => IntRange::singleton(0),
        Some(kind) if kind.rank() == Some(RANK_INT32) => kind.range().unwrap_or(IntRange::FULL),
        Some(kind) => return Err(format!("charAt of {text:?} at {kind:?}")),
    };
    if range.min != range.max {
        return text
            .is_ascii()
            .then_some(Val::Str)
            .ok_or_else(|| format!("charAt of {text:?} at {range:?}"));
    }
    let units: Vec<u16> = text.encode_utf16().collect();
    match usize::try_from(range.min).ok().and_then(|at| units.get(at)) {
        None => Ok(Val::Text("".into())),
        Some(unit) => String::from_utf16(&[*unit])
            .map(|unit| Val::Text(unit.as_str().into()))
            .map_err(|_| format!("charAt of {text:?} at a lone surrogate")),
    }
}

/// A field read's `value`, a `Length` holding to the frame slot its base came from (`holder`).
fn held(cx: &Context<'_>, pc: usize, instruction: WideInstruction, value: Val) -> Val {
    let base = match instruction.field_lookup() {
        Some(quench_runtime::bytecode::FieldLookup::Atom { base, .. }) => base.register_index(),
        _ => None,
    };
    match (value, base) {
        (Val::Length(bound), Some(base)) => Val::Length(super::kinds::Bound {
            holder: holder(cx, pc, base),
            ..bound
        }),
        (value, _) => value,
    }
}

/// The frame slot that holds the value `register` holds at `pc`: the home it was loaded from (`loaded_local`: a
/// local, a capture's, a field of `this`), else the register of the first read of its access path in its run
/// (`paths::first_read`), else the register itself. Every write of a slot ends its bounds (`kinds::unbind`).
pub(super) fn holder(cx: &Context<'_>, pc: usize, register: u16) -> u16 {
    let slot = loaded_local(cx, pc, register)
        .or_else(|| super::paths::first_read(cx, pc, register).map(usize::from))
        .unwrap_or(usize::from(register));
    let held = u16::try_from(slot)
        .ok()
        .filter(|slot| *slot != super::kinds::UNHELD)
        .unwrap_or(super::kinds::UNHELD);
    super::kinds::note_holder(held);
    held
}

/// Whether `instruction` is an operation the image leaves to the engine where the run has an exact fallback: it
/// restarts as the engine's run there (`Emitter::trap`), so nothing runs past it. An indexed read of a run-time
/// string, or of an object of classes (whose elements are fields no class lays out, or a `null` base's TypeError); a
/// throw of a value other than an error record, which no handler of the image catches as one; a read of a field some
/// classes of a union hold as a method and some as a field (`union::load_field`).
pub(super) fn traps(cx: &Context<'_>, state: &[Val], instruction: WideInstruction) -> bool {
    // A trap needs the run's exact fallback (`heap::assume`): without one, nothing traps, whatever the operands.
    if !super::heap::fallback() {
        return false;
    }
    let element = is_get_index_opcode(instruction)
        && operand(cx, state, instruction.operand_b()).is_ok_and(|base| {
            matches!(
                base,
                Val::Str | Val::Object(_) | Val::Ref(_) | Val::Union(..) | Val::Nullish(Some(_))
            )
        });
    let thrown = || {
        quench_runtime::staged::Operation::is_throw(instruction)
            && !matches!(
                state.get(usize::from(instruction.register_a())),
                Some(Val::Failure | Val::Unset) | None
            )
    };
    (element || thrown() || mixed_union_read(cx, state, instruction) || primitive_store(cx, state, instruction))
        && super::heap::assume()
}

/// Whether `instruction` reads a field of a union whose classes disagree on it (`union::load_field` declines).
fn mixed_union_read(cx: &Context<'_>, state: &[Val], instruction: WideInstruction) -> bool {
    let Some(quench_runtime::bytecode::FieldLookup::Atom { atom, base, .. }) =
        super::heap::field_lookup_if_role(instruction)
    else {
        return false;
    };
    let classes = match base.register_index().and_then(|at| state.get(usize::from(at))) {
        Some(Val::Union(classes, _)) => classes.get(),
        _ => return false,
    };
    let name = cx.program.atoms.get(atom as usize);
    is_get_field_opcode(instruction) && super::union::load_field(cx.facts, &classes, atom, name).is_err()
}

/// Whether `instruction` stores a field of a dynamic word that holds no object: a primitive's, which no later read
/// sees, or `null`'s TypeError.
fn primitive_store(cx: &Context<'_>, state: &[Val], instruction: WideInstruction) -> bool {
    instruction.op().traits().has(Traits::OWN_FIELD_WRITE)
        && super::heap::store_target(cx, state, instruction).is_ok_and(|target| target.primitive_word())
}

/// Whether `instruction` reads a field of a value the solve holds `null` or `undefined` (`heap::load_field`'s nullish
/// arm, whose read of word 0 faults): it raises its TypeError there, and nothing runs past it.
pub(super) fn faults(state: &[Val], instruction: WideInstruction) -> bool {
    let Some(quench_runtime::bytecode::FieldLookup::Atom { base, .. }) =
        super::heap::field_lookup_if_role(instruction)
    else {
        return false;
    };
    is_get_field_opcode(instruction)
        && base
            .register_index()
            .and_then(|register| state.get(usize::from(register)))
            .is_some_and(|base| matches!(base, Val::Null | Val::Undefined))
}

/// The element of `process.argv` a numeric index reads.
fn element(
    cx: &Context<'_>,
    pc: usize,
    state: &[Val],
    rels: &LeTable,
    instruction: WideInstruction,
) -> Result<Val, String> {
    let base = operand(cx, state, instruction.operand_b())?;
    // A `Below` index proves the read in bounds only of its own array (`bounded`); of any other it is the int32 it is.
    let key = super::kinds::index_kind(operand(cx, state, instruction.operand_c())?);
    if let Val::Arrays(sites) = &base {
        return union_element(cx, &sites.get(), key);
    }
    // An index the relations bound below the literal's length reads one of its values, as a `Below` index does.
    let array = instruction.register_b();
    let bounded = match (&base, instruction.operand_c().register_index()) {
        (Val::Array(function, site_pc), Some(key)) => trails::in_bounds(
            state,
            rels,
            key,
            Bound {
                site: (*function, *site_pc),
                holder: holder(cx, pc, array),
            },
        ),
        _ => false,
    };
    match (base, key) {
        (Val::Array(function, pc), _) if bounded => Ok(cx.facts.values((function, pc))),
        (Val::Argv, index) if index.rank().is_some() => Ok(Val::Argument),
        // At an index the build fixes, the element there; at one a range bounds, the join of those it may read.
        // A growing array's index must be one a comparison bounded below its length (`Val::Below`).
        // A growing array at a key no comparison bounded below its length: one of its values where the key names
        // one, else `undefined` (`Emitter::unbounded_element_plan` tests it against the length word).
        (Val::Array(function, pc), Val::Int(_) | Val::Number | Val::Real(..) | Val::Integer(_))
            if cx.facts.grown((function, pc)).is_some() =>
        {
            Ok(cx.facts.values((function, pc)).join(&Val::Undefined))
        }
        // An int32 in the literal's bounds, or absent (`undefined`, `null`: no element's name), reads one of the
        // elements it may name, or `undefined` (`Val::Optional`).
        (Val::Array(function, pc), Val::Optional(range, _))
            if cx.facts.grown((function, pc)).is_none() =>
        {
            Ok(
                super::union::masked_element(cx, (function, pc), masked(range)?)?
                    .join(&Val::Undefined),
            )
        }
        // An array of no element yet, which a later round may find a push grows: nothing so far.
        (Val::Array(function, pc), Val::Int(_))
            if cx.facts.element((function, pc), 0).is_none() =>
        {
            Ok(Val::Unset)
        }
        (Val::Array(function, pc), Val::Int(range)) => {
            // A key the kinds fix names its element.
            match fixed_index(cx, state, instruction.operand_c(), (function, pc)) {
                Some(index) => Ok(cx
                    .facts
                    .element((function, pc), index)
                    .cloned()
                    .unwrap_or(Val::Unset)),
                None if masked_within(cx, (function, pc), range) => {
                    super::union::masked_element(cx, (function, pc), masked(range)?)
                }
                // A key no fact bounds into the literal reads one of its elements where it lies inside, and
                // `undefined` past it (`Emitter::unbounded_element_plan` tests it against the length).
                None => Ok(cx.facts.values((function, pc)).join(&Val::Undefined)),
            }
        }
        // A Number key names an element where it is an integer inside the literal, else no element: `undefined`
        // (`Emitter::unbounded_element_plan` tests both).
        (Val::Array(function, pc), Val::Number | Val::Real(..) | Val::Integer(_))
            if cx.facts.grown((function, pc)).is_none() =>
        {
            Ok(cx.facts.values((function, pc)).join(&Val::Undefined))
        }
        (Val::Array(..), Val::Unset) => Ok(Val::Unset),
        // A base no round has solved yet (a field a construction this round has not published) reads nothing so far.
        (Val::Unset, _) => Ok(Val::Unset),
        (base, index) => Err(format!("an element of {base:?} at {index:?}")),
    }
}

/// Whether a key in `range` masked into a power of two stays inside the literal at `site` (`union::masked_element`).
pub(super) fn masked_within(cx: &Context<'_>, site: (u32, u32), range: IntRange) -> bool {
    let length = super::heap::literal_length(cx.bodies, cx.facts, site).unwrap_or(0);
    masked(range).is_ok_and(|mask| (mask as usize) < length)
}

/// The index a key operand holds where the build fixes it: the one int32 its kind holds where it is read, inside the
/// literal at `site`, so an element read at it needs no bounds test.
pub(super) fn fixed_index(
    cx: &Context<'_>,
    state: &[Val],
    key: Operand,
    site: (u32, u32),
) -> Option<usize> {
    let Ok(Val::Int(range)) = operand(cx, state, key) else {
        return None;
    };
    let index = usize::try_from(range.min).ok().filter(|_| range.min == range.max)?;
    (index < super::heap::literal_length(cx.bodies, cx.facts, site)?).then_some(index)
}

/// The largest index a range of indices reaches, where none is negative.
pub(super) fn masked(range: IntRange) -> Result<u32, String> {
    match range.min >= 0 {
        true => u32::try_from(range.max).map_err(|error| error.to_string()),
        false => Err("an element at an index the build does not know".into()),
    }
}

/// `state` on the branch of a comparison jump `taken` (the jump is taken where its comparison fails): each Number
/// operand narrowed by the interval the relation leaves it (`reals::narrow`), and each int32 operand narrowed by the
/// relation that holds on that branch (`narrow_int32`). `None` where that relation holds for no value of an int32
/// side: the branch is never taken, so the state does not reach its successor.
pub(super) fn bounded<'s>(
    cx: &Context<'_>,
    state: &'s [Val],
    (pc, instruction): (usize, WideInstruction),
    taken: bool,
) -> Option<Cow<'s, [Val]>> {
    if !quench_runtime::staged::meaning::is_jump_binary_false(instruction) {
        return Some(Cow::Borrowed(state));
    }
    let state = super::reals::narrow(cx, state, (pc, instruction), taken);
    Some(Cow::Owned(match relation(instruction, taken) {
        Some(relation) => narrow_int32(cx, state, pc, relation, taken)?,
        None => state,
    }))
}

/// The relation a comparison jump's branch holds, `low < high` (or `<=` where not `strict`) between its two operands:
/// the comparison's own where the branch is not `taken`, else its complement (`high <= low`, or `<`), where the
/// comparison fails. `None` for an operator that is no relation.
pub(super) fn relation(
    instruction: WideInstruction,
    taken: bool,
) -> Option<(Operand, Operand, bool)> {
    let operator = instruction.binary_operator_field();
    let (b, c) = (instruction.operand_b(), instruction.operand_c());
    let (low, high, strict) = match operator {
        op if op == B::LessThan as u32 => (b, c, true),
        op if op == B::GreaterThan as u32 => (c, b, true),
        op if op == B::LessEqualThan as u32 => (b, c, false),
        op if op == B::GreaterEqualThan as u32 => (c, b, false),
        _ => return None,
    };
    // Where the comparison fails, its complement holds: `!(low < high)` is `high <= low`.
    Some(if taken {
        (high, low, !strict)
    } else {
        (low, high, strict)
    })
}

/// `state` with each int32 side of the relation `(low, high, strict)` narrowed to the range it leaves on the branch
/// (`bounded`). An int32 or `undefined` where the relation holds: `undefined` (NaN) fails every relation, so it is the
/// int32. A low side at least 0 and below an array's length is an index in its bounds (`Val::Below`). Int32 operands
/// only, so no NaN makes both branches fail. `None` where a side's range is empty on the branch: no value of the side
/// holds the relation there, so the branch is never taken (an empty narrowing is not an unnarrowed side).
fn narrow_int32(
    cx: &Context<'_>,
    mut state: Vec<Val>,
    pc: usize,
    (low, high, strict): (Operand, Operand, bool),
    taken: bool,
) -> Option<Vec<Val>> {
    let int32 = |state: &[Val], side| match operand(cx, state, side).ok()? {
        Val::Optional(range, false) if !taken => Some(range),
        kind if kind.rank() == Some(RANK_INT32) => kind
            .range()
            .and_then(|range| range.intersect(IntRange::FULL)),
        // An integer past int32 compares exactly too (no NaN): its range narrows as an int32's does.
        Val::Integer(range) => Some(range),
        _ => None,
    };
    let (Some(below), Some(above)) = (int32(&state, low), int32(&state, high)) else {
        return Some(state);
    };
    let gap = i64::from(strict);
    let low_range = IntRange::bounds(i64::MIN, integral::below(above.max, gap))
        .and_then(|bound| below.intersect(bound))?;
    let high_range = IntRange::bounds(integral::above(below.min, gap), i64::MAX)
        .and_then(|bound| above.intersect(bound))?;
    let length = match operand(cx, &state, high) {
        Ok(Val::Length(bound)) if strict => Some(bound),
        _ => None,
    };
    for (side, range, length) in [(low, low_range, length), (high, high_range, None)] {
        let Some(register) = side.register_index() else {
            continue;
        };
        if let Some(kind) = narrowed_int32(operand(cx, &state, side).ok(), range, length) {
            set_narrowed(cx, pc, &mut state, register, kind);
        }
    }
    Some(state)
}

/// The kind an int32 side of kind `kind` takes narrowed to `range`: an index below the array length `length` it is
/// compared with, where it is at least 0, else an int32 (or an index of its own array) in the range.
fn narrowed_int32(kind: Option<Val>, range: IntRange, length: Option<Bound>) -> Option<Val> {
    Some(match (kind, length) {
        // An integer past int32 keeps its binary64 word: it narrows to an `Integer`, never to an int32 index.
        (Some(Val::Integer(_)), _) => Val::Integer(range),
        (_, Some(bound)) if range.min >= 0 => Val::Below(bound, range),
        (Some(Val::Int(_) | Val::Optional(..)), _) => Val::Int(range),
        (Some(Val::Below(bound, _)), _) => Val::Below(bound, range),
        _ => return None,
    })
}

/// Narrows `register` to `kind` on a branch, and the local it was loaded from and each register copied from it or to
/// it: they hold the same value until the comparison (`loaded_local`, `register_copies`).
pub(super) fn set_narrowed(
    cx: &Context<'_>,
    pc: usize,
    state: &mut [Val],
    register: u16,
    kind: Val,
) {
    // The local the register was loaded from holds the same value until the comparison.
    if let Some(local) = loaded_local(cx, pc, register) {
        state[local] = kind.clone();
    }
    // So does each register copied from it, or that it was copied from, with neither rewritten since.
    for copy in register_copies(cx, pc, register) {
        if let Some(slot) = state.get_mut(usize::from(copy)) {
            *slot = kind.clone();
        }
    }
    state[usize::from(register)] = kind;
}

fn unchanged_between(range: &[WideInstruction], a: u16, b: u16) -> bool {
    !range
        .iter()
        .any(|i| i.written_registers().any(|w| w == a || w == b))
}

/// The registers that hold `register`'s value at the comparison at `pc`: each a register copy (the catalog's
/// register-copy column) of it, or that it copies, in the block before `pc` (no jump lands between), with
/// neither register written again before the comparison.
pub(super) fn register_copies(cx: &Context<'_>, pc: usize, register: u16) -> Vec<u16> {
    let code = cx.bodies.code(cx.function);
    let lands = |at: usize| cx.bodies.lands(cx.function, at);
    let mut copies = Vec::new();
    let mut at = pc;
    while at > 0 && !lands(at) {
        at -= 1;
        let instruction = code[at];
        let copy = instruction.op().copies_register();
        let later = &code[at + 1..pc];
        if instruction.written_registers().any(|w| w == register) {
            // A copy into the register: its source holds the value too, where neither is written since.
            if let Some(from) = copy
                .then(|| instruction.register_b())
                .filter(|&from| from != register && unchanged_between(later, from, register))
            {
                copies.push(from);
            }
            break;
        }
        // A copy of the register into another: that one holds the value, where it is not written since.
        if copy
            && instruction.register_b() == register
            && unchanged_between(later, instruction.result_register(), register)
        {
            copies.push(instruction.result_register());
        }
    }
    copies
}

/// The home past the registers of the local that the instruction before `pc` in its block loaded into `register`,
/// where nothing between rewrote the register or the local and no jump lands between: the comparison at `pc` reads
/// the local's value, so what it proves of the register it proves of the local.
/// The register of the dynamic word the probe in `register` tested (`Val::StringProbe`), where the instruction before the
/// branch at `pc` read it and the branch is no landing.
pub(super) fn probed_word(cx: &Context<'_>, pc: usize, register: u16) -> Option<usize> {
    let read = cx.bodies.code(cx.function)[pc.checked_sub(1)?];
    let Some(quench_runtime::bytecode::FieldLookup::Atom { base, .. }) = super::heap::field_lookup_if_role(read) else {
        return None;
    };
    let tested = !cx.bodies.lands(cx.function, pc) && read.defined_register() == Some(register);
    let word = base.register_index().filter(|word| *word != register)?;
    tested.then_some(usize::from(word))
}

pub(super) fn loaded_local(cx: &Context<'_>, pc: usize, register: u16) -> Option<usize> {
    let code = cx.bodies.code(cx.function);
    let lands = |at: usize| cx.bodies.lands(cx.function, at);
    let mut at = pc;
    while at > 0 {
        if lands(at) {
            return None;
        }
        at -= 1;
        let instruction = code[at];
        let traits = instruction.op().traits();
        // A capture read is forwarded to its next read (`heap::capture_home`), so the bound holds there too.
        if traits.has(Traits::CAPTURE_LOAD) && instruction.result_register() == register {
            let home = super::heap::capture_home(cx, instruction)?;
            let rewritten = code[at + 1..pc].iter().any(|later| {
                later.op().traits().has(Traits::CAPTURE_STORE)
                    && (later.capture_depth(), later.capture_slot())
                        == (instruction.capture_depth(), instruction.capture_slot())
            });
            return (!rewritten).then_some(home);
        }
        // A read of `this`'s field is kept in its home (`heap::this_home`) until a store of the field or a call.
        if instruction.defined_register() == Some(register) && !traits.has(Traits::OWN_FIELD_WRITE)
        {
            if let Some(atom) = super::heap::this_atom(instruction) {
                let home = super::heap::this_home(cx, atom)?;
                let rewritten = code[at + 1..pc].iter().any(|later| {
                    super::heap::this_atom(*later) == Some(atom) || later.op().makes_script_call()
                });
                return (!rewritten).then_some(home);
            }
        }
        if traits.has(Traits::FRAME_LOCAL_LOAD) && instruction.result_register() == register {
            let slot = usize::from(quench_runtime::staged::window_slot(instruction.imm()));
            let rewritten = code[at + 1..pc].iter().any(|later| {
                later.op().traits().has(Traits::STORES_LOCAL_SLOT)
                    && usize::from(quench_runtime::staged::window_slot(later.imm())) == slot
            });
            return (!rewritten).then_some(cx.registers + slot);
        }
        if instruction
            .written_registers()
            .any(|written| written == register)
            || instruction.op().control_flow_layout()
                != quench_runtime::bytecode::ControlFlowLayout::Fallthrough
        {
            return None;
        }
    }
    None
}

/// The kind `++` or `--` defines: an int32 where the operand's range keeps the step inside int32's (a
/// branch's bound below another int32, a narrow integer), or where the run has an exact fallback, which checks the
/// step (`Overflow::Exit`, `Emitter::value_plan`); else a Number.
pub(super) fn inc_dec(state: &[Val], instruction: WideInstruction) -> Result<Val, String> {
    let kind = register(state, instruction.register_b())?;
    Ok(
        match (
            checked_present(B::Addition as u32, &kind, &STEP).unwrap_or(kind),
            instruction.boolean_flag(),
        ) {
            (kind @ (Val::Int(_) | Val::Below(..) | Val::Length(_)), Some(decrement)) => {
                let range = kind.range().unwrap_or(IntRange::FULL);
                match int32_step(range, decrement) {
                    Some(stepped) if stepped.fits_int32() => Val::Int(stepped),
                    _ if super::heap::assume() => Val::Int(IntRange::FULL),
                    _ => integer_step(range, decrement),
                }
            }
            (Val::Integer(range), Some(decrement)) => integer_step(range, decrement),
            // A Number-or-`undefined` with no `null` steps as its binary64: `undefined`'s NaN steps to NaN, as
            // ToNumeric(undefined) + 1 is.
            (Val::Number | Val::Real(..) | Val::NumberOptional(false), Some(_)) => Val::Number,
            (Val::Unset, _) => Val::Unset,
            (other, _) => return Err(format!("an update of {other:?}")),
        },
    )
}

/// The one an update adds or subtracts: the other operand of the sum it is (`checked_present`).
pub(super) const STEP: Val = Val::Int(IntRange { min: 1, max: 1 });

/// The range `++` (or, `decrement`, `--`) of an int32 in `range` steps to, `None` past the integers it holds.
fn int32_step(range: IntRange, decrement: bool) -> Option<IntRange> {
    let one = IntRange::singleton(1);
    match decrement {
        true => range.subtract(one),
        false => range.add(one),
    }
}

/// Whether `++` (or, `decrement`, `--`) of an int32 of `kind` may step past int32, which an int32 result checks.
pub(super) fn update_overflows(kind: &Val, decrement: bool) -> bool {
    matches!(kind, Val::Int(_) | Val::Below(..) | Val::Length(_))
        && !int32_step(kind.range().unwrap_or(IntRange::FULL), decrement)
            .is_some_and(|stepped| stepped.fits_int32())
}

/// An update's integer result past int32, as an `Integer`: a binary64 step of an `Integer` rounds to one
/// (`integral::arithmetic`), so a counter's range settles where rounding stops it instead of leaving the integers.
fn integer_step(range: IntRange, decrement: bool) -> Val {
    let operation = if decrement {
        NumberArithmetic::Subtract
    } else {
        NumberArithmetic::Add
    };
    integral::arithmetic(operation, range, IntRange::singleton(1)).map_or(Val::Number, Val::Integer)
}

/// `typeof x === TYPEOF_NAMES[index]` (`!==` where `negated`): a boolean the build knows of a kind that decides its
/// `typeof`, and a dynamic word's tag's answer, read where it runs (`Emitter::typeof_tested`).
fn typeof_tested(index: usize, negated: bool, operand: Val) -> Result<Val, String> {
    match operand {
        Val::Unset => Ok(Val::Unset),
        Val::Dynamic(..) => Ok(Val::Boolean),
        // A string or an absent value: no other name's test holds.
        Val::NullishStr
            if !["string", "object", "undefined"].contains(&quench_runtime::bytecode::TYPEOF_NAMES[index]) =>
        {
            Ok(Val::Bool(negated))
        }
        operand => {
            let name = typeof_name(&operand).ok_or_else(|| format!("typeof of {operand:?}"))?;
            Ok(Val::Bool(
                (quench_runtime::bytecode::TYPEOF_NAMES[index] == name) != negated,
            ))
        }
    }
}

fn unary(operator: u32, operand: Val) -> Result<Val, String> {
    if let Some((index, negated)) = quench_runtime::bytecode::typeof_test(operator) {
        return typeof_tested(index, negated, operand);
    }
    match (operand, operator) {
        (Val::Unset, _) => Ok(Val::Unset),
        // `typeof` of a kind that decides it: the text, which the build holds whole.
        (value, op) if op == U::Typeof as u32 => typeof_name(&value)
            .map(|name| Val::Text(name.into()))
            .ok_or_else(|| format!("typeof of {value:?}")),
        // A string chain's or a template's part: the part itself where ToString of it runs no guest code (a
        // primitive, which its piece converts where the concatenation is written).
        (value, op)
            if (op == quench_runtime::bytecode::UNARY_ADD_OPERAND_STRING
                || op == quench_runtime::bytecode::UNARY_TO_STRING_PRIMITIVE)
                && pieces_of(0, 0, value.clone()).is_ok() =>
        {
            Ok(value)
        }
        // `!x` of a kind that decides its truthiness is a boolean the build knows; of a boolean or an object that may
        // be null, the byte its truthiness row tests (`register_frame::logical_not`).
        (value, op) if op == U::LogicalNot as u32 && value.truth().is_some() => {
            Ok(Val::Bool(!value.truth().unwrap_or_default()))
        }
        (value, op)
            if op == U::LogicalNot as u32 && (value == Val::Boolean || value.is_pointer()) =>
        {
            Ok(Val::Boolean)
        }
        (Val::Argument, op) if op == U::UnaryPlus as u32 => Ok(Val::Number),
        (value, op) if op == U::UnaryPlus as u32 && value.rank().is_some() => Ok(value),
        // `-undefined` is NaN, a Number, as `-` of an `undefined` element's NaN is (`NumberOptional`'s own read).
        (value, op) if op == U::UnaryNegation as u32 && value.numeric_or_undefined() => {
            Ok(Val::Number)
        }
        // `~` of an int32 is an int32 (ToInt32 is the identity on it): `-x - 1` over its range.
        (value, op)
            if op == U::BitwiseNot as u32
                && value.rank() == Some(RANK_INT32)
                && !matches!(value, Val::Wrapped(_)) =>
        {
            let range = value.range().unwrap_or(IntRange::FULL);
            Ok(IntRange::bounds(-range.max - 1, -range.min - 1).map_or(INT32, Val::Int))
        }
        (value, op) => Err(format!("unary operator {op} of {value:?}")),
    }
}

/// The name `typeof` yields for a value of `kind`, where the kind decides it.
fn typeof_name(kind: &Val) -> Option<&'static str> {
    Some(match kind {
        Val::Undefined => "undefined",
        Val::Boolean | Val::Bool(_) => "boolean",
        Val::Text(_) | Val::Concat(_) | Val::Argument | Val::Bytes | Val::Str => "string",
        Val::Closure(_)
        | Val::Bound(_)
        | Val::Closures(_, false)
        | Val::Push(_)
        | Val::Pop(_)
        | Val::Join(_)
        | Val::Log
        | Val::LogBind
        | Val::Invoke(_)
        | Val::Apply(_)
        | Val::Constructor(_) => "function",
        kind if kind.host_method() => "function",
        kind if kind.rank().is_some() => "number",
        kind if kind.class().is_some() || kind.objects().is_some() => "object",
        Val::Null
        | Val::Array(..)
        | Val::Arrays(_)
        | Val::Prototype(_)
        | Val::Process
        | Val::Math
        | Val::Date
        | Val::Failure
        | Val::Console => "object",
        _ => return None,
    })
}

/// A binary operator's value: numeric arithmetic, or a string built by `+`.
fn binary(
    cx: &Context<'_>,
    pc: usize,
    instruction: WideInstruction,
    state: &[Val],
) -> Result<Val, String> {
    let (left, right) = (
        operand(cx, state, instruction.operand_b())?,
        operand(cx, state, instruction.operand_c())?,
    );
    let operator = instruction.binary_operator();
    // A value no round has solved yet (a call before its callee's return is known).
    if left == Val::Unset || right == Val::Unset {
        return Ok(Val::Unset);
    }
    // A comparison the kinds decide is a boolean the build holds; one a value test answers a Boolean.
    if let Some(holds) = decided(cx.facts, operator, &left, &right) {
        return Ok(Val::Bool(holds));
    }
    if tested_by_value(cx.facts, operator, &left, &right) {
        return Ok(Val::Boolean);
    }
    let (left, right) = numeric_pair(operator, &left, &right);
    // A comparison of words `comparison` reads (numbers, or addresses and `undefined`) is a Boolean.
    if compared_rank(operator, &left, &right).is_some() {
        return Ok(Val::Boolean);
    }
    if left.rank().is_some() && right.rank().is_some() {
        let constants = [
            constant_number(cx, instruction.operand_b()),
            constant_number(cx, instruction.operand_c()),
        ];
        let truncated = cx.bodies.truncated(cx.function, pc);
        return number(instruction, (&left, &right), constants, truncated)
            .map(|(_, kind)| kind)
            .ok_or_else(|| format!("binary operator {operator}"));
    }
    concatenation(pc, operator, left, right)
}

/// The string `+` at `pc` builds of `left` and `right`, where ToPrimitive leaves a string on a side; else it adds
/// (`undefined + 1` is NaN), which the build does not hold.
fn concatenation(pc: usize, operator: u32, left: Val, right: Val) -> Result<Val, String> {
    let stringy = |kind: &Val| {
        matches!(
            kind,
            Val::Text(_) | Val::Concat(_) | Val::Str | Val::Argument | Val::Bytes | Val::Failure
        )
    };
    if operator != B::Addition as u32 || !(stringy(&left) || stringy(&right)) {
        return Err(format!(
            "binary operator {operator} of {left:?} and {right:?}"
        ));
    }
    let mut pieces = pieces_of(pc, 0, left)?;
    pieces.extend(pieces_of(pc, 1, right)?);
    Ok(Val::Concat(pieces.into()))
}

/// The parts `value`, the `+` at `pc`'s operand `side` (0 left, 1 right), adds to its string.
fn pieces_of(pc: usize, side: u8, value: Val) -> Result<Vec<Piece>, String> {
    Ok(match value {
        Val::Text(text) => vec![Piece::Text(text.get())],
        Val::Concat(pieces) => pieces.get().to_vec(),
        Val::Undefined => vec![Piece::Text("undefined".into())],
        Val::Int(_)
        | Val::Number
        | Val::Real(..)
        | Val::Integer(_)
        | Val::Length(_)
        | Val::Below(..)
        | Val::Argument
        | Val::Optional(..)
        | Val::NumberOptional(_)
        | Val::Bytes => {
            vec![Piece::Value {
                pc: pc as u32,
                side,
                kind: value,
            }]
        }
        // An error's ToString (`Error.prototype.toString`): its text, built where the concatenation captures it
        // (`Emitter::error_text`). A string value: its bytes past its length word (`Emitter::capture`).
        Val::Str | Val::Failure => vec![Piece::Value {
            pc: pc as u32,
            side,
            kind: Val::Bytes,
        }],
        other => return Err(format!("a string of {other:?}")),
    })
}

/// The value a call defines: `console.log`'s `undefined`, or what a known closure returns.
pub(super) fn call(
    cx: &Context<'_>,
    state: &[Val],
    pc: usize,
    instruction: WideInstruction,
    out: &mut super::kinds::Out,
) -> Result<Val, String> {
    if instruction.direct_eval() {
        return Err("a direct eval".into());
    }
    let window = instruction.call_window();
    let arguments = (0..window.count)
        .map(|at| register(state, window.base + at))
        .collect::<Result<Vec<_>, _>>()?;
    match register(state, instruction.register_b())? {
        Val::Log => {
            for argument in &arguments {
                printable(argument)?;
            }
            Ok(Val::Undefined)
        }
        // A bound argument past `this` would prefix every line the bound function prints.
        Val::LogBind if arguments.len() <= 1 => Ok(Val::Log),
        Val::Matcher(method) => super::regexp::call(
            method,
            &register(state, instruction.register_c())?,
            &arguments,
        ),
        callee @ (Val::Closure(function) | Val::Bound(function)) => {
            let function = cx.bodies.callee(cx.function, pc, function);
            super::overwritten::observe(cx, pc, state, instruction, function);
            // A plain closure's call site can take a copy of it; a bound one's passes its maker's record.
            let site = matches!(callee, Val::Closure(_)).then_some((cx.function, pc as u32));
            // Its `this`: the receiver register (`undefined` for a plain call), as the engine reads it.
            let this = if reads_this(cx, function) {
                register(state, instruction.register_c())?
            } else {
                Val::Undefined
            };
            out.calls.push((function, arguments, this, site));
            // An async function's call answers its promise, which nothing here reads (`stdin_lines::admitted`).
            if cx.program.function(cx.bodies.origin(function)).is_async {
                return Ok(Val::Top);
            }
            Ok(cx
                .functions
                .get(function as usize)
                .and_then(Option::as_ref)
                .map_or(Val::Unset, |known| known.returns.clone()))
        }
        // One of a closure set: each function's call, the join of what they return.
        Val::Closures(functions, false) => {
            let mut returns = Val::Unset;
            for function in functions.get().iter().copied() {
                let this = if reads_this(cx, function) {
                    register(state, instruction.register_c())?
                } else {
                    Val::Undefined
                };
                out.calls.push((function, arguments.clone(), this, None));
                returns = returns.join(
                    &cx.functions
                        .get(function as usize)
                        .and_then(Option::as_ref)
                        .map_or(Val::Unset, |known| known.returns.clone()),
                );
            }
            Ok(returns)
        }
        Val::Method(atom) => {
            super::union::call(cx, state, pc, instruction, atom, arguments, &mut out.calls)
        }
        // `f.call(receiver, ...)`: `f`'s call with its first argument as `this` and the rest as its arguments.
        Val::Invoke(function) => {
            let function = cx.bodies.callee(cx.function, pc, function);
            let mut arguments = arguments.into_iter();
            let receiver = arguments.next().unwrap_or(Val::Undefined);
            let this = if reads_this(cx, function) {
                receiver
            } else {
                Val::Undefined
            };
            out.calls.push((
                function,
                arguments.collect(),
                this,
                Some((cx.function, pc as u32)),
            ));
            Ok(cx
                .functions
                .get(function as usize)
                .and_then(Option::as_ref)
                .map_or(Val::Unset, |known| known.returns.clone()))
        }
        // A method of `Number.prototype` formats its Number receiver at the digits its argument names, which a range
        // proves in the method's domain: a text an edge row writes.
        Val::NumberMethod(index) => {
            let receiver = register(state, instruction.register_c())?;
            let (_, _, least, most, absent) = NUMBER_METHODS[usize::from(index)];
            match (receiver, arguments.first()) {
                (Val::Unset, _) | (_, Some(Val::Unset)) => Ok(Val::Unset),
                (receiver, Some(Val::Int(digits)))
                    if receiver.rank().is_some() && digits.min >= least && digits.max <= most =>
                {
                    Ok(Val::Bytes)
                }
                (receiver, None | Some(Val::Undefined))
                    if receiver.rank().is_some() && absent.is_some() =>
                {
                    Ok(Val::Bytes)
                }
                (receiver, digits) => Err(format!(
                    "a Number method of {receiver:?} at digits {digits:?}"
                )),
            }
        }
        Val::Constructor(intrinsic) if super::heap::ERRORS.contains(&intrinsic) => {
            super::heap::failure(state, window)
        }
        // `String(value)` of a primitive is its text: the value as a concatenation's one part (`pieces_of`).
        Val::Constructor(Intrinsic::String) => match arguments.first() {
            None => Ok(Val::Text("".into())),
            Some(Val::Unset) => Ok(Val::Unset),
            Some(value) => Ok(Val::Concat(pieces_of(pc, 0, value.clone())?.into())),
        },
        // `text.charCodeAt(index)` of a text and an index the build holds: the code unit there, Static.
        Val::CharCodeAt => match (
            register(state, instruction.register_c())?,
            arguments.first(),
        ) {
            (Val::Unset, _) | (_, Some(Val::Unset)) => Ok(Val::Unset),
            (Val::Text(text), index) => text_unit(&text.get(), index),
            // A line's unit at an index a comparison proved below its length (`stdin_lines::LINE_SITE`).
            (Val::Line, Some(Val::Below(bound, _)))
                if *bound
                    == (Bound {
                        site: super::stdin_lines::LINE_SITE,
                        holder: holder(cx, pc, instruction.register_c()),
                    }) =>
            {
                Ok(Val::Int(super::stdin_lines::UNITS))
            }
            // A run-time string's unit at an int32 index (or a Number's exact one), which the read checks lies within
            // it, ASCII (`string_field`).
            (Val::Str, Some(index)) if narrows_to_int32(index) => Ok(Val::Int(
                IntRange::bounds(0, i64::from(super::text_units::ASCII_MAX))
                    .ok_or("no ASCII range")?,
            )),
            (receiver, _) => Err(format!("charCodeAt of {receiver:?}")),
        },
        // `String.fromCharCode(unit)` of one int32 its range proves ASCII, or of one number or int32-or-absent value
        // where the run has an exact fallback: the one-unit string of an ASCII unit, which the call checks it is unless
        // the range proved it (`Emitter::unit_string`).
        Val::FromCharCode => match arguments.as_slice() {
            [Val::Unset] => Ok(Val::Unset),
            [unit] if super::text_units::ascii_unit_kind(unit) => Ok(Val::Str),
            [unit]
                if (narrows_to_int32(unit) || matches!(unit, Val::Optional(..)))
                    && super::heap::assume() =>
            {
                Ok(Val::Str)
            }
            arguments => Err(format!("fromCharCode of {arguments:?}")),
        },
        Val::CharAt => match (
            register(state, instruction.register_c())?,
            arguments.first(),
        ) {
            (Val::Unset, _) | (_, Some(Val::Unset)) => Ok(Val::Unset),
            (Val::Text(text), index) => text_char(&text.get(), index),
            (Val::Str, Some(index)) if narrows_to_int32(index) => Ok(Val::Str),
            (receiver, _) => Err(format!("charAt of {receiver:?}")),
        },
        // `substring` of a run-time string between one or two int32-narrowed bounds (`Emitter::string_slice`).
        Val::Substring(cut) => match (
            register(state, instruction.register_c())?,
            arguments.as_slice(),
        ) {
            (Val::Unset, _) => Ok(Val::Unset),
            (_, bounds) if bounds.contains(&Val::Unset) => Ok(Val::Unset),
            (Val::Str, [start, end @ ..]) if cuts_alike(cut, start, end) => Ok(Val::Str),
            (receiver, bounds) => Err(format!("{cut:?} of {receiver:?} at {bounds:?}")),
        },
        Val::OwnString => match (register(state, instruction.register_c())?, arguments.as_slice()) {
            (Val::Unset, _) => Ok(Val::Unset),
            (Val::Str, []) => Ok(Val::Str),
            (receiver, arguments) => Err(format!("toString of {receiver:?} with {arguments:?}")),
        },
        // `substr(start)` of an edge row's ASCII string from a Static start at least 0: the bytes past it.
        Val::Substr => match (
            register(state, instruction.register_c())?,
            arguments.as_slice(),
        ) {
            (Val::Unset, _) | (_, [Val::Unset]) => Ok(Val::Unset),
            (Val::Bytes, [Val::Int(start)]) if start.min == start.max && start.min >= 0 => {
                Ok(Val::Bytes)
            }
            (receiver, arguments) => Err(format!("substr of {receiver:?} at {arguments:?}")),
        },
        // A builtin of the global object answers from its argument kinds (`builtins::call`).
        Val::Builtin(native) => builtins::call(
            native,
            &register(state, instruction.register_c())?,
            &arguments,
        ),
        // A function of `Math` reads the Numbers of its arguments (`to_number`) and answers one.
        Val::MathFunction(_) => {
            for argument in &arguments {
                to_number(cx, argument, &mut out.calls)?;
            }
            Ok(Val::Number)
        }
        // A push appends one value the array's words hold (a number or a pointer) to an array literal of no
        // elements, and answers its new length.
        Val::Push(site) => {
            let [value] = arguments.as_slice() else {
                return Err("a push of other than one value".into());
            };
            if cx.facts.element(site, 0).is_some() {
                return Err("a push to an array literal with elements".into());
            }
            // A number that may be absent is pushed as the word that keeps `undefined` and `null` apart
            // (`Emitter::pushed_word`).
            out.facts.push(site, &super::heap::pushed_kind(value)?);
            Ok(Val::Int(
                IntRange::bounds(1, IntRange::FULL.max).unwrap_or(IntRange::FULL),
            ))
        }
        // A pop removes a growing array's last value, a pointer or an int32-or-absent word, and answers it, or
        // `undefined` where none is left.
        Val::Pop(site) => {
            if !out.facts.popped.contains(&site) {
                out.facts.popped.push(site);
            }
            match cx.facts.grown(site) {
                None => Ok(Val::Unset),
                Some(values)
                    if (values.is_pointer() && !values.string())
                        || matches!(values.held_rank(), Some(RANK_INT32 | super::kinds::RANK_OPTIONAL)) =>
                {
                    Ok(values.join(&Val::Undefined))
                }
                Some(values) => Err(format!("a pop of values of {values:?}")),
            }
        }
        // A join of an array of strings with a Static separator (`,` where none is passed): one string.
        Val::Join(site) => {
            match arguments.as_slice() {
                [] | [Val::Text(_)] => {}
                other => return Err(format!("a join with {other:?}")),
            }
            match cx.facts.grown(site) {
                Some(Val::Str) => Ok(Val::Str),
                // No push joined yet this round (a later round's may): nothing so far.
                Some(Val::Unset) | None => Ok(Val::Unset),
                other => Err(format!("a join of an array of {other:?}")),
            }
        }
        Val::Unset => Ok(Val::Unset),
        callee => super::stdin_lines::call(cx, &callee, &arguments),
    }
}

/// Whether `function` reads its `this`: the engine's one fact of it (`bytecode::activation_reads_this`).
pub(super) fn reads_this(cx: &Context<'_>, function: u32) -> bool {
    quench_runtime::bytecode::activation_reads_this(
        cx.program,
        cx.program.function(cx.bodies.origin(function)),
    )
}

/// Whether `console.log` writes `value` as a residual line keeps it.
pub(super) fn printable(value: &Val) -> Result<(), String> {
    match value {
        Val::Text(_)
        | Val::Concat(_)
        | Val::Int(_)
        | Val::Length(_)
        | Val::Below(..)
        | Val::Argument
        | Val::Bytes
        | Val::Str
        | Val::Number
        | Val::Real(..)
        | Val::Integer(_)
        | Val::Undefined
        | Val::Bool(_)
        | Val::Boolean
        | Val::Unset => Ok(()),
        other => Err(format!("console.log of {other:?}")),
    }
}
