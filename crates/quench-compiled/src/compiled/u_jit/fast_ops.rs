//! Direct C-level IR emitters for `u-jit` monomorphic own field accesses,
//! primitive own field stores (skipping GC write barriers), preheader layout
//! resolution, and Lua `Exact` integer bitwise ops.

use quench_edge::{LayoutId, ShapeId};
use quench_emit::codegen::ir;
use quench_runtime::bytecode::{FieldBase, FieldLookup, Register};
use quench_runtime::staged::ic::form_of_layout;
use quench_runtime::staged::machine::{Binary, Machine, Relation};
use quench_runtime::staged::numeric::BitwiseOperation;
use quench_runtime::staged::object::{
    Form, Layout, Packed, Slots, decode_narrow_through,
};
use quench_runtime::staged::property::{Owner, receiver};
use quench_runtime::staged::region::Region;
use quench_runtime::staged::{
    ArithFrame, ArithmeticMode, Frame, NumberOperation, NumericStage, Operation, Stage,
    emit_stage_rules,
};
use quench_runtime::tier_surface::{NATIVE_OBJECT_LAYOUT as OBJECT, layouts};
use quench_runtime::value::NarrowLayout;
use quench_runtime::vm::operations::NumberBitwise;

use crate::compiled::object_slots::Emit;

use super::exit::box_register;
use super::frame::UjitFrame;
use super::input::{FieldReadSnap, FieldStoreSnap, lookup_sorted};
use super::plan::RegRep;

const LAYOUT_ENTRY_BYTES: u64 = 8;
const NARROW_SLOT_BYTES: u64 = 4;
const INLINE_INT_BIAS: u32 = 0x2000_0000;
const INLINE_INT_LIMIT: u32 = 0x3fff_ffff;

/// Resolves a record's exact storage layout in the preheader once its shape is proved.
/// If `unique_formed` matches the record's `layout_id`, guards it in one compare;
/// otherwise reads the layout's `aux` word and accepts plain inline or wide arena storage.
pub(super) fn hoist_record_layout(
    stage: &mut Emit<'_, '_>,
    record: ir::Value,
    unique_formed: Option<u32>,
    storage_len: usize,
    entry_miss: ir::Block,
) -> Option<Layout<ir::Value, ir::Value>> {
    if let Some(formed_raw) = unique_formed {
        let lid = stage.load_u32(Region::Payload.mutable(), record, OBJECT.layout_offset as i32);
        let same = stage.eq_imm(lid, u64::from(formed_raw));
        stage.guard(same, entry_miss)?;
        let aux = load_aux_word(stage, record);
        let exc = stage.and_imm(aux, u64::from(OBJECT.entry_unshaped & !OBJECT.inline_form));
        let plain = stage.eq_imm(exc, 0u32);
        stage.guard(plain, entry_miss)?;
        let form = form_of_layout(LayoutId::from_raw(formed_raw));
        return layout_for_form(stage, record, form, storage_len, entry_miss);
    }
    let aux = load_aux_word(stage, record);
    let exc = stage.and_imm(aux, u64::from(OBJECT.entry_unshaped & !OBJECT.inline_form));
    let plain = stage.eq_imm(exc, 0u32);
    stage.guard(plain, entry_miss)?;
    let inline = stage.and_imm(aux, u64::from(OBJECT.inline_form));
    let is_inline = stage.ne_imm(inline, 0u32);
    let payload = stage.load_u64(Region::Payload.mutable(), record, OBJECT.payload_offset as i32);
    let start = stage.and_imm(payload, u64::from(OBJECT.storage_start_mask));
    let prop_base = prop_values_base(stage)?;
    let off = stage.mul_imm(start, OBJECT.property_value_size as u64);
    let flat = stage.add(prop_base, off);
    Some(Layout {
        slots: Slots::Either { packed: Packed::Record(record), inline: is_inline, flat },
        storage_len,
    })
}

fn load_aux_word(stage: &mut Emit<'_, '_>, record: ir::Value) -> ir::Value {
    let lid = stage.load_u32(Region::Payload.mutable(), record, OBJECT.layout_offset as i32);
    let off = stage.mul_imm(lid, LAYOUT_ENTRY_BYTES);
    let table = stage.constant(layouts::table_base() as u64);
    let entry = stage.add(table, off);
    stage.load_u32(Region::HeapMeta.readonly(), entry, OBJECT.auxiliary_offset as i32)
}

