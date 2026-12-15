//! The representations of a Number-or-absent value: `constant` and `scalar_machine` are the builder entries that
//! differ from `quench_runtime::staged::closed_numbers`, whose other rules `closed_code` re-exports as they are.
use super::*;
use crate::compiled::emit_machine::of_in_lane;
use quench_emit::Builder;
use quench_runtime::staged::closed_numbers as staged;

/// The integer constant `bits` of type `ty` (an int32, a word, a byte).
pub fn constant(builder: &mut Builder<'_>, ty: ir::Type, bits: i64) -> ir::Value {
    staged::constant(builder, of_in_lane(ty), bits)
}

/// `builder` as the scalar machine the staged rows are written over (`staged::machine`), so a
/// code generator outside the engine runs a staged row (`staged::value::exact_int32`) rather
/// than a copy of it.
pub fn scalar_machine<'a, 'b>(
    builder: &'a mut Builder<'b>,
) -> &'a mut impl quench_runtime::staged::machine::MachineScalar<Word = ir::Value> {
    builder
}
