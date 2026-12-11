//! The frame slots of a residual function's registers and locals: a value is defined in the variable of its kind, read
//! back in that kind, and the header of a growing array is its length word and values pointer.
use super::super::emit::Held;
use super::super::heap::{GROWN_LENGTH, GROWN_VALUES};
use super::super::kinds::{RANK_INT32, RANK_OPTIONAL, Val};
use super::super::lower::{Key, Variables};
use super::widen;
use quench_layers::engine::closed::{self};
use quench_layers::engine::closed_code::{self as code, frontend::FunctionBuilder, ir};
use quench_runtime::staged::sealed;

/// The value of a register a fast copy reads at its stepped value (`loop_step::StepRead`): the counter's int32 plus the
/// register's offset from it at this read. An int kind only, so the value is the register's int32 whole.
fn stepped_read(
    b: &mut FunctionBuilder<'_>,
    vars: &mut Variables,
    slot: usize,
    kind: &Val,
) -> Option<Held> {
    if !matches!(kind, Val::Int(_)) {
        return None;
    }
    let step = *vars
        .steps
        .iter()
        .find(|step| usize::from(step.slot) == slot)?;
    Some(Held::Number(
        counter_offset(b, vars, step.counter, step.rel, step.adjust),
        RANK_INT32,
    ))
}

/// The int32 `counter` (read here) plus `rel` (an int64) plus `adjust`: the value of a stepped register (`loop_step`),
/// which is int32 by its fact.
pub(in crate::aot::residual) fn counter_offset(
    b: &mut FunctionBuilder<'_>,
    vars: &mut Variables,
    counter: u16,
    rel: ir::Value,
    adjust: i64,
) -> ir::Value {
    let var = vars.get(b, Key::Numeric(usize::from(counter), RANK_INT32));
    let counter = b.use_var(var);
    let wide = code::sign_extended(b, counter);
    let value = code::sum(b, wide, rel);
    let value = code::offset(b, value, adjust);
    code::truncated(b, value)
}

/// The value register or local `slot` of kind `kind` holds.
pub(in crate::aot::residual) fn read_slot(
    b: &mut FunctionBuilder<'_>,
    vars: &mut Variables,
    slot: usize,
    kind: &Val,
) -> Held {
    if let Some(held) = stepped_read(b, vars, slot, kind) {
        return held;
    }
    let mut use_key = |key| {
        let var = vars.get(b, key);
        b.use_var(var)
    };
    match kind {
        kind if kind.held_pair() => {
            Held::Bytes(use_key(Key::Bytes(slot)), use_key(Key::Length(slot)))
        }
        kind if kind.is_pointer() => Held::Pointer(use_key(Key::Pointer(slot))),
        Val::Boolean | Val::StringProbe(_) => Held::Boolean(use_key(Key::Boolean(slot))),
        kind => kind.held_rank().map_or(Held::Known, |rank| {
            Held::Number(use_key(Key::Numeric(slot, rank)), rank)
        }),
    }
}

/// Defines register or local `slot` of kind `kind` as `held`, widened to the kind's rank. A growing array's header is
/// defined with its pointer (`define_header`).
pub(in crate::aot::residual) fn write_slot(
    b: &mut FunctionBuilder<'_>,
    vars: &mut Variables,
    slot: usize,
    kind: &Val,
    held: Held,
) {
    // A stepped register's value is its counter's form at each read (`stepped_read`), and at each exit (`exit_steps`).
    if vars.steps.iter().any(|step| usize::from(step.slot) == slot) {
        return;
    }
    match (kind, held) {
        (kind, Held::Bytes(bytes, length)) if kind.held_pair() => {
            def(b, vars, Key::Bytes(slot), bytes);
            def(b, vars, Key::Length(slot), length);
        }
        (kind, Held::Number(value, from)) => {
            if let Some(rank) = kind.held_rank() {
                let value = widen(b, value, from, rank);
                def(b, vars, Key::Numeric(slot, rank), value);
            }
        }
        // An int32-or-absent field's or element's load is its word (`object_emit::place`).
        (kind, Held::Pointer(value)) if kind.held_rank() == Some(RANK_OPTIONAL) => {
            def(b, vars, Key::Numeric(slot, RANK_OPTIONAL), value);
        }
        (kind, Held::Pointer(value)) if kind.is_pointer() => {
            def(b, vars, Key::Pointer(slot), value);
            if vars.header(kind) && vars.holds_headers() {
                define_header(b, vars, slot, value);
            }
        }
        (Val::Boolean | Val::StringProbe(_), Held::Boolean(value)) => {
            def(b, vars, Key::Boolean(slot), value)
        }
        _ => {}
    }
}

fn def(b: &mut FunctionBuilder<'_>, vars: &mut Variables, key: Key, value: ir::Value) {
    let var = vars.get(b, key);
    b.def_var(var, value)
}

/// Defines the header of the growing array `record` held in frame slot `slot`: its length word and values pointer.
fn define_header(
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