fn prop_values_base(stage: &mut Emit<'_, '_>) -> Option<ir::Value> {
    if let Some(base) = stage.property_values {
        return Some(base);
    }
    let payload = stage.payload?;
    Some(crate::compiled::emit_js_property_values(stage.builder, payload).0)
}

fn layout_for_form(
    stage: &mut Emit<'_, '_>,
    record: ir::Value,
    form: Form,
    storage_len: usize,
    entry_miss: ir::Block,
) -> Option<Layout<ir::Value, ir::Value>> {
    match form {
        Form::Packed => Some(Layout { slots: Slots::Packed(Packed::Record(record)), storage_len }),
        Form::Arena => {
            let payload =
                stage.load_u64(Region::Payload.mutable(), record, OBJECT.payload_offset as i32);
            let start = stage.and_imm(payload, u64::from(OBJECT.storage_start_mask));
            let base = prop_values_base(stage)?;
            let off = stage.mul_imm(start, OBJECT.property_value_size as u64);
            Some(Layout { slots: Slots::Flat(stage.add(base, off)), storage_len })
        }
        Form::Either => {
            let aux = load_aux_word(stage, record);
            let exc = stage.and_imm(aux, u64::from(OBJECT.entry_unshaped & !OBJECT.inline_form));
            let plain = stage.eq_imm(exc, 0u32);
            stage.guard(plain, entry_miss)?;
            let inline = stage.and_imm(aux, u64::from(OBJECT.inline_form));
            let is_inline = stage.ne_imm(inline, 0u32);
            let payload =
                stage.load_u64(Region::Payload.mutable(), record, OBJECT.payload_offset as i32);
            let start = stage.and_imm(payload, u64::from(OBJECT.storage_start_mask));
            let base = prop_values_base(stage)?;
            let off = stage.mul_imm(start, OBJECT.property_value_size as u64);
            Some(Layout {
                slots: Slots::Either { packed: Packed::Record(record), inline: is_inline, flat: stage.add(base, off) },
                storage_len,
            })
        }
    }
}

/// Attempts direct C-level emission for `op` before falling back to `staged::step`.
/// Returns `Some(terminated)` when handled directly, or `None` to run `staged::step`.
pub(super) fn try_emit_fast_op(
    stage: &mut Emit<'_, '_>,
    frame: &mut UjitFrame<'_, '_>,
    op: &Operation<ir::Value, crate::compiled::EmitProof>,
    miss: ir::Block,
) -> Option<bool> {
    match *op {
        Operation::GetField { destination, base, lookup } => {
            try_fast_get_field(stage, frame, destination, base, lookup, miss)
        }
        Operation::SetField { base, site, value: source, .. } => {
            try_fast_set_field(stage, frame, base, site, source, miss)
        }
        Operation::Number(NumberOperation::Bitwise(bw)) if bw.mode == ArithmeticMode::Exact => {
            try_fast_exact_bitwise(stage, frame, bw, miss)
        }
        _ => None,
    }
}

fn owner_and_word(
    stage: &mut Emit<'_, '_>,
    frame: &mut UjitFrame<'_, '_>,
    base: FieldBase,
) -> Option<(Owner, ir::Value)> {
    if base == FieldBase::THIS {
        Some((Owner::This, frame.this_word))
    } else {
        let reg = base.register_index()?;
        Some((Owner::Register(reg), frame.tagged(stage, reg)))
    }
}

fn resolve_owner_layout(
    stage: &mut Emit<'_, '_>,
    frame: &mut UjitFrame<'_, '_>,
    (owner, object): (Owner, ir::Value),
    (shape, formed, storage_len): (ShapeId, Option<u32>, usize),
    miss: ir::Block,
) -> Option<Layout<ir::Value, ir::Value>> {
    if let Some(layout) = frame.lookup_kept_layout(owner, shape)
        && storage_len <= layout.storage_len
    {
        return Some(layout);
    }
    if let Some(formed_raw) = formed {
        let at = receiver(stage, object, miss)?;
        let lid = stage.load_u32(Region::Payload.mutable(), at.record, OBJECT.layout_offset as i32);
        let same = stage.eq_imm(lid, u64::from(formed_raw));
        stage.guard(same, miss)?;
        let form = form_of_layout(LayoutId::from_raw(formed_raw));
        let layout = layout_for_form(stage, at.record, form, storage_len, miss)?;
        frame.record_shape_and_layout(owner, shape, layout);
        return Some(layout);
    }
    None
}

