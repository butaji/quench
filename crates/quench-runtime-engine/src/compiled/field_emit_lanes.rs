//! Field-word emission for the native lanes: the flat field binding and the lane receiver and field-slot emitters.

use super::*;

/// Flat field input bound once for a no-GC, layout-preserving region. Values
/// may change; the field table, arena and record reservation cannot.
#[derive(Clone, Copy)]
pub(super) struct FieldSlotBinding {
    pub(super) receiver: ir::Value,
    pub(super) holder: ir::Value,
    pub(super) slot: FieldSlot,
    pub(super) records: ir::Value,
    pub(super) arena: FieldArena,
    pub(super) writes: Option<quench_runtime::typed_ir::Type>,
    /// Whether the run's entry admitted `writes` for the slot (`Lowering::entry_facts`): a
    /// store through the binding guards it, so an unadmitted slot leaves only its stores.
    pub(super) admitted: Option<ir::Value>,
}

/// A bound slot moves invariant address arithmetic off the receiver-load chain.
/// The remaining length is zero when the slot lies outside the arena; forming
/// an integer base grants no permission to dereference it.
#[derive(Clone, Copy)]
pub(super) enum FieldArena {
    Unbound {
        values: ir::Value,
        length: ir::Value,
    },
    BoundSlot {
        base: ir::Value,
        remaining: ir::Value,
    },
}

impl FieldArena {
    pub(super) fn bind(self, builder: &mut FunctionBuilder<'_>, slot: ir::Value) -> Self {
        let Self::Unbound { values, length } = self else {
            return self;
        };
        let (base, remaining) = quench_runtime::staged::object::bind_arena_slot(
            &mut object_slots::emit(builder),
            values,
            length,
            slot,
        );
        Self::BoundSlot { base, remaining }
    }

    pub(super) fn address(
        self,
        builder: &mut FunctionBuilder<'_>,
        storage: ir::Value,
        slot: FieldSlot,
        fallback: ir::Block,
    ) -> ir::Value {
        let (values, length, position) = match self {
            Self::Unbound { values, length } => {
                let slot = slot.read(builder);
                (
                    values,
                    length,
                    object_slots::emit(builder).add(storage, slot),
                )
            }
            Self::BoundSlot { base, remaining } => (base, remaining, storage),
        };
        quench_runtime::staged::object::arena_slot_address(
            &mut object_slots::emit(builder),
            values,
            length,
            position,
            fallback,
        )
        .expect("the emit stage continues past its guards")
    }
}

/// A region binds its slot once; a single operation decodes it only after
/// storage admission so failed packed/shape probes do no slot work.
#[derive(Clone, Copy)]
pub(super) enum FieldSlot {
    Row(ir::Value),
    Bound(ir::Value),
}

impl FieldSlot {
    pub(super) fn read(self, builder: &mut FunctionBuilder<'_>) -> ir::Value {
        match self {
            Self::Bound(value) => value,
            Self::Row(row) => {
                quench_runtime::staged::entry::entry_slot(&mut object_slots::emit(builder), row)
            }
        }
    }
}

/// The object records of a field binding: the checked table's base, else the payload's object record base.
fn field_records(
    builder: &mut FunctionBuilder<'_>,
    payload: ir::Value,
    table: Option<object_slots::CheckedObjectTable>,
) -> ir::Value {
    table.map(|table| table.base()).unwrap_or_else(|| {
        emit_js_payload_word(
            builder,
            payload,
            std::mem::offset_of!(JsStepDispatch, head.object_record_base),
        )
    })
}

/// One word of a field cache entry at `offset`, decoded with its `complement`.
fn cache_word(
    stage: &mut object_slots::Emit<'_, '_>,
    entry: ir::Value,
    offset: usize,
    complement: u32,
) -> ir::Value {
    use quench_runtime::staged::machine::{Binary, Lane};
    let stored = stage.raw_load(Lane::I32, MemFlagsData::trusted(), entry, offset as i32);
    let complement = stage.raw_const(Lane::I32, i64::from(complement));
    stage.raw_binary(Binary::Xor, stored, complement)
}

/// The field cache entries of the dispatch payload.
fn field_entries(builder: &mut FunctionBuilder<'_>, payload: ir::Value) -> ir::Value {
    emit_js_payload_word(
        builder,
        payload,
        std::mem::offset_of!(JsStepDispatch, head.field_entries),
    )
}

