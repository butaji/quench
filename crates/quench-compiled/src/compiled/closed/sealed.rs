//! The sealed-record and element primitives a closed row emits without a frame: field, element and wide-unit reads and writes.
//! Field, element and variable accesses go through the lenses of `staged::optic` (and `VariableLens` below).
use super::*;
use quench_runtime::staged::optic::{ElementLens, FieldLens, Lens};

/// The Emit stage over `builder` for a row that needs no frame: a sealed record's place, read or written.
fn stage<'a, 'b>(builder: &'a mut Builder<'b>) -> Emit<'a, 'b> {
    Emit {
        builder,
        property_values: None,
        gate: None,
        payload: None,
    }
}

/// The next cell of a size class in the bump record at `record`, and whether it may be taken in line
/// (`staged::bump::cell_next`).
pub fn cell_next(
    builder: &mut Builder<'_>,
    record: ir::Value,
    run: staged::bump::CellRun,
) -> (ir::Value, ir::Value) {
    staged::bump::cell_next(&mut stage(builder), record, run)
}

/// Moves a size class's cursor in the bump record at `record` past `cell`, `size` bytes (`staged::bump::cell_bump`).
pub fn cell_bump(
    builder: &mut Builder<'_>,
    record: ir::Value,
    run: staged::bump::CellRun,
    (cell, size): (ir::Value, u64),
) {
    staged::bump::cell_bump(&mut stage(builder), record, run, cell, size)
}

/// The field at `place` of the sealed record `record` (`optic::FieldLens`).
pub fn field_read(
    builder: &mut Builder<'_>,
    record: ir::Value,
    place: staged::sealed::Place,
) -> ir::Value {
    FieldLens(place).get(&mut stage(builder), record)
}

/// Writes `value`, with the proof its store carries, to the field at `place` of the sealed record `record`
/// (`optic::FieldLens`).
pub fn field_write(
    builder: &mut Builder<'_>,
    record: ir::Value,
    place: staged::sealed::Place,
    value: quench_facts::held::StoredValue<ir::Value>,
) {
    FieldLens(place).put(&mut stage(builder), record, value);
}

/// The wide code unit at the non-negative int32 `index` of the units at `units` (`staged::code_units::wide_unit`).
pub fn wide_unit(
    builder: &mut Builder<'_>,
    units: ir::Value,
    index: ir::Value,
) -> ir::Value {
    staged::code_units::wide_unit(&mut object_slots::emit(builder), units, index)
}

/// The binary64 of the wide unit at the int32 `index` of the `count` units at `units`, NaN outside them
/// (`staged::code_units::unit_or_nan`).
pub fn unit_or_nan(
    builder: &mut Builder<'_>,
    units: ir::Value,
    index: ir::Value,
    count: i64,
) -> ir::Value {
    staged::code_units::unit_or_nan(&mut object_slots::emit(builder), units, index, count)
}

/// The bytes of an ASCII string past its first `start` (`staged::code_units::suffix`).
pub fn suffix(
    builder: &mut Builder<'_>,
    string: (ir::Value, ir::Value),
    start: i64,
) -> (ir::Value, ir::Value) {
    staged::code_units::suffix(&mut object_slots::emit(builder), string, start)
}

/// The address of record `index` of `count` records of `1 << shift` bytes from `records`, `outside` where `index` lies
/// outside them (`staged::code_units::record_or`).
pub fn record_or(
    builder: &mut Builder<'_>,
    records: ir::Value,
    index: ir::Value,
    layout: (i64, i64),
    outside: ir::Value,
) -> ir::Value {
    staged::code_units::record_or(&mut object_slots::emit(builder), records, index, layout, outside)
}

/// The element at `place` past `address` (`optic::ElementLens`).
pub fn element_read(
    builder: &mut Builder<'_>,
    address: ir::Value,
    place: staged::sealed::Place,
) -> ir::Value {
    ElementLens(place).get(&mut stage(builder), address)
}

/// Writes `value`, with the proof its store carries, to the element at `place` past `address` (`optic::ElementLens`).
pub fn element_write(
    builder: &mut Builder<'_>,
    address: ir::Value,
    place: staged::sealed::Place,
    value: quench_facts::held::StoredValue<ir::Value>,
) {
    ElementLens(place).put(&mut stage(builder), address, value);
}

/// The address of the word at the non-negative int32 `index` of the words at `base` (`staged::sealed::element`).
pub fn element(builder: &mut Builder<'_>, base: ir::Value, index: ir::Value) -> ir::Value {
    staged::sealed::element(&mut object_slots::emit(builder), base, index)
}

/// A register-kept field (`StorePlan::Variable`): the SSA variable its store defines. The whole is nothing (the variable
/// holds the part), so a get reads the variable and a put defines it with the value's word, under its proof.
#[derive(Clone, Copy)]
pub(super) struct VariableLens(pub(super) quench_emit::Variable);

impl<'a, 'b> Lens<Emit<'a, 'b>> for VariableLens {
    type Whole = ();
    type Part = ir::Value;

    fn get(&self, stage: &mut Emit<'a, 'b>, _whole: ()) -> ir::Value {
        stage.builder.use_var(self.0)
    }

    fn put(&self, stage: &mut Emit<'a, 'b>, _whole: (), part: quench_facts::held::StoredValue<ir::Value>) {
        stage.builder.def_var(self.0, part.word());
    }
}