fn try_fast_get_field(
    stage: &mut Emit<'_, '_>,
    frame: &mut UjitFrame<'_, '_>,
    dest: Register,
    base: FieldBase,
    lookup: FieldLookup,
    miss: ir::Block,
) -> Option<bool> {
    let FieldLookup::Atom { cache_site, .. } = lookup else {
        return None;
    };
    let FieldReadSnap::Own(entry) = lookup_sorted(&frame.snapshot.field_reads, cache_site)? else {
        return None;
    };
    let (owner, object) = owner_and_word(stage, frame, base)?;
    let layout = resolve_owner_layout(
        stage,
        frame,
        (owner, object),
        (entry.shape, entry.formed, entry.storage_len),
        miss,
    )?;
    let dest_rep = frame.plan.rep(dest);
    let (val, val_rep) = read_layout_slot(stage, layout, entry.slot, dest_rep, miss)?;
    frame.write_var(stage, dest, val, val_rep);
    Some(false)
}

fn read_layout_slot(
    stage: &mut Emit<'_, '_>,
    layout: Layout<ir::Value, ir::Value>,
    slot: u16,
    dest_rep: RegRep,
    miss: ir::Block,
) -> Option<(ir::Value, RegRep)> {
    match layout.slots {
        Slots::Flat(base) => {
            let off = i32::from(slot) * (OBJECT.property_value_size as i32);
            let word = stage.load_u64(Region::ObjectSlots.mutable(), base, off);
            Some((word, RegRep::Tagged))
        }
        Slots::Packed(Packed::Record(record)) => {
            let off = OBJECT.payload_offset as i32 + i32::from(slot) * (NARROW_SLOT_BYTES as i32);
            let narrow = stage.load_u32(Region::Payload.mutable(), record, off);
            decode_narrow_fast(stage, narrow, dest_rep, miss)
        }
        Slots::Narrow(base) => {
            let off = i32::from(slot) * (NARROW_SLOT_BYTES as i32);
            let narrow = stage.load_u32(Region::ObjectSlots.mutable(), base, off);
            decode_narrow_fast(stage, narrow, dest_rep, miss)
        }
        Slots::Either { packed: Packed::Record(record), inline, flat } => {
            let p_off = OBJECT.payload_offset as i32 + i32::from(slot) * (NARROW_SLOT_BYTES as i32);
            let f_off = i32::from(slot) * (OBJECT.property_value_size as i32);
            let upper = stage.constant(quench_runtime::value::narrow_upper_words() as u64);
            let word = stage.choose(
                inline,
                |s| {
                    let narrow = s.load_u32(Region::Payload.mutable(), record, p_off);
                    decode_narrow_through(s, narrow, upper)
                },
                |s| s.load_u64(Region::ObjectSlots.mutable(), flat, f_off),
            );
            Some((word, RegRep::Tagged))
        }
    }
}

fn decode_narrow_fast(
    stage: &mut Emit<'_, '_>,
    narrow: ir::Value,
    dest_rep: RegRep,
    miss: ir::Block,
) -> Option<(ir::Value, RegRep)> {
    if dest_rep == RegRep::Int32 {
        let flag = stage.and_imm(narrow, u64::from(NarrowLayout::INTEGER_FLAG));
        let is_int = stage.ne_imm(flag, 0u32);
        stage.guard(is_int, miss)?;
        let n32 = stage.narrow(narrow);
        let shifted = emit_stage_rules::binary_imm(
            stage.builder,
            Binary::ShiftRightSigned,
            n32,
            i64::from(NarrowLayout::CODE_SHIFT),
        );
        return Some((shifted, RegRep::Int32));
    }
    let upper = stage.constant(quench_runtime::value::narrow_upper_words() as u64);
    Some((decode_narrow_through(stage, narrow, upper), RegRep::Tagged))
}

