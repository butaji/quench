//! The entry call of a wasm body: its arguments, the table call through its entry, and the store of its outputs.

use super::*;
use quench_runtime::staged::emitted_words;

/// The lane of each parameter of `plan`, as the body's entry loads it.
fn param_lanes(plan: &Plan) -> Vec<quench_runtime::staged::machine::Lane> {
    plan.params
        .iter()
        .map(|ty| Kind::of(*ty).expect("planned").lane())
        .collect()
}

/// The entry call's arguments: the context, the memory words, then the entry's arguments loaded from `args` at
/// their `lanes`.
fn entry_call_args(
    machine: &mut Builder<'_>,
    memory: MemoryArguments,
    (context, base, length, args): (ir::Value, ir::Value, ir::Value, ir::Value),
    lanes: &[quench_runtime::staged::machine::Lane],
) -> Vec<ir::Value> {
    let mut call_args = vec![context];
    call_args.extend(memory.select(base, length));
    call_args.extend(emitted_words::load_arguments(
        machine,
        MemFlagsData::trusted(),
        args,
        ENTRY_WORD_BYTES as i32,
        lanes,
    ));
    call_args
}

/// Calls the body of function `index` through its table entry with the entry's arguments, which it
/// loads from `args` and widens to the body's lanes, and returns the body's results.
pub(super) fn call_entry_body(
    builder: &mut Builder<'_>,
    index: usize,
    plan: &Plan,
    memory: MemoryArguments,
    target_signature: ir::SigRef,
    (context, base, length, args): (ir::Value, ir::Value, ir::Value, ir::Value),
) -> Vec<ir::Value> {
    let wide_context = builder.func().dfg.value_type(context) == types::I64;
    let mut stage = object_slots::emit(builder);
    let context = if wide_context {
        context
    } else {
        emitted_words::zero_extend(stage.machine(), context)
    };
    let lanes = param_lanes(plan);
    let call_args = entry_call_args(stage.machine(), memory, (context, base, length, args), &lanes);
    call_through_table(stage.machine(), target_signature, context, index, &call_args)
}

/// The body's call through its table entry at `index`: the entry's table word, loaded from the context, then the call.
fn call_through_table(
    machine: &mut Builder<'_>,
    target_signature: ir::SigRef,
    context: ir::Value,
    index: usize,
    call_args: &[ir::Value],
) -> Vec<ir::Value> {
    use quench_runtime::staged::machine::Lane;
    let table = emitted_words::load(
        machine,
        Lane::I64,
        MemFlagsData::trusted(),
        context,
        CONTEXT_TABLE,
    );
    emitted_words::body_results(
        machine,
        target_signature,
        table,
        MemFlagsData::trusted(),
        crate::compiled::slow_paths::EngineEntry::WasmFunctionEntry,
        (index * ENTRY_WORD_BYTES) as i32,
        call_args,
    )
}

/// Stores the body's result into the entry's output, when the function has one, and leaves with the
/// body's status.
pub(super) fn store_entry_outputs(builder: &mut Builder<'_>, plan: &Plan, out: ir::Value, results: &[ir::Value]) {
    let mut stage = object_slots::emit(builder);
    if let Some(ty) = plan.result {
        emitted_words::store_result(
            stage.machine(),
            MemFlagsData::trusted(),
            out,
            results[1],
            Kind::of(ty).expect("planned") == Kind::I32,
        );
    }
    emitted_words::leave_narrowed_status(stage.machine(), results[0]);
}
