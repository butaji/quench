//! Array and boxed-number emission for the native lanes: dense and double array views, element reads and writes, and the number boxing emitters.

use super::*;



// The boxes `emit_js_box_number` made while a lowering records them (`record_boxed_numbers`):
// each tagged result with the binary64 word it boxed, which dominates it. A lowering that reads
// the Number back takes that word (`State::proofs.numbers`) instead of unboxing.
thread_local! {
    static BOXED_NUMBERS: std::cell::RefCell<Option<Vec<(ir::Value, quench_runtime::staged::Float64<ir::Value>)>>> = const { std::cell::RefCell::new(None) };
}



/// Encode a Number result with `Value::number`'s integer, double and NaN
/// representations. A double with a fraction is its own bits, after one compare
/// with its truncation; a whole, signed-zero or NaN result takes the cold encoding.
pub(crate) fn emit_js_box_number(
    builder: &mut FunctionBuilder<'_>,
    proof: quench_runtime::staged::Float64<ir::Value>,
) -> ir::Value {
    let number = proof.word();
    let recording = BOXED_NUMBERS.with(|boxed| boxed.borrow().is_some());
    if !recording {
        return emit_js_box_number_word(builder, number);
    }
    // A recorded box is pure (no branch), so a lowering that reads the Number back leaves it
    // unread and it folds away.
    let result = emit_js_box_number_pure(builder, number);
    BOXED_NUMBERS.with(|boxed| {
        if let Some(boxed) = boxed.borrow_mut().as_mut() {
            boxed.push((result, proof));
        }
    });
    result
}

/// `emit_js_box_number` with no branch: the integer, double and NaN encodings, selected.
pub(super) fn emit_js_box_number_pure(
    builder: &mut FunctionBuilder<'_>,
    number: ir::Value,
) -> ir::Value {
    quench_runtime::staged::value::number_word(&mut object_slots::emit(builder), number)
}


pub(super) fn emit_js_box_number_word(
    builder: &mut FunctionBuilder<'_>,
    number: ir::Value,
) -> ir::Value {
    let (cold, join) = (builder.create_block(), builder.create_block());
    builder.set_cold_block(cold);
    let result = builder.append_block_param(join, types::I64);
    let mut stage = object_slots::emit(builder);
    let (whole_or_nan, bits) =
        quench_runtime::staged::value::number_bits_unless_whole(&mut stage, number);
    stage.branch_if(whole_or_nan, (cold, &[]), (join, &[bits]));
    stage.builder.switch_to_block(cold);
    stage.builder.seal_block(cold);
    let encoded = quench_runtime::staged::value::number_word(&mut stage, number);
    stage.goto(join, &[encoded]);
    builder.switch_to_block(join);
    builder.seal_block(join);
    result
}

/// The ToInt32 of `number`, natively below 2^63 in magnitude; beyond, infinities and NaN
/// leave through `exit` (`EXACT_I64_TRUNCATION_LIMIT`).
pub(crate) fn emit_number_to_int32(
    builder: &mut FunctionBuilder<'_>,
    number: ir::Value,
    exit: ir::Block,
) -> ir::Value {
    // A double converted from an int32 is that int32's exact value, so its ToInt32 is the
    // int32 itself: no round trip through the double, no range guard.
    let number = builder.func.dfg.resolve_aliases(number);
    if let Some(def) = builder.func.dfg.value_def(number).inst()
        && builder.func.dfg.insts[def].opcode() == ir::Opcode::FcvtFromSint
        && let [integer] = builder.func.dfg.inst_args(def)
        && builder.func.dfg.value_type(*integer) == types::I32
    {
        return *integer;
    }
    let mut stage = object_slots::emit(builder);
    let (int32, exact) = quench_runtime::staged::int32::truncate_int32(&mut stage, number);
    stage.guard(exact, exit);
    int32
}

/// Continue native code only when one guard holds. All failures share the exact-PC
/// VM fallback emitted after the direct path.
pub(super) fn emit_js_guard(
    builder: &mut FunctionBuilder<'_>,
    condition: ir::Value,
    fallback: ir::Block,
) {
    let passed = builder.create_block();
    // A test arms one guard of a compile to fail every time: both successors leave.
    #[cfg(test)]
    let taken = if forced_miss::next() {
        fallback
    } else {
        passed
    };
    #[cfg(not(test))]
    let taken = passed;
    object_slots::emit(builder).branch_if(condition, (taken, &[]), (fallback, &[]));
    builder.switch_to_block(passed);
    builder.seal_block(passed);
}



/// The emission proof a staged value operation carries: the decoder it was decoded under.
#[derive(Clone, Copy)]
pub(crate) enum EmitProof {
    Allocation,
    GlobalRead,
}