fn try_fast_set_field(
    stage: &mut Emit<'_, '_>,
    frame: &mut UjitFrame<'_, '_>,
    base: Option<Register>,
    site: u16,
    source: Register,
    miss: ir::Block,
) -> Option<bool> {
    let rep = frame.plan.rep(source);
    if !matches!(rep, RegRep::Int32 | RegRep::Bool | RegRep::Float64 { .. }) {
        return None;
    }
    let FieldStoreSnap { shape, slot, slot_ty } = *lookup_sorted(&frame.snapshot.field_stores, site)?;
    let ty_ok = slot_ty == quench_runtime::typed_ir::Type::ANY
        || (rep == RegRep::Int32 && slot_ty.is_int32())
        || (rep == RegRep::Bool && slot_ty == super::plan::BOOL_TYPE)
        || (matches!(rep, RegRep::Int32 | RegRep::Float64 { .. })
            && slot_ty.is_subtype(quench_runtime::typed_ir::Type::NUMBER));
    if !ty_ok {
        return None;
    }
    let owner = match base {
        None => Owner::This,
        Some(reg) => Owner::Register(reg),
    };
    let layout = frame.lookup_kept_layout(owner, shape)?;
    if usize::from(slot) >= layout.storage_len {
        return None;
    }
    if !frame.hoisted.store_watch_clean {
        return None;
    }
    match layout.slots {
        Slots::Flat(base_addr) => {
            let raw = frame.read_var(stage, source);
            let boxed = box_register(stage, rep, raw);
            let off = i32::from(slot) * (OBJECT.property_value_size as i32);
            stage.store_u64(Region::ObjectSlots.mutable(), base_addr, off, boxed);
            Some(false)
        }
        Slots::Packed(Packed::Record(record)) if rep == RegRep::Int32 => {
            let val = frame.read_var(stage, source);
            let off = OBJECT.payload_offset as i32 + i32::from(slot) * (NARROW_SLOT_BYTES as i32);
            store_inline_i32(stage, (Region::Payload.mutable(), record, off), val, miss)?;
            Some(false)
        }
        Slots::Narrow(base_addr) if rep == RegRep::Int32 => {
            let val = frame.read_var(stage, source);
            let off = i32::from(slot) * (NARROW_SLOT_BYTES as i32);
            store_inline_i32(stage, (Region::ObjectSlots.mutable(), base_addr, off), val, miss)?;
            Some(false)
        }
        Slots::Either { packed: Packed::Record(record), inline, flat } if rep == RegRep::Int32 => {
            let val = frame.read_var(stage, source);
            let biased = emit_stage_rules::binary_imm(stage.builder, Binary::Add, val, i64::from(INLINE_INT_BIAS));
            let p_blk = stage.builder.create_block();
            let f_blk = stage.builder.create_block();
            let done_blk = stage.builder.create_block();
            quench_runtime::staged::emitted_words::branch_if(stage.builder, inline, (p_blk, &[]), (f_blk, &[]));
            stage.builder.switch_to_block(p_blk);
            let fits = emit_stage_rules::compare_imm(
                stage.builder,
                Relation::UnsignedLessEqual,
                biased,
                i64::from(INLINE_INT_LIMIT),
            );
            let _ = stage.guard(fits, miss)?;
            let encoded = encode_inline_i32(stage, val);
            let p_off = OBJECT.payload_offset as i32 + i32::from(slot) * (NARROW_SLOT_BYTES as i32);
            stage.store_u32(Region::Payload.mutable(), record, p_off, encoded);
            emit_stage_rules::goto(stage.builder, done_blk, &[]);
            stage.builder.switch_to_block(f_blk);
            let ext = stage.uextend32(val);
            let boxed = quench_runtime::staged::value::int_word(stage, ext);
            let f_off = i32::from(slot) * (OBJECT.property_value_size as i32);
            stage.store_u64(Region::ObjectSlots.mutable(), flat, f_off, boxed);
            emit_stage_rules::goto(stage.builder, done_blk, &[]);
            stage.builder.switch_to_block(done_blk);
            Some(false)
        }
        _ => None,
    }
}

