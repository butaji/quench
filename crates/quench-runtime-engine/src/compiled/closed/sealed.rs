//! The sealed-record and element primitives a closed row emits without a frame: field, element and wide-unit reads and writes.
use super::*;

/// The Emit stage over `builder` for a row that needs no frame: a sealed record's place, read or written.
fn stage<'a, 'b>(builder: &'a mut FunctionBuilder<'b>) -> Emit<'a, 'b> {
    Emit {
        builder,
        property_values: None,
        gate: None,
        payload: None,
    }
}

/// The field at `place` of the sealed record `record` (`staged::sealed::read`).
pub fn field_read(
    builder: &mut FunctionBuilder<'_>,
    record: ir::Value,
    place: staged::sealed::Place,
) -> ir::Value {
    staged::sealed::read(&mut stage(builder), record, place)
}

/// Writes `value` to the field at `place` of the sealed record `record` (`staged::sealed::write`).
pub fn field_write(
    builder: &mut FunctionBuilder<'_>,
    record: ir::Value,
    place: staged::sealed::Place,
    value: ir::Value,
) {
    staged::sealed::write(&mut stage(builder), record, place, value)
}

/// The wide code unit at the non-negative int32 `index` of the units at `units` (`staged::code_units::wide_unit`).
pub fn wide_unit(
    builder: &mut FunctionBuilder<'_>,
    units: ir::Value,
    index: ir::Value,
) -> ir::Value {
    staged::code_units::wide_unit(&mut stage(builder), units, index)
}

/// The binary64 of the wide unit at the int32 `index` of the `count` units at `units`, NaN outside them
/// (`staged::code_units::unit_or_nan`).
pub fn unit_or_nan(
    builder: &mut FunctionBuilder<'_>,
    units: ir::Value,
    index: ir::Value,
    count: i64,
) -> ir::Value {
    staged::code_units::unit_or_nan(&mut stage(builder), units, index, count)
}

/// The bytes of an ASCII string past its first `start` (`staged::code_units::suffix`).
pub fn suffix(
    builder: &mut FunctionBuilder<'_>,
    string: (ir::Value, ir::Value),
    start: i64,
) -> (ir::Value, ir::Value) {
    staged::code_units::suffix(&mut stage(builder), string, start)
}

/// The address of record `index` of `count` records of `1 << shift` bytes from `records`, `outside` where `index` lies
/// outside them (`staged::code_units::record_or`).
pub fn record_or(
    builder: &mut FunctionBuilder<'_>,
    records: ir::Value,
    index: ir::Value,
    layout: (i64, i64),
    outside: ir::Value,
) -> ir::Value {
    staged::code_units::record_or(&mut stage(builder), records, index, layout, outside)
}

/// The element at `place` past `address` (`staged::sealed::read_element`).
pub fn element_read(
    builder: &mut FunctionBuilder<'_>,
    address: ir::Value,
    place: staged::sealed::Place,
) -> ir::Value {
    staged::sealed::read_element(&mut stage(builder), address, place)
}

/// Writes `value` to the element at `place` past `address` (`staged::sealed::write_element`).
pub fn element_write(
    builder: &mut FunctionBuilder<'_>,
    address: ir::Value,
    place: staged::sealed::Place,
    value: ir::Value,
) {
    staged::sealed::write_element(&mut stage(builder), address, place, value)
}

/// The address of the word at the non-negative int32 `index` of the words at `base` (`staged::sealed::element`).
pub fn element(builder: &mut FunctionBuilder<'_>, base: ir::Value, index: ir::Value) -> ir::Value {
    staged::sealed::element(&mut stage(builder), base, index)
}
