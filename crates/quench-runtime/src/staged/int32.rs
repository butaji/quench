//! ToInt32 of a binary64 word, the one home of the conversion the residual and closed code emit: an exact
//! truncation where the magnitude lies inside the exact I64 range, else the modular conversion.
use super::machine::{Binary, Lane, MachineFlow, MachineScalar, Relation, Unary};

/// The ToInt32 candidate of the binary64 `number` by the exact I64 truncation: the low 32 bits of its
/// saturating I64 truncation, and whether `number` lies inside the exact range
/// (`EXACT_I64_TRUNCATION_LIMIT`); a caller leaves when the range does not hold. Returns `(int32, exact)`.
#[inline(always)]
pub fn truncate_int32<M: MachineScalar>(machine: &mut M, number: M::Word) -> (M::Word, M::Word) {
    let magnitude = machine.raw_unary(Unary::FloatAbsolute, number);
    let bound = machine.raw_const(
        Lane::F64,
        crate::value::EXACT_I64_TRUNCATION_LIMIT.to_bits() as i64,
    );
    let exact = machine.raw_compare(Relation::FloatLess, magnitude, bound);
    let wide = machine.raw_unary(Unary::ToSignedSaturating(Lane::I64), number);
    (machine.raw_unary(Unary::Narrow(Lane::I32), wide), exact)
}

/// ToInt32 of the modular kind: the low 32 bits of the integer mantissa of the binary64 `number` shifted by its
/// exponent, signed, 0 once the shift passes them. It is the answer for every `number` `truncate_int32` leaves
/// (`exact` false): magnitudes at or past 2^63, infinities and NaN.
#[inline(always)]
pub fn modular_int32<M: MachineScalar>(machine: &mut M, number: M::Word) -> M::Word {
    let bits = machine.raw_unary(Unary::Bitcast(Lane::I64), number);
    let biased = machine.raw_binary_imm(Binary::ShiftRightUnsigned, bits, 52);
    let biased = machine.raw_binary_imm(Binary::And, biased, 0x7ff);
    // The exponent of the mantissa read as an integer: `|number| = mantissa * 2^shift`.
    let shift = machine.raw_binary_imm(Binary::Sub, biased, 1075);
    let fraction = machine.raw_binary_imm(Binary::And, bits, (1_i64 << 52) - 1);
    let mantissa = machine.raw_binary_imm(Binary::Or, fraction, 1_i64 << 52);
    let count = machine.raw_binary_imm(Binary::And, shift, 63);
    let shifted = machine.raw_binary(Binary::ShiftLeft, mantissa, count);
    let zero = machine.raw_const(Lane::I64, 0);
    let within = machine.raw_compare_imm(Relation::SignedLess, shift, 32);
    let low = machine.raw_select(within, shifted, zero);
    let negated = machine.raw_binary(Binary::Sub, zero, low);
    let negative = machine.raw_compare_imm(Relation::SignedLess, bits, 0);
    let signed = machine.raw_select(negative, negated, low);
    machine.raw_unary(Unary::Narrow(Lane::I32), signed)
}

/// ToInt32 of a binary64 `number` the caller proved within int32's range (`reals::int32_range` of the residual, where
/// NaN is 0): its truncation, the saturating conversion, which for such a number is the ToInt32 word with no range or
/// exactness test.
#[inline(always)]
pub fn truncated_int32<M: MachineScalar>(machine: &mut M, number: M::Word) -> M::Word {
    machine.raw_unary(Unary::ToSignedSaturating(Lane::I32), number)
}

/// ToInt32 of the binary64 `number`, which leaves nowhere, as a branch rather than a select: the candidate
/// `truncate_int32` gives where `number` lies inside the exact range, else `modular_int32`. The two meet at a
/// parameter of the join, so the modular computation runs only for the magnitudes that need it.
#[inline(always)]
pub fn int32_of_double<M: MachineFlow>(machine: &mut M, number: M::Word) -> M::Word {
    let (small, exact) = truncate_int32(machine, number);
    let (exact_block, modular_block, join) = (
        machine.new_block(),
        machine.new_block(),
        machine.new_block(),
    );
    let word = machine.block_parameter(join, Lane::I32);
    machine.branch_if(exact, (exact_block, &[]), (modular_block, &[]));
    machine.enter(exact_block);
    machine.goto(join, &[small]);
    machine.enter(modular_block);
    let large = modular_int32(machine, number);
    machine.goto(join, &[large]);
    machine.enter(join);
    word
}
