//! ToInt32 of a binary64 word, the one home of the conversion the residual and closed code emit: an exact
//! truncation where the magnitude lies inside the exact I64 range, else the modular conversion.
use super::machine::Staged;
use super::machine::{Binary, Lane, MachineFlow, MachineScalar, Relation, Unary};
use crate::number_format::{FRACTION_BITS, FRACTION_MASK, HIDDEN_BIT};

/// The mask of a binary64's biased exponent field, which holds the bits between the sign and the fraction.
const EXPONENT_FIELD_MASK: i64 = crate::float_layout::BINARY64.exponent_mask() as i64;
/// The bias a binary64's biased exponent carries, past the fraction's bits: `|number| = mantissa * 2^(biased - this)`.
const MANTISSA_SHIFT_BIAS: i64 = crate::float_layout::BINARY64.bias() as i64
    + crate::float_layout::BINARY64.fraction_bits as i64;
/// The mask of a shift count within the 64-bit word.
const MODULAR_SHIFT_MASK: i64 = i64::BITS as i64 - 1;
/// The width of the low word a modular ToInt32 keeps, in bits.
const LOW_WORD_BITS: i64 = i32::BITS as i64;

/// The ToInt32 candidate of the binary64 `number` by the exact I64 truncation: the low 32 bits of its
/// saturating I64 truncation, and whether `number` lies inside the exact range
/// (`EXACT_I64_TRUNCATION_LIMIT`); a caller leaves when the range does not hold. Returns `(int32, exact)`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn truncate_int32<M: MachineScalar>(machine: &mut M, number: M::Word) -> (M::Word, M::Word) {
    let magnitude = machine.raw_unary(Staged::WITNESS, Unary::FloatAbsolute, number);
    let bound = machine.raw_const(Staged::WITNESS,
        Lane::F64,
        crate::value::EXACT_I64_TRUNCATION_LIMIT.to_bits() as i64,
    );
    let exact = machine.raw_compare(Staged::WITNESS, Relation::FloatLess, magnitude, bound);
    let wide = machine.raw_unary(Staged::WITNESS, Unary::ToSignedSaturating(Lane::I64), number);
    (machine.raw_unary(Staged::WITNESS, Unary::Narrow(Lane::I32), wide), exact)
}

/// ToInt32 of the modular kind: the low 32 bits of the integer mantissa of the binary64 `number` shifted by its
/// exponent, signed, 0 once the shift passes them. It is the answer for every `number` `truncate_int32` leaves
/// (`exact` false): magnitudes at or past 2^63, infinities and NaN.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn modular_int32<M: MachineScalar>(machine: &mut M, number: M::Word) -> M::Word {
    let bits = machine.raw_unary(Staged::WITNESS, Unary::Bitcast(Lane::I64), number);
    let biased = machine.raw_binary_imm(Staged::WITNESS, Binary::ShiftRightUnsigned, bits, FRACTION_BITS as i64);
    let biased = machine.raw_binary_imm(Staged::WITNESS, Binary::And, biased, EXPONENT_FIELD_MASK);
    // The exponent of the mantissa read as an integer: `|number| = mantissa * 2^shift`.
    let shift = machine.raw_binary_imm(Staged::WITNESS, Binary::Sub, biased, MANTISSA_SHIFT_BIAS);
    let fraction = machine.raw_binary_imm(Staged::WITNESS, Binary::And, bits, FRACTION_MASK as i64);
    let mantissa = machine.raw_binary_imm(Staged::WITNESS, Binary::Or, fraction, HIDDEN_BIT as i64);
    let count = machine.raw_binary_imm(Staged::WITNESS, Binary::And, shift, MODULAR_SHIFT_MASK);
    let shifted = machine.raw_binary(Staged::WITNESS, Binary::ShiftLeft, mantissa, count);
    let zero = machine.raw_const(Staged::WITNESS, Lane::I64, 0);
    let within = machine.raw_compare_imm(Staged::WITNESS, Relation::SignedLess, shift, LOW_WORD_BITS);
    let low = machine.raw_select(Staged::WITNESS, within, shifted, zero);
    let negated = machine.raw_binary(Staged::WITNESS, Binary::Sub, zero, low);
    let negative = machine.raw_compare_imm(Staged::WITNESS, Relation::SignedLess, bits, 0);
    let signed = machine.raw_select(Staged::WITNESS, negative, negated, low);
    machine.raw_unary(Staged::WITNESS, Unary::Narrow(Lane::I32), signed)
}

/// ToInt32 of a binary64 `number` the caller proved within int32's range (`reals::int32_range` of the residual, where
/// NaN is 0): its truncation, the saturating conversion, which for such a number is the ToInt32 word with no range or
/// exactness test.
pub fn truncated_int32<M: MachineScalar>(machine: &mut M, number: M::Word) -> M::Word {
    machine.raw_unary(Staged::WITNESS, Unary::ToSignedSaturating(Lane::I32), number)
}

/// ToInt32 of the binary64 `number`, which leaves nowhere, as a branch rather than a select: the candidate
/// `truncate_int32` gives where `number` lies inside the exact range, else `modular_int32`. The two meet at a
/// parameter of the join, so the modular computation runs only for the magnitudes that need it.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn int32_of_double<M: MachineFlow>(machine: &mut M, number: M::Word) -> M::Word {
    let (small, exact) = truncate_int32(machine, number);
    let (exact_block, modular_block, join) = (
        machine.new_block(Staged::WITNESS),
        machine.new_block(Staged::WITNESS),
        machine.new_block(Staged::WITNESS),
    );
    let word = machine.block_parameter(Staged::WITNESS, join, Lane::I32);
    machine.branch_if(Staged::WITNESS, exact, (exact_block, &[]), (modular_block, &[]));
    machine.enter(Staged::WITNESS, exact_block);
    machine.goto(Staged::WITNESS, join, &[small]);
    machine.enter(Staged::WITNESS, modular_block);
    let large = modular_int32(machine, number);
    machine.goto(Staged::WITNESS, join, &[large]);
    machine.enter(Staged::WITNESS, join);
    word
}
