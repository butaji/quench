//! Field-word emission for the native lanes: the flat field binding and the lane receiver and field-slot emitters.

use super::*;

// `packed_slot`, when requested, receives a proved own-slot address holding a narrow
// u32. The ordinary return addresses a full tagged Value in arena or holder extras. Neither
/// A word of the running dispatch's payload (`JsStepDispatch`).
pub(super) fn emit_js_payload_word(
    builder: &mut Builder<'_>,
    payload: ir::Value,
    offset: usize,
) -> ir::Value {
    use quench_runtime::staged::region::Region;
    let offset = i32::try_from(offset).expect("JS dispatch offset fits i32");
    object_slots::emit(builder).load_u64(Region::Dispatch.mutable(), payload, offset)
}

pub(super) fn emit_js_property_values(
    builder: &mut Builder<'_>,
    payload: ir::Value,
) -> (ir::Value, ir::Value) {
    use quench_runtime::staged::{emitted_words, machine::Lane, region::Region};
    let mut stage = object_slots::emit(builder);
    let header = emitted_words::load(
        stage.machine(),
        Lane::I64,
        invariant(),
        payload,
        std::mem::offset_of!(JsStepDispatch, head.property_buffer) as i32,
    );
    let layout = quench_runtime::value_vec::NATIVE_PROPERTY_BUFFER_LAYOUT;
    let values = stage.load_u64(Region::HeapMeta.mutable(), header, layout.base as i32);
    let length = stage.load_u64(Region::HeapMeta.mutable(), header, layout.length as i32);
    (values, length)
}

/// Both arenas are fixed for the heap’s lifetime.
pub(super) fn emit_js_arena_base(builder: &mut Builder<'_>, payload: ir::Value, table: quench_runtime::staged::Table) -> ir::Value {
    use quench_runtime::staged::Table;
    let offset = match table {
        Table::ObjectRecords => std::mem::offset_of!(JsStepDispatch, head.object_record_base),
        Table::ArrayRecords => std::mem::offset_of!(JsStepDispatch, head.array_record_base),
        Table::ExtrasRecords => std::mem::offset_of!(JsStepDispatch, head.extras_record_base),
        Table::FunctionRecords => std::mem::offset_of!(JsStepDispatch, head.function_record_base),
        Table::StringRecords => std::mem::offset_of!(JsStepDispatch, head.string_record_base),
        Table::IteratorRecords => std::mem::offset_of!(JsStepDispatch, head.iterator_record_base),
        Table::CollectionRecords => std::mem::offset_of!(JsStepDispatch, head.collection_record_base),
        Table::LatinUnits => std::mem::offset_of!(JsStepDispatch, head.string_latin1_base),
        Table::WideUnits => std::mem::offset_of!(JsStepDispatch, head.string_wide_base),
        _ => unreachable!("only heap arena bases live in the dispatch head"),
    };
    use quench_runtime::staged::{emitted_words, machine::Lane};
    let mut stage = object_slots::emit(builder);
    emitted_words::load(
        stage.machine(),
        Lane::I64,
        invariant(),
        payload,
        offset as i32,
    )
}

/// The element arena's run base, which a staged read of an array's header addresses (`JS_STEP_ELEMENT_RUN_BASE`).
pub(super) fn emit_js_element_run_base(builder: &mut Builder<'_>, payload: ir::Value) -> ir::Value {
    use quench_runtime::staged::{emitted_words, machine::Lane};
    let mut stage = object_slots::emit(builder);
    emitted_words::load(
        stage.machine(),
        Lane::I64,
        invariant(),
        payload,
        std::mem::offset_of!(JsStepDispatch, head.element_run_base) as i32,
    )
}

/// The environment arena's run base, which a staged read of an environment's run addresses (`JS_STEP_ENVIRONMENT_RUN_BASE`).
pub(super) fn emit_js_environment_run_base(builder: &mut Builder<'_>, payload: ir::Value) -> ir::Value {
    use quench_runtime::staged::{emitted_words, machine::Lane};
    let mut stage = object_slots::emit(builder);
    emitted_words::load(
        stage.machine(),
        Lane::I64,
        invariant(),
        payload,
        std::mem::offset_of!(JsStepDispatch, head.environment_run_base) as i32,
    )
}

/// The mark list a store into record space `space` reads its owner's mark blocks from.
pub(super) fn store_mark_list(
    space: quench_runtime::staged::StagedRecordSpace,
) -> quench_runtime::staged::barrier::MarkList {
    use quench_runtime::staged::barrier::MarkList;
    match space {
        quench_runtime::staged::StagedRecordSpace::Object => MarkList {
            blocks: std::mem::offset_of!(JsStepDispatch, head.object_mark_blocks),
            count: std::mem::offset_of!(JsStepDispatch, head.object_mark_block_count),
        },
        quench_runtime::staged::StagedRecordSpace::Function => MarkList {
            blocks: std::mem::offset_of!(JsStepDispatch, head.function_mark_blocks),
            count: std::mem::offset_of!(JsStepDispatch, head.function_mark_block_count),
        },
    }
}
