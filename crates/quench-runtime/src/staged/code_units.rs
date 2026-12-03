//! The code unit of a flat string at an index, as a staged read of its units: the one read the interpreter's string
//! builtins (`builtins::char_code_at`, `char_at_ascii`) and the b-jit's string rows (`heap_rows`) both run.

use super::Stage;
use super::machine::{Lane, MachineScalar, Unary};
use super::region::Region;

/// Bytes in a wide (16-bit) code unit.
pub(crate) const WIDE_UNIT_BYTES: u64 = 2;

/// The code unit at `index` of the flat string whose units start at `units`: two bytes a unit where `wide`, else one
/// byte (a narrow string's unit, zero-extended). The caller proves `index` inside the string.
#[inline(always)]
pub(crate) fn code_unit<S: Stage>(
    stage: &mut S,
    wide: bool,
    units: S::Word,
    index: S::Word,
) -> S::Word {
    let offset = stage.mul_imm(index, if wide { WIDE_UNIT_BYTES } else { 1 });
    let address = stage.add(units, offset);
    if wide {
        stage.load_u16(Region::HeapMeta.mutable(), address, 0)
    } else {
        stage.load_u8(Region::HeapMeta.mutable(), address, 0)
    }
}

/// The wide code unit at the int32 `index` (non-negative and inside by its fact) of the units at `units`, as an
/// int32: a borrowed line's unit, whose units are wide (`quench::aot`'s standard input lines).
#[inline(always)]
pub fn wide_unit<S: Stage + MachineScalar<Word = <S as Stage>::Word>>(
    stage: &mut S,
    units: <S as Stage>::Word,
    index: <S as Stage>::Word,
) -> <S as Stage>::Word {
    let index = stage.raw_unary(Unary::ZeroExtend(Lane::I64), index);
    let unit = code_unit(stage, true, units, index);
    stage.raw_unary(Unary::Narrow(Lane::I32), unit)
}
