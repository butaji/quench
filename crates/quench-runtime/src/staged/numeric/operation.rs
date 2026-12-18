//! The Number operations a tier decodes: one variant per row shape, each carrying the payload that row reads.

use super::*;

/// A bound is either a live operand or an endpoint of a solved interval.
#[derive(Clone, Copy, Debug)]
pub enum Ceiling {
    Register(Register),
    Constant(i32),
}

/// A Number operation `step` runs, with the operands a tier decoded. Each payload is word-aligned
/// (`repr(C, align(8))`): a row moves its payload by value into the step, and a payload copied
/// at the decode's own word offsets stays forwarded from its stores, so the operator, domain and
/// operand kinds fold into the row; a 10-byte payload at two-byte alignment was copied across
/// two stores and reloaded from memory (crypto's int pair rows 19 -> 79 instructions).
#[derive(Clone, Copy)]
pub enum NumberOperation {
    Arithmetic(ArithmeticOperation),
    Relation(RelationOperation),
    RelationValue(RelationValueOperation),
    /// Mask a proven int32, optionally clipping it to an inclusive ceiling first.
    Mask { destination: Register, source: Register, ceiling: Option<Ceiling>, mask: i32 },
    Bitwise(BitwiseOperation),
    Remainder(RemainderOperation),
    IncDec(IncDecOperation),
    Unary(UnaryOperation),
    BitwiseNot(BitwiseNotOperation),
    ToNumeric(ToNumericOperation),
    #[cfg_attr(not(stencil_build), allow(dead_code))]
    Math(MathOperation),
    #[cfg_attr(not(stencil_build), allow(dead_code))]
    Extreme(ExtremeOperation),
    #[cfg_attr(not(stencil_build), allow(dead_code))]
    Imul(ImulOperation),
    IntCase(IntCaseOperation),
}

/// Number x Number arithmetic with both operands in `domain`.
#[derive(Clone, Copy)]
#[repr(C, align(8))]
pub struct ArithmeticOperation {
    pub destination: Register,
    pub left: Operand,
    pub right: Operand,
    pub operation: NumberArithmetic,
    pub domain: Domain,
    pub overflow: Overflow,
    pub zero: NegativeZero,
    pub mode: ArithmeticMode,
}

/// Number x Number relation, producing its predicate word.
#[derive(Clone, Copy)]
#[repr(C, align(8))]
pub struct RelationOperation {
    pub left: Operand,
    pub right: Operand,
    pub relation: NumberRelation,
    pub domain: Domain,
}

/// Number x Number relation of two operands in `domain`, defining its Boolean in `destination`
/// (a `Binary` of a relation operator, whose value is the Boolean the relation answers).
#[derive(Clone, Copy)]
#[repr(C, align(8))]
pub struct RelationValueOperation {
    pub destination: Register,
    pub left: Operand,
    pub right: Operand,
    pub relation: NumberRelation,
    pub domain: Domain,
    /// For an equality, whether it is strict (`===`, `!==`): two Numbers compare alike either way, and a pair that
    /// is not two Numbers takes the equality of any two operands (`compare::equality`).
    pub strict: bool,
}

/// Bitwise `operation` of two operands' ToInt32, defining the int32 it makes in `destination`
/// (a `Binary` of a bitwise operator). A zero-fill shift of a negative dividend by a zero count
/// is above `i32::MAX`, which no int32 holds: it leaves. In `Exact` mode (an integer operator
/// over 64-bit integers, Lua's `&`, `|`, `~`) only int32 operands are its own, whose result is
/// the int32 one; any other operand leaves to the VM's exact integers.
#[derive(Clone, Copy)]
#[repr(C, align(8))]
pub struct BitwiseOperation {
    pub destination: Register,
    pub left: Operand,
    pub right: Operand,
    pub operation: NumberBitwise,
    pub mode: ArithmeticMode,
}

/// `left % right` with both operands in `domain`. An int32 result that is no int32 (a
/// zero divisor's NaN, a negative dividend's `-0`) leaves. A tier that proved the divisor no
/// zero (`divisor_nonzero`) skips that test, and one whose consumers read no sign of a zero
/// (`zero: Ignore`) keeps the int32 zero of a negative dividend.
#[derive(Clone, Copy)]
#[repr(C, align(8))]
pub struct RemainderOperation {
    pub destination: Register,
    pub left: Operand,
    pub right: Operand,
    pub domain: Domain,
    pub zero: NegativeZero,
    pub divisor_nonzero: bool,
    pub mode: ArithmeticMode,
}

/// `source ± 1` (`++`, or `--` where `decrement`) of an int32 `source`.
#[derive(Clone, Copy)]
#[repr(C, align(8))]
pub struct IncDecOperation {
    pub destination: Register,
    pub source: Register,
    pub decrement: bool,
    pub overflow: Overflow,
}

/// `+source` or `-source` of a Number `source`, in `domain`; any other value leaves.
#[derive(Clone, Copy)]
#[repr(C, align(8))]
pub struct UnaryOperation {
    pub destination: Register,
    pub source: Operand,
    pub operation: NumberUnary,
    pub domain: Domain,
    pub mode: ArithmeticMode,
}

/// `~source` of an int32 `source`; any other value leaves.
#[derive(Clone, Copy)]
#[repr(C, align(8))]
pub struct BitwiseNotOperation {
    pub destination: Register,
    pub source: Operand,
}

/// ToNumeric of a Number `source` into `destination`; any other value leaves.
#[derive(Clone, Copy)]
#[repr(C, align(8))]
pub struct ToNumericOperation {
    pub destination: Register,
    pub source: Register,
}

/// The Math function `operation` (`Math.sqrt`, `Math.abs`, ...) of a Number `source`, a
/// double: `staged::math::float_unary`, the one definition the natives run. Any other value leaves.
/// The b-jit's stencils run it; the runtime's natives call `float_unary` itself.
#[derive(Clone, Copy)]
#[repr(C, align(8))]
pub struct MathOperation {
    pub destination: Register,
    pub source: Operand,
    pub operation: super::super::math::FloatUnary,
    pub mode: ArithmeticMode,
}

/// `Math.max` (`maximum`) or `Math.min` of two Numbers, a double: `staged::math::float_extreme`.
#[derive(Clone, Copy)]
#[repr(C, align(8))]
pub struct ExtremeOperation {
    pub destination: Register,
    pub left: Operand,
    pub right: Operand,
    pub maximum: bool,
    pub mode: ArithmeticMode,
}

/// `Math.imul` of two int32s: `staged::math::multiply`, the wrapping product. Any other value leaves.
#[derive(Clone, Copy)]
#[repr(C, align(8))]
pub struct ImulOperation {
    pub destination: Register,
    pub left: Operand,
    pub right: Operand,
}

/// The case slot of a `switch` over the dense int labels `minimum..=maximum` (`count` slots, the
/// slot of label `i` at `i - minimum`): the slot of `source` where it is an int32 or an integral
/// double in the run (`===` of that label), else `count`. Every value is decided: none leaves.
#[derive(Clone, Copy)]
#[repr(C, align(8))]
pub struct IntCaseOperation {
    pub destination: Register,
    pub source: Operand,
    pub minimum: i32,
    pub maximum: i32,
    pub count: u16,
}
