//! The headers of the growing arrays a function holds (`Variables::header`): each array's length word and values pointer,
//! held in variables where a loop keeps them, and loaded from the array's record elsewhere (`header_word`).
use super::super::heap::{GROWN_LENGTH, GROWN_VALUES};
use super::super::kinds::Val;
use super::super::lower::{Key, Variables};
use super::def;
use quench_layers::engine::closed;
use quench_layers::engine::closed_code::frontend::FunctionBuilder;
use quench_layers::engine::closed_code::ir;
use quench_runtime::staged::sealed;

/// Defines the header of the growing array `record` held in frame slot `slot`: its length word and values pointer.
pub(super) fn define_header(
    b: &mut FunctionBuilder<'_>,
    vars: &mut Variables,
    slot: usize,
    record: ir::Value,
) {
    let length = closed::field_read(
        b,
        record,
        sealed::Place::word(GROWN_LENGTH, sealed::Held::Int32),
    );
    let values = closed::field_read(
        b,
        record,
        sealed::Place::word(GROWN_VALUES, sealed::Held::Word),
    );
    def(b, vars, Key::GrownLength(slot), length);
    def(b, vars, Key::GrownValues(slot), values);
}

/// Reloads the header of every growing array `state` holds in a register: a call may have grown it. A register's
/// pointer is read from its variable, which holds the array on every path to the call (its kind says so).
pub(in crate::aot::residual) fn reload_headers(
    b: &mut FunctionBuilder<'_>,
    vars: &mut Variables,
    state: &[Val],
) {
    for (slot, kind) in state.iter().enumerate() {
        if vars.header(kind) {
            let var = vars.get(b, Key::Pointer(slot));
            let record = b.use_var(var);
            define_header(b, vars, slot, record);
        }
    }
}

/// The length word of the growing array in frame slot `slot`, from its header.
pub(in crate::aot::residual) fn grown_length_of(
    b: &mut FunctionBuilder<'_>,
    vars: &mut Variables,
    slot: usize,
) -> ir::Value {
    header_word(
        b,
        vars,
        slot,
        Key::GrownLength(slot),
        sealed::Place::word(GROWN_LENGTH, sealed::Held::Int32),
    )
}

/// A word of the header of the growing array in frame slot `slot`: inside a loop its variable `key` (`holds_headers`),
/// elsewhere a load from the array's record, so no header lives across the straight code between loops.
fn header_word(
    b: &mut FunctionBuilder<'_>,
    vars: &mut Variables,
    slot: usize,
    key: Key,
    place: sealed::Place,
) -> ir::Value {
    if vars.holds_headers() {
        let var = vars.get(b, key);
        return b.use_var(var);
    }
    let var = vars.get(b, Key::Pointer(slot));
    let record = b.use_var(var);
    closed::field_read(b, record, place)
}

/// The values pointer of the growing array in frame slot `slot`, from its header.
pub(in crate::aot::residual) fn grown_values_of(
    b: &mut FunctionBuilder<'_>,
    vars: &mut Variables,
    slot: usize,
) -> ir::Value {
    header_word(
        b,
        vars,
        slot,
        Key::GrownValues(slot),
        sealed::Place::word(GROWN_VALUES, sealed::Held::Word),
    )
}