fn store_inline_i32(
    stage: &mut Emit<'_, '_>,
    (access, addr, off): (quench_runtime::staged::region::Access, ir::Value, i32),
    val: ir::Value,
    miss: ir::Block,
) -> Option<()> {
    let biased = emit_stage_rules::binary_imm(stage.builder, Binary::Add, val, i64::from(INLINE_INT_BIAS));
    let fits = emit_stage_rules::compare_imm(
        stage.builder,
        Relation::UnsignedLessEqual,
        biased,
        i64::from(INLINE_INT_LIMIT),
    );
    stage.guard(fits, miss)?;
    let encoded = encode_inline_i32(stage, val);
    stage.store_u32(access, addr, off, encoded);
    Some(())
}

fn encode_inline_i32(stage: &mut Emit<'_, '_>, val: ir::Value) -> ir::Value {
    let shifted = emit_stage_rules::binary_imm(
        stage.builder,
        Binary::ShiftLeft,
        val,
        i64::from(NarrowLayout::CODE_SHIFT),
    );
    emit_stage_rules::binary_imm(
        stage.builder,
        Binary::Or,
        shifted,
        i64::from(NarrowLayout::INTEGER_FLAG),
    )
}

fn try_fast_exact_bitwise(
    stage: &mut Emit<'_, '_>,
    frame: &mut UjitFrame<'_, '_>,
    bw: BitwiseOperation,
    miss: ir::Block,
) -> Option<bool> {
    let left = frame.held_int(stage, bw.left)?.word();
    let right = frame.held_int(stage, bw.right)?.word();
    let result = match bw.operation {
        NumberBitwise::And => emit_stage_rules::binary(stage.builder, Binary::And, left, right),
        NumberBitwise::Or => emit_stage_rules::binary(stage.builder, Binary::Or, left, right),
        NumberBitwise::Xor => emit_stage_rules::binary(stage.builder, Binary::Xor, left, right),
        NumberBitwise::ShiftLeft | NumberBitwise::ShiftRightUnsigned => {
            emit_exact_shift_i32(stage, bw.operation == NumberBitwise::ShiftLeft, left, right, miss)?
        }
        _ => return None,
    };
    frame.write_var(stage, bw.destination, result, RegRep::Int32);
    Some(false)
}

fn emit_exact_shift_i32(
    stage: &mut Emit<'_, '_>,
    is_left: bool,
    left: ir::Value,
    right: ir::Value,
    miss: ir::Block,
) -> Option<ir::Value> {
    let in_range = emit_stage_rules::compare_imm(stage.builder, Relation::UnsignedLess, right, 32);
    stage.guard(in_range, miss)?;
    let ext = quench_runtime::wasm::conversion::ScalarConversionOperator::ExtendI32Signed;
    let l64 = stage.convert(ext, left);
    let r64 = stage.uextend32(right);
    let wide = if is_left {
        emit_stage_rules::binary(stage.builder, Binary::ShiftLeft, l64, r64)
    } else {
        emit_stage_rules::binary(stage.builder, Binary::ShiftRightUnsigned, l64, r64)
    };
    let low = stage.narrow(wide);
    let restored = stage.convert(ext, low);
    let fits = emit_stage_rules::compare(stage.builder, Relation::Equal, wide, restored);
    stage.guard(fits, miss)?;
    Some(low)
}

/// Convenience helper checking whether `snapshot.field_reads` has a single unique `formed` `LayoutId`
/// for `owner`'s shape.
pub(super) fn unique_formed_for_shape(
    field_reads: &[(u16, FieldReadSnap)],
    shape: ShapeId,
) -> (Option<u32>, usize) {
    let mut formed: Option<u32> = None;
    let mut mixed = false;
    let mut max_len = 0usize;
    for (_, snap) in field_reads {
        if let FieldReadSnap::Own(e) = snap
            && e.shape == shape
        {
            max_len = max_len.max(e.storage_len);
            match (formed, e.formed) {
                (None, Some(f)) if !mixed => formed = Some(f),
                (Some(prev), Some(f)) if prev == f => {}
                _ => {
                    formed = None;
                    mixed = true;
                }
            }
        }
    }
    (formed, max_len)
}
