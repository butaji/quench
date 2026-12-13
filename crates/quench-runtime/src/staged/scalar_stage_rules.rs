//! Staged rules of the scalar family's Wasm operator layer (`MachineStage`) and the direct call the native
//! object's entry makes. Each rule is written once over the machine traits; its primitives are the
//! `emitted_words` rules, which are the only callers of `Staged::WITNESS` for the scalar primitives.

use super::emitted_words::{binary, compare, compare_imm, constant, lane, select, unary};
#[cfg(not(stencil_build))]
use super::machine::MachineAccess;
use super::machine::{Binary, Lane, MachineOperator, MachineScalar, Relation, Staged, Unary};
use super::wasm_float::{Float, Truncation, truncation_limits};
use crate::wasm::integer::{I64BinaryOperator as IntegerBinary, I64UnaryOperator as IntegerUnary};

/// The `I32` flag word of a comparison's flag `flag` (0 or 1).
fn flag_word<M: MachineScalar>(m: &mut M, flag: M::Word) -> M::Word {
    unary(m, Unary::ZeroExtend(Lane::I32), flag)
}

/// The `I32` flag word of `relation` on `left` and `right`.
pub fn comparison<M: MachineScalar>(
    m: &mut M,
    relation: Relation,
    left: M::Word,
    right: M::Word,
) -> M::Word {
    let flag = compare(m, relation, left, right);
    flag_word(m, flag)
}

/// `MIN % -1` is 0; the machine division would fault, so the divisor is 1 there.
fn signed_remainder<M: MachineScalar>(m: &mut M, left: M::Word, right: M::Word) -> M::Word {
    let lane = lane(m, left);
    let minus_one = constant(m, lane, -1);
    let negative_one = compare(m, Relation::Equal, right, minus_one);
    let one = constant(m, lane, 1);
    let divisor = select(m, negative_one, one, right);
    binary(m, Binary::RemainderSigned, left, divisor)
}

/// The low bits of `value` as `narrow`, sign-extended back to its width.
fn sign_extend<M: MachineScalar>(m: &mut M, narrow: Lane, value: M::Word) -> M::Word {
    let wide = lane(m, value);
    let low = unary(m, Unary::Narrow(narrow), value);
    unary(m, Unary::SignExtend(wide), low)
}

/// A signed or unsigned integer binary operator by its machine row: a comparison yields its flag word.
pub fn operate<M: MachineScalar>(
    m: &mut M,
    operator: IntegerBinary,
    left: M::Word,
    right: M::Word,
) -> M::Word {
    match operator.machine() {
        MachineOperator::Relation(relation) => comparison(m, relation, left, right),
        MachineOperator::Binary(operation) => binary(m, operation, left, right),
        MachineOperator::SignedRemainder => signed_remainder(m, left, right),
    }
}

/// An integer unary operator by its machine row: `EqualZero` yields its flag word.
pub fn operate_unary<M: MachineScalar>(
    m: &mut M,
    operator: IntegerUnary,
    value: M::Word,
) -> M::Word {
    match operator {
        IntegerUnary::EqualZero => {
            let flag = compare_imm(m, Relation::Equal, value, 0);
            flag_word(m, flag)
        }
        IntegerUnary::LeadingZeros => unary(m, Unary::LeadingZeros, value),
        IntegerUnary::TrailingZeros => unary(m, Unary::TrailingZeros, value),
        IntegerUnary::PopulationCount => unary(m, Unary::PopulationCount, value),
        IntegerUnary::ExtendSigned8 => sign_extend(m, Lane::I8, value),
        IntegerUnary::ExtendSigned16 => sign_extend(m, Lane::I16, value),
        IntegerUnary::ExtendSigned32 => sign_extend(m, Lane::I32, value),
    }
}

/// The flag that the float `value` truncates outside the integers of `truncation`, against the bounds of the
/// integers, in the double precision both float widths promote to exactly.
pub fn truncation_overflows<M: MachineScalar>(
    m: &mut M,
    truncation: Truncation,
    value: M::Word,
) -> M::Word {
    let wide = match truncation.float {
        Float::F32 => unary(m, Unary::Promote, value),
        Float::F64 => value,
    };
    let truncated = unary(m, Unary::Truncate, wide);
    let (lower, limit) = truncation_limits(truncation.width.bits(), truncation.signed);
    let lower = constant(m, Lane::F64, lower.to_bits() as i64);
    let limit = constant(m, Lane::F64, limit.to_bits() as i64);
    let below = compare(m, Relation::FloatLess, truncated, lower);
    let above = compare(m, Relation::FloatGreaterEqual, truncated, limit);
    let overflow = binary(m, Binary::Or, below, above);
    flag_word(m, overflow)
}

/// The direct call of the code at `target` on `arguments`, all of its results (a native object's entry).
#[cfg(not(stencil_build))]
pub fn call_direct<M: MachineAccess>(
    m: &mut M,
    target: M::Function,
    arguments: &[M::Word],
) -> Vec<M::Word> {
    m.call_function(Staged::WITNESS, target, arguments)
}
