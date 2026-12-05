//! The Number operations a tier decodes: one variant per row shape, with the operands and facts each row reads.

use super::*;

/// A Number operation `step` runs, with the operands a tier decoded.
#[derive(Clone, Copy)]
pub enum NumberOperation {
    /// Number x Number arithmetic with both operands in `domain`.
    Arithmetic {
        destination: Register,
        left: Operand,
        right: Operand,
        operation: NumberArithmetic,
        domain: Domain,
        overflow: Overflow,
        zero: NegativeZero,
    },
    /// Number x Number relation, producing its predicate word.
    Relation {
        left: Operand,
        right: Operand,
        relation: NumberRelation,
        domain: Domain,
    },
    /// Number x Number relation of two operands in `domain`, defining its Boolean in `destination`
    /// (a `Binary` of a relation operator, whose value is the Boolean the relation answers).
    RelationValue {
        destination: Register,
        left: Operand,
        right: Operand,
        relation: NumberRelation,
        domain: Domain,
    },
    /// Bitwise `operation` of two operands' ToInt32, defining the int32 it makes in `destination`
    /// (a `Binary` of a bitwise operator). A zero-fill shift of a negative dividend by a zero count
    /// is above `i32::MAX`, which no int32 holds: it leaves.
    Bitwise {
        destination: Register,
        left: Operand,
        right: Operand,
        operation: NumberBitwise,
    },
    /// `left % right` with both operands in `domain`. An int32 result that is no int32 (a
    /// zero divisor's NaN, a negative dividend's `-0`) leaves. A tier that proved the divisor no
    /// zero (`divisor_nonzero`) skips that test, and one whose consumers read no sign of a zero
    /// (`zero: Ignore`) keeps the int32 zero of a negative dividend.
    Remainder {
        destination: Register,
        left: Operand,
        right: Operand,
        domain: Domain,
        zero: NegativeZero,
        divisor_nonzero: bool,
    },
    /// `source ± 1` (`++`, or `--` where `decrement`) of an int32 `source`.
    IncDec {
        destination: Register,
        source: Register,
        decrement: bool,
        overflow: Overflow,
    },
    /// `+source` or `-source` of a Number `source`, in `domain`; any other value leaves.
    Unary {
        destination: Register,
        source: Operand,
        operation: NumberUnary,
        domain: Domain,
    },
    /// `~source` of an int32 `source`; any other value leaves.
    BitwiseNot {
        destination: Register,
        source: Operand,
    },
    /// ToNumeric of a Number `source` into `destination`; any other value leaves.
    ToNumeric {
        destination: Register,
        source: Register,
    },
    /// The Math function `operation` (`Math.sqrt`, `Math.abs`, ...) of a Number `source`, a
    /// double: `staged::math::float_unary`, the one definition the natives run. Any other value leaves.
    /// The b-jit's stencils run it; the runtime's natives call `float_unary` itself.
    #[cfg_attr(not(stencil_build), allow(dead_code))]
    Math {
        destination: Register,
        source: Operand,
        operation: super::super::math::FloatUnary,
    },
    /// `Math.max` (`maximum`) or `Math.min` of two Numbers, a double: `staged::math::float_extreme`.
    #[cfg_attr(not(stencil_build), allow(dead_code))]
    Extreme {
        destination: Register,
        left: Operand,
        right: Operand,
        maximum: bool,
    },
    /// `Math.imul` of two int32s: `staged::math::multiply`, the wrapping product. Any other value leaves.
    #[cfg_attr(not(stencil_build), allow(dead_code))]
    Imul {
        destination: Register,
        left: Operand,
        right: Operand,
    },
    /// The case slot of a `switch` over the dense int labels `minimum..=maximum` (`count` slots, the
    /// slot of label `i` at `i - minimum`): the slot of `source` where it is an int32 or an integral
    /// double in the run (`===` of that label), else `count`. Every value is decided: none leaves.
    IntCase {
        destination: Register,
        source: Operand,
        minimum: i32,
        maximum: i32,
        count: u16,
    },
}
