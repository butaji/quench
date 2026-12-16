//! The tagged Number of a closed register (`ClosedRep::Tagged`): the `Value` word of a Number whose integer subtype
//! its facts leave open. Boxing and unboxing run the staged rules the open depths share (`Stage::box_float`,
//! `value::int_word`, `value::is_kind`), so the closed world holds the same encoding the interpreter does.
use super::{Builder, ir};
use crate::compiled::object_slots::Emit;
use quench_edge::{Held, Pinned};
use quench_runtime::staged::closed_numbers;
use quench_runtime::staged::value;
use quench_runtime::value::Kind;
use quench_runtime::staged::{Float64, NumericStage as _, Stage as _};

/// The closed frame's stage over `builder`, with no property arena and no gate: the stage the tagged rules run on.
fn emit<'a, 'b>(builder: &'a mut Builder<'b>) -> Emit<'a, 'b> {
    Emit {
        builder,
        property_values: None,
        gate: None,
        payload: None,
    }
}

/// The tagged word of the int32 `int32` (`Value::int`): its zero-extended bits under the int tag.
pub(super) fn box_int(builder: &mut Builder<'_>, int32: ir::Value) -> ir::Value {
    let mut stage = emit(builder);
    let payload = stage.uextend32(int32);
    value::int_word(&mut stage, payload)
}

/// The tagged word of the binary64 `number`, preserving its float subtype (`Stage::box_float`).
pub(super) fn box_float(builder: &mut Builder<'_>, number: ir::Value) -> ir::Value {
    let mut stage = emit(builder);
    stage.box_float(Float64::by_fact(Held::pinned(number, Pinned::float64())))
}

/// The binary64 a tagged Number `word` holds: an int-tagged word's int32 widened exactly, a double-tagged word's bits.
/// The unboxing of a tagged Number, which a closed read of a Number takes.
pub(super) fn unbox_float(builder: &mut Builder<'_>, word: ir::Value) -> ir::Value {
    let mut stage = emit(builder);
    let is_int = value::is_kind(&mut stage, word, Kind::Int32);
    let int32 = stage.narrow(word);
    let widened = closed_numbers::widen(stage.machine(), int32);
    let bits = closed_numbers::number_from_bits(stage.machine(), word);
    stage.select(is_int, widened, bits)
}

/// Whether the tagged Number `word` is true: its binary64 is neither 0 nor NaN (`number_machine::number_truthy`).
pub(super) fn truthy(stage: &mut Emit<'_, '_>, word: ir::Value) -> ir::Value {
    let number = unbox_float(stage.builder, word);
    quench_runtime::staged::number_machine::number_truthy(stage, number)
}
