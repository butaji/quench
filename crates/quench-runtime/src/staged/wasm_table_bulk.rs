//! The Wasm table bulk operations, `table.fill`, `table.copy`, `table.init` and `table.grow`, written
//! once over `WasmTableBulk`. Each operation checks its ranges before any element is written, in the
//! order the operation takes them: a copy checks its destination, then its source; an `init` checks its
//! source (the element segment), then its destination. A grow's limit is the table's `maximum`, else
//! its index limit. The interpreter runs these rules on `ConcreteTableBulk`.

use super::wasm::{WasmStage, Width};
use crate::WasmTrap;
use crate::wasm::integer::I64BinaryOperator as Binary;

/// The size a grow answers where the table cannot grow: all ones, the `I64` word of -1.
pub const GROW_REFUSED: i64 = -1;

/// The mutable table a bulk operation writes, and the source it reads: another table, the table
/// itself, or an element segment, whose rows are the stage's to hold.
pub(crate) trait WasmTableBulk: WasmStage {
    /// The row of one element, as the table's mirror holds it (`TableTarget`).
    type Row: Copy;
    /// The flag that `extent` elements from `index` pass the end of the table written.
    fn table_range_exceeds(&mut self, index: Self::Word, extent: Self::Word) -> Self::Word;
    /// The flag that `extent` elements from `index` pass the end of the source the copy reads.
    fn source_range_exceeds(&mut self, index: Self::Word, extent: Self::Word) -> Self::Word;
    /// The table's length in elements, an `I64` word.
    fn table_length(&mut self) -> Self::Word;
    /// The most elements the table may grow to: its `maximum`, else its index limit.
    fn table_limit(&mut self) -> Self::Word;
    /// Writes `value`, whose row is `row`, to the `length` elements from `output`, which the rule has checked.
    fn table_fill(
        &mut self,
        output: Self::Word,
        value: Self::Word,
        row: Self::Row,
        length: Self::Word,
    );
    /// Copies the `length` elements of the source from `input` to the table from `output`, both ranges
    /// checked. Overlapping ranges of one table move as through a temporary buffer.
    fn table_transfer(&mut self, output: Self::Word, input: Self::Word, length: Self::Word);
    /// Grows the table to `length` elements, its new ones `value` with row `row`, where `allowed` is
    /// nonzero. Answers 1 where it grew, else 0 (refused by the host, or not allowed, with nothing changed).
    fn table_resize(
        &mut self,
        allowed: Self::Word,
        length: Self::Word,
        value: Self::Word,
        row: Self::Row,
    ) -> Self::Word;
}

/// A trap where the `extent` elements from `index` pass the end of the table written.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn check_table<S: WasmTableBulk>(
    stage: &mut S,
    index: S::Word,
    extent: S::Word,
) -> Result<(), S::Exit> {
    let past = stage.table_range_exceeds(index, extent);
    stage.trap_when(past, WasmTrap::OutOfBoundsTable)
}

/// A trap where the `extent` elements from `index` pass the end of the source.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn check_source<S: WasmTableBulk>(
    stage: &mut S,
    index: S::Word,
    extent: S::Word,
) -> Result<(), S::Exit> {
    let past = stage.source_range_exceeds(index, extent);
    stage.trap_when(past, WasmTrap::OutOfBoundsTable)
}

/// `table.fill`: the `length` elements from `output` take `value`, whose row is `row`; the range is
/// checked before any element is written.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn fill<S: WasmTableBulk>(
    stage: &mut S,
    output: S::Word,
    value: S::Word,
    row: S::Row,
    length: S::Word,
) -> Result<(), S::Exit> {
    check_table(stage, output, length)?;
    stage.table_fill(output, value, row, length);
    Ok(())
}

/// `table.copy`: the destination range is checked, then the source range, and only then do elements move.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn copy<S: WasmTableBulk>(
    stage: &mut S,
    output: S::Word,
    input: S::Word,
    length: S::Word,
) -> Result<(), S::Exit> {
    check_table(stage, output, length)?;
    check_source(stage, input, length)?;
    stage.table_transfer(output, input, length);
    Ok(())
}

/// `table.init`: the source (the element segment) range is checked, then the destination range, and
/// only then do elements move.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn init<S: WasmTableBulk>(
    stage: &mut S,
    output: S::Word,
    input: S::Word,
    length: S::Word,
) -> Result<(), S::Exit> {
    check_source(stage, input, length)?;
    check_table(stage, output, length)?;
    stage.table_transfer(output, input, length);
    Ok(())
}

/// `table.grow`: the table grows by `delta` elements, its new ones `value` with row `row`. The answer
/// is the size before, or all ones (-1) where the table cannot grow: past its limit, or refused.
/// A failed growth changes nothing and traps nothing.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn grow<S: WasmTableBulk>(
    stage: &mut S,
    delta: S::Word,
    value: S::Word,
    row: S::Row,
) -> S::Word {
    let size = stage.table_length();
    let limit = stage.table_limit();
    let target = stage.operate(Binary::Add, Width::I64, size, delta);
    let wrapped = stage.operate(Binary::LessUnsigned, Width::I64, target, size);
    let beyond = stage.operate(Binary::GreaterUnsigned, Width::I64, target, limit);
    let one = stage.constant(Width::I64, 1);
    let refused = stage.select(wrapped, one, beyond);
    let none = stage.constant(Width::I64, 0);
    let allowed = stage.operate(Binary::Equal, Width::I64, refused, none);
    let grown = stage.table_resize(allowed, target, value, row);
    let refused_size = stage.constant(Width::I64, GROW_REFUSED);
    stage.select(grown, size, refused_size)
}