/// Guards that each of the field binding's `bases` is present, else leaves to `miss`. ObjectHeader owns record-base
/// admission, including reused region proofs.
fn guard_field_bases(
    stage: &mut object_slots::Emit<'_, '_>,
    bases: [ir::Value; 2],
    miss: ir::Block,
) {
    use quench_runtime::staged::machine::Relation;
    for base in bases {
        let present = stage.raw_compare_imm(Relation::NotEqual, base, 0);
        stage.guard(present, miss);
    }
}

pub(super) fn emit_js_field_binding(
    builder: &mut FunctionBuilder<'_>,
    payload: ir::Value,
    site: u16,
    miss: ir::Block,
    table: Option<object_slots::CheckedObjectTable>,
) -> FieldSlotBinding {
    use quench_runtime::vm::NATIVE_FIELD_CACHE_LAYOUT as CACHE;
    let entries = field_entries(builder, payload);
    let records = field_records(builder, payload, table);
    let (values, length) = emit_js_property_values(builder, payload);
    let mut stage = object_slots::emit(builder);
    guard_field_bases(&mut stage, [entries, values], miss);
    let entry = stage.add_imm(entries, (usize::from(site) * CACHE.entry_size) as u64);
    let receiver = cache_word(
        &mut stage,
        entry,
        CACHE.receiver_offset,
        CACHE.receiver_complement,
    );
    let holder = cache_word(
        &mut stage,
        entry,
        CACHE.holder_offset,
        CACHE.holder_complement,
    );
    FieldSlotBinding {
        receiver,
        holder,
        slot: FieldSlot::Row(entry),
        records,
        arena: FieldArena::Unbound { values, length },
        writes: None,
        admitted: None,
    }
}

// `packed_slot`, when requested, receives a proved own-slot address holding a narrow
// u32. The ordinary return addresses a full tagged Value in arena or holder extras. Neither
/// A word of the running dispatch's payload (`JsStepDispatch`).
pub(super) fn emit_js_payload_word(
    builder: &mut FunctionBuilder<'_>,
    payload: ir::Value,
    offset: usize,
) -> ir::Value {
    use quench_runtime::staged::region::Region;
    let offset = i32::try_from(offset).expect("JS dispatch offset fits i32");
    object_slots::emit(builder).load_u64(Region::Dispatch.mutable(), payload, offset)
}

/// The lane helper the dispatch payload holds `offset` bytes in, as a call target (`EngineEntry::LaneHelper`).
pub(super) fn emit_js_payload_target(
    builder: &mut FunctionBuilder<'_>,
    payload: ir::Value,
    offset: usize,
) -> quench_runtime::staged::machine::CallTarget<ir::Value> {
    use quench_runtime::staged::{machine::MachineAccess, region::Region};
    let offset = i32::try_from(offset).expect("JS dispatch offset fits i32");
    object_slots::emit(builder).entry_target(
        crate::compiled::slow_paths::EngineEntry::LaneHelper,
        regions::flags(Region::Dispatch.mutable()),
        payload,
        offset,
    )
}

/// A header word (`staged::frame`'s `CONTEXT_*`, counted down from register 0) of the window at `window`.
pub(super) fn emit_frame_word(
    builder: &mut FunctionBuilder<'_>,
    window: ir::Value,
    index: usize,
) -> ir::Value {
    use quench_runtime::staged::region::Region;
    let offset = -i32::try_from(FRAME_WORD_BYTES * index).expect("frame context offset fits i32");
    object_slots::emit(builder).load_u64(Region::Frame.mutable(), window, offset)
}

/// A payload word fixed for a whole native run (`JsStepDispatch::vm`, `residual`): a nested
/// run that rebinds it restores it before its caller's code continues
/// (`Vm::run_nested_lane_method`), so the caller's code reads it once, and every helper call
/// shares that read instead of loading it again after each call.
pub(super) fn emit_js_payload_fixed_word(
    builder: &mut FunctionBuilder<'_>,
    payload: ir::Value,
    offset: usize,
) -> ir::Value {
    use quench_runtime::staged::region::Region;
    let offset = i32::try_from(offset).expect("JS dispatch offset fits i32");
    object_slots::emit(builder).load_u64(Region::Dispatch.readonly(), payload, offset)
}

