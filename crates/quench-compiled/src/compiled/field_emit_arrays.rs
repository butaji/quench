//! Array and boxed-number emission for the native lanes: dense and double array views, element reads and writes, and the number boxing emitters.

use super::*;

/// Encode a Number result with `Value::number`'s integer, double and NaN
/// representations. A double with a fraction is its own bits, after one compare
/// with its truncation; a whole, signed-zero or NaN result takes the cold encoding.
pub fn emit_js_box_number(
    builder: &mut Builder<'_>,
    proof: quench_runtime::staged::Float64<ir::Value>,
) -> ir::Value {
    emit_js_box_number_word(builder, proof.word())
}

pub(super) fn emit_js_box_number_word(
    builder: &mut Builder<'_>,
    number: ir::Value,
) -> ir::Value {
    let (cold, join) = (builder.create_block(), builder.create_block());
    builder.set_cold_block(cold);
    let result = builder.append_block_param(join, types::I64);
    let mut stage = object_slots::emit(builder);
    let (whole_or_nan, bits) =
        quench_runtime::staged::value::number_bits_unless_whole(stage.machine(), number);
    quench_runtime::staged::emitted_words::branch_if(stage.machine(), whole_or_nan, (cold, &[]), (join, &[bits]));
    stage.builder.switch_to_block(cold);
    stage.builder.seal_block(cold);
    let encoded = quench_runtime::staged::value::number_word(stage.machine(), number);
    quench_runtime::staged::emitted_words::goto(stage.machine(), join, &[encoded]);
    builder.switch_to_block(join);
    builder.seal_block(join);
    result
}

/// The ToInt32 of `number`, natively below 2^63 in magnitude; beyond, infinities and NaN
/// leave through `exit` (`EXACT_I64_TRUNCATION_LIMIT`).
pub fn emit_number_to_int32(
    builder: &mut Builder<'_>,
    number: ir::Value,
    exit: ir::Block,
) -> ir::Value {
    // A double converted from an int32 is that int32's exact value, so its ToInt32 is the
    // int32 itself: no round trip through the double, no range guard.
    let number = builder.func().dfg.resolve_aliases(number);
    if let Some(def) = builder.func().dfg.value_def(number).inst()
        && builder.func().dfg.insts[def].opcode() == ir::Opcode::FcvtFromSint
        && let [integer] = builder.func().dfg.inst_args(def)
        && builder.func().dfg.value_type(*integer) == types::I32
    {
        return *integer;
    }
    let mut stage = object_slots::emit(builder);
    let (int32, exact) = quench_runtime::staged::int32::truncate_int32(stage.machine(), number);
    stage.guard(exact, exit);
    int32
}

/// Continue native code only when one guard holds. All failures share the exact-PC
/// VM fallback emitted after the direct path.
pub(super) fn emit_js_guard(
    builder: &mut Builder<'_>,
    condition: ir::Value,
    fallback: ir::Block,
) {
    let passed = builder.create_block();
    // The forced-deopt switch may arm this guard to fail every time: both successors leave.
    let taken = if forced_miss::next() { fallback } else { passed };
    quench_runtime::staged::emitted_words::branch_if(builder, condition, (taken, &[]), (fallback, &[]));
    builder.switch_to_block(passed);
    builder.seal_block(passed);
}

/// The emission proof a staged value operation carries: the decoder it was decoded under.
/// Not `Copy`: a proof is moved to the row it proves, and a re-read asks the plans again.
#[must_use]
pub enum EmitProof {
    Allocation,
    GlobalRead,
}
