//! The code unit of a flat string at an index, as a staged read of its units: the one read the interpreter's string
//! string rows (`strings::string_char_code_at`, `strings::string_char_at`) and the b-jit's string
//! rows (`heap_rows`) both run.

use super::machine::Staged;
use super::Stage;
use super::machine::{Binary, Lane, Machine, MachineScalar, Relation, Unary};
use super::region::Region;

/// Bytes in a wide (16-bit) code unit.
pub const WIDE_UNIT_BYTES: u64 = 2;

/// The code unit at `index` of the flat string whose units start at `units`: two bytes a unit where `wide`, else one
/// byte (a narrow string's unit, zero-extended). The caller proves `index` inside the string.
#[cfg_attr(not(quench_unoptimized), inline(always))]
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn wide_unit<S: Stage + MachineScalar>(
    stage: &mut S,
    units: <S as Machine>::Word,
    index: <S as Machine>::Word,
) -> <S as Machine>::Word {
    let index = stage.raw_unary(Staged::WITNESS, Unary::ZeroExtend(Lane::I64), index);
    let unit = code_unit(stage, true, units, index);
    stage.raw_unary(Staged::WITNESS, Unary::Narrow(Lane::I32), unit)
}

/// The binary64 of the wide unit at the int32 `index` of the `count` units at `units`, NaN where `index` lies outside
/// them (`String.prototype.charCodeAt` where no fact proves the index inside): the read takes unit 0 there, so it stays
/// inside the units.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn unit_or_nan<S: Stage + MachineScalar>(
    stage: &mut S,
    units: <S as Machine>::Word,
    index: <S as Machine>::Word,
    count: i64,
) -> <S as Machine>::Word {
    let inside = stage.raw_compare_imm(Staged::WITNESS, Relation::UnsignedLess, index, count);
    let first = stage.raw_const(Staged::WITNESS, Lane::I32, 0);
    let read = stage.raw_select(Staged::WITNESS, inside, index, first);
    let unit = wide_unit(stage, units, read);
    let number = stage.raw_unary(Staged::WITNESS, Unary::FromSigned(Lane::F64), unit);
    let nan = stage.raw_const(Staged::WITNESS, Lane::F64, f64::NAN.to_bits() as i64);
    stage.raw_select(Staged::WITNESS, inside, number, nan)
}

/// The bytes of the ASCII string of `length` bytes at `bytes` past its first `start`: none where `start` lies past them
/// (`String.prototype.substr(start)`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn suffix<S: Stage + MachineScalar>(
    stage: &mut S,
    (bytes, length): (<S as Machine>::Word, <S as Machine>::Word),
    start: i64,
) -> (<S as Machine>::Word, <S as Machine>::Word) {
    let start = stage.raw_const(Staged::WITNESS, Lane::I64, start);
    let past = stage.raw_compare(Staged::WITNESS, Relation::UnsignedLess, length, start);
    let skipped = stage.raw_select(Staged::WITNESS, past, length, start);
    let rest = stage.raw_binary(Staged::WITNESS, Binary::Sub, length, skipped);
    (stage.raw_binary(Staged::WITNESS, Binary::Add, bytes, skipped), rest)
}

/// The address of record `index` of the `count` records of `1 << shift` bytes from `records`, `outside` where the int32
/// `index` lies outside them (`String.prototype.charAt` of a text the build holds: each record a one-unit string).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn record_or<S: Stage + MachineScalar>(
    stage: &mut S,
    records: <S as Machine>::Word,
    index: <S as Machine>::Word,
    (count, shift): (i64, i64),
    outside: <S as Machine>::Word,
) -> <S as Machine>::Word {
    let inside = stage.raw_compare_imm(Staged::WITNESS, Relation::UnsignedLess, index, count);
    let wide = stage.raw_unary(Staged::WITNESS, Unary::ZeroExtend(Lane::I64), index);
    let offset = stage.raw_binary_imm(Staged::WITNESS, Binary::ShiftLeft, wide, shift);
    let address = stage.raw_binary(Staged::WITNESS, Binary::Add, records, offset);
    stage.raw_select(Staged::WITNESS, inside, address, outside)
}