/// A record reservation's base in the dispatch payload (`JsStepDispatch::object_record_base`,
/// `function_record_base`): fixed for a whole native run, so the load merges and hoists.
pub(super) fn emit_js_record_base(
    builder: &mut FunctionBuilder<'_>,
    payload: ir::Value,
    offset: usize,
) -> ir::Value {
    use quench_runtime::staged::region::Region;
    let offset = i32::try_from(offset).expect("JS dispatch offset fits i32");
    object_slots::emit(builder).load_u64(Region::RecordBases.readonly(), payload, offset)
}

pub(super) fn emit_js_property_values(
    builder: &mut FunctionBuilder<'_>,
    payload: ir::Value,
) -> (ir::Value, ir::Value) {
    use quench_runtime::staged::{machine::Lane, region::Region};
    let mut stage = object_slots::emit(builder);
    let header = stage.raw_load(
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

/// Call a lane helper (`LaneHelpers`) with the payload's VM and residual first.
pub(super) fn emit_lane_call(
    builder: &mut FunctionBuilder<'_>,
    helper: quench_runtime::staged::machine::CallTarget<ir::Value>,
    arguments: &[ir::Value],
) -> ir::Value {
    object_slots::emit(builder).call_words(helper, arguments)
}

pub(super) fn emit_lane_helper_call(
    builder: &mut FunctionBuilder<'_>,
    payload: ir::Value,
    helper: quench_runtime::staged::machine::CallTarget<ir::Value>,
    arguments: &[ir::Value],
) -> ir::Value {
    let vm = emit_js_payload_fixed_word(
        builder,
        payload,
        std::mem::offset_of!(JsStepDispatch, head.vm),
    );
    let residual = emit_js_payload_fixed_word(
        builder,
        payload,
        std::mem::offset_of!(JsStepDispatch, head.residual),
    );
    // All current helpers fit inline; larger future ABIs spill without a limit.
    let mut values = smallvec::SmallVec::<[ir::Value; 8]>::from_slice(&[vm, residual]);
    values.extend_from_slice(arguments);
    emit_lane_call(builder, helper, &values)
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

/// What a lane body knows of its receiver from entry on: the record, exact shape and
/// storage mode found at entry, which only an adding store changes, after which the body reads
/// them again (`Lowering::reload_receiver`); and the property arena's base, which an
/// allocating helper may move, after which the body reloads it
/// (`Lowering::reload_property_arena`).
pub(super) struct LaneReceiver {
    pub(super) object: Variable,
    pub(super) shape: Variable,
    pub(super) inline: Variable,
    pub(super) properties: Variable,
}

/// Encode a proved tagged int32; widening remains the shared store's responsibility.
pub(super) fn emit_narrow_integer_write(
    builder: &mut FunctionBuilder<'_>,
    value: ir::Value,
    fallback: ir::Block,
    range: Option<typed_ir::IntRange>,
) -> ir::Value {
    use quench_runtime::staged::narrow::{integer_code, integer_fits};
    let mut stage = object_slots::emit(builder);
    if range.is_some_and(|range| typed_ir::IntRange::packed().contains(range)) {
        #[cfg(test)]
        PACKED_RANGE_PROOFS.with(|count| count.set(count.get() + 1));
    } else {
        let fits = integer_fits(&mut stage, value);
        stage.guard(fits, fallback);
    }
    integer_code(&mut stage, value)
}

/// The linked data symbol `symbol` as a global value of `builder`'s function.
pub(super) fn linked_data_symbol(
    builder: &mut FunctionBuilder<'_>,
    symbol: u32,
) -> ir::GlobalValue {
    let name = builder
        .func
        .declare_imported_user_function(ir::UserExternalName::new(
            crate::native_object::NATIVE_DATA_NAMESPACE,
            symbol,
        ));
    builder.create_global_value(ir::GlobalValueData::Symbol {
        name: ir::ExternalName::user(name),
        offset: 0.into(),
        colocated: false,
        tls: false,
    })
}

/// The narrow decode's upper-word table in a live compile: this process's own table.
pub(super) fn process_narrow_table(builder: &mut FunctionBuilder<'_>) -> ir::Value {
    object_slots::emit(builder).constant(quench_runtime::value::NarrowLayout::upper_words() as u64)
}

/// The narrow decode's upper-word table of a statically linked image: the object's copy.
pub(super) fn linked_narrow_table(builder: &mut FunctionBuilder<'_>, symbol: u32) -> ir::Value {
    let global = linked_data_symbol(builder, symbol);
    object_slots::emit(builder).symbol_address(global)
}

/// `staged::object::decode_narrow_through`'s residual for the 32-bit narrow word `narrow` and the
/// table `address` it decodes through, passed to `join`.
pub(super) fn emit_narrow_read(
    builder: &mut FunctionBuilder<'_>,
    narrow: ir::Value,
    address: ir::Value,
    join: ir::Block,
) {
    use quench_runtime::staged::machine::{Lane, Unary};
    let table = address;
    let mut stage = object_slots::emit(builder);
    let narrow = stage.raw_unary(Unary::ZeroExtend(Lane::I64), narrow);
    let encoded = quench_runtime::staged::object::decode_narrow_through(&mut stage, narrow, table);
    stage.goto(join, &[encoded]);
}

/// Establish a lane body's `LaneReceiver` once, at entry: `NO_FIELD_RECEIVER` as its shape
/// where the receiver is no direct object or the heap bases are absent, which no folded
/// field matches.
/// `trusted`: the code holds the lane's `this` trust (`VmFacts::this_trusted`), so `this` is a direct
/// object the binding checked once, and only the tables are tested.
pub(super) fn emit_lane_receiver(
    builder: &mut FunctionBuilder<'_>,
    payload: ir::Value,
    this: ir::Value,
    trusted: bool,
) -> LaneReceiver {
    use quench_runtime::staged::machine::{Binary, Lane, Relation, Unary};
    let layout = quench_runtime::tier_surface::NATIVE_OBJECT_LAYOUT;
    let receiver = LaneReceiver {
        object: builder.declare_var(types::I64),
        shape: builder.declare_var(types::I32),
        inline: builder.declare_var(types::I8),
        properties: builder.declare_var(types::I64),
    };
    let records = emit_js_payload_word(
        builder,
        payload,
        std::mem::offset_of!(JsStepDispatch, head.object_record_base),
    );
    let (properties, _) = emit_js_property_values(builder, payload);
    builder.def_var(receiver.properties, properties);
    let (found, done) = (builder.create_block(), builder.create_block());
    let mut stage = object_slots::emit(builder);
    let none = stage.raw_const(Lane::I32, i64::from(quench_runtime::vm::NO_FIELD_RECEIVER));
    let null = stage.raw_const(Lane::I64, 0);
    let outside = stage.raw_const(Lane::I8, 0);
    stage.builder.def_var(receiver.shape, none);
    stage.builder.def_var(receiver.inline, outside);
    stage.builder.def_var(receiver.object, null);
    let record_id = stage.raw_unary(Unary::Narrow(Lane::I32), this);
    let in_range = stage.raw_compare_imm(
        Relation::UnsignedLess,
        record_id,
        layout.record_capacity as i64,
    );
    let has_records = stage.raw_compare_imm(Relation::NotEqual, records, 0);
    let has_properties = stage.raw_compare_imm(Relation::NotEqual, properties, 0);
    let ok = if trusted {
        in_range
    } else {
        let object = quench_runtime::staged::value::is_direct_object(&mut stage, this);
        stage.raw_binary(Binary::And, object, in_range)
    };
    let ok = stage.raw_binary(Binary::And, ok, has_records);
    let ok = stage.raw_binary(Binary::And, ok, has_properties);
    stage.branch_if(ok, (found, &[]), (done, &[]));
    stage.builder.switch_to_block(found);
    let record_id = stage.raw_unary(Unary::ZeroExtend(Lane::I64), record_id);
    let address = quench_runtime::staged::object::object_record_at(&mut stage, records, record_id);
    // The exact shape carries the dictionary bit, so a dictionary never matches.
    let shape = object_slots::exact_shape(stage.builder, MemFlagsData::trusted(), address);
    let inline = quench_runtime::staged::object::inline_storage(&mut stage, address);
    stage.builder.def_var(receiver.object, address);
    stage.builder.def_var(receiver.shape, shape);
    stage.builder.def_var(receiver.inline, inline);
    stage.goto(done, &[]);
    builder.switch_to_block(done);
    receiver
}
