//! `.rodata` shape descriptors and Cranelift inline allocation, get, and set for `KIND_STRUCT`.

use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::types::{F64, I16, I64, I8};
use cranelift_codegen::ir::{self, InstBuilder, MemFlagsData};
use cranelift_frontend::FunctionBuilder;
use cranelift_module::{DataDescription, DataId, Linkage, Module};
use cranelift_object::ObjectModule;

use crate::abi::{
    align_up_8, fnv1a_hash, make_hdr, StructFieldDesc, StructShapeDesc, FIELD_BOOL, FIELD_F64,
    FIELD_I64, FIELD_I64_OPT, FIELD_VAL, INT_NIL_SENTINEL, KIND_STRUCT, META_SHIFT, PAYLOAD_MASK,
    STATIC_BYTE_STR_SIZE, STRUCT_HDR_OFF, STRUCT_META_OFF, SUB_MASK, SUB_SHIFT, TAG_OBJ,
    TAG_OBJ_BASE, VAL_NIL,
};
use crate::hir::{IrTableField, LocalId, ProgramHir, StrId};
use crate::types::ValType;
use crate::types_lattice::{ProgramFacts, StructFieldInfo, StructShapeInfo};

use super::expr::emit_expr;
use super::func::{
    convert_repr, make_arr_base, mark_proven_non_nil, repr_for_ty, tag_of_ir, to_bool, to_val,
    val_to_f64, ExprVal, FuncState, Repr,
};
use super::{emit, CodegenCtx};

const FIELD_DESC_BYTES: usize = core::mem::size_of::<StructFieldDesc>();
const SHAPE_DESC_BYTES: usize = core::mem::size_of::<StructShapeDesc>();
const SHAPE_FIELDS_PTR_OFF: u32 = 16;

pub(super) fn emit_struct_shape_tables(
    module: &mut ObjectModule,
    prog: &ProgramHir,
    facts: &ProgramFacts,
    str_datas: &[Option<DataId>],
    ascii_singles: DataId,
) -> Result<Option<DataId>, String> {
    if facts.struct_shapes.is_empty() {
        return Ok(None);
    }
    let mut field_table_ids = Vec::with_capacity(facts.struct_shapes.len());
    for shape in &facts.struct_shapes {
        field_table_ids.push(emit_shape_fields(module, prog, shape, str_datas, ascii_singles)?);
    }
    let shapes_id = module
        .declare_data("__lua_struct_shapes", Linkage::Local, false, false)
        .map_err(|e| e.to_string())?;
    let mut raw = vec![0_u8; facts.struct_shapes.len() * SHAPE_DESC_BYTES];
    let mut desc = DataDescription::new();
    for (idx, shape) in facts.struct_shapes.iter().enumerate() {
        let base = idx * SHAPE_DESC_BYTES;
        raw[base..base + 4].copy_from_slice(&shape.byte_size.to_le_bytes());
        raw[base + 4..base + 6].copy_from_slice(&(shape.fields.len() as u16).to_le_bytes());
        raw[base + 8..base + 16].copy_from_slice(&shape.ptr_mask.to_le_bytes());
        if let Some(fid) = field_table_ids[idx] {
            let gv = module.declare_data_in_data(fid, &mut desc);
            desc.write_data_addr((base as u32) + SHAPE_FIELDS_PTR_OFF, gv, 0);
        }
    }
    desc.define(raw.into_boxed_slice());
    desc.set_align(8);
    module.define_data(shapes_id, &desc).map_err(|e| e.to_string())?;
    Ok(Some(shapes_id))
}

fn emit_shape_fields(
    module: &mut ObjectModule,
    prog: &ProgramHir,
    shape: &StructShapeInfo,
    str_datas: &[Option<DataId>],
    ascii_singles: DataId,
) -> Result<Option<DataId>, String> {
    if shape.fields.is_empty() {
        return Ok(None);
    }
    let name = format!("__lua_struct_fields_{}", shape.shape_id);
    let id = module.declare_data(&name, Linkage::Local, false, false).map_err(|e| e.to_string())?;
    let mut raw = vec![0_u8; shape.fields.len() * FIELD_DESC_BYTES];
    let mut desc = DataDescription::new();
    for (idx, fi) in shape.fields.iter().enumerate() {
        let base = idx * FIELD_DESC_BYTES;
        let bytes = &prog.strings[fi.key.0 as usize];
        match str_datas[fi.key.0 as usize] {
            Some(str_id) => {
                let gv = module.declare_data_in_data(str_id, &mut desc);
                desc.write_data_addr(base as u32, gv, 0);
            }
            None => {
                let gv = module.declare_data_in_data(ascii_singles, &mut desc);
                desc.write_data_addr(base as u32, gv, (bytes[0] as usize * STATIC_BYTE_STR_SIZE) as i64);
            }
        }
        raw[base + 8..base + 16].copy_from_slice(&fnv1a_hash(bytes).to_le_bytes());
        raw[base + 16..base + 18].copy_from_slice(&fi.offset.to_le_bytes());
        raw[base + 18] = fi.kind;
    }
    desc.define(raw.into_boxed_slice());
    desc.set_align(8);
    module.define_data(id, &desc).map_err(|e| e.to_string())?;
    Ok(Some(id))
}

pub(super) fn emit_struct_ctor(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    shape_id: u16,
    fields: &[IrTableField],
) -> ExprVal {
    let init = emit_inline_struct_alloc(ctx, b, shape_id);
    let ty = ValType::Struct(shape_id, false);
    if fields.is_empty() {
        return ExprVal { val: init, repr: Repr::Val, ty };
    }
    for f in fields {
        if let IrTableField::Named(k, e) = f {
            let v_ev = emit_expr(ctx, fs, b, fidx, e);
            emit_struct_field_store(ctx, fs, b, fidx, init, shape_id, false, None, *k, v_ev);
        }
    }
    ExprVal { val: init, repr: Repr::Val, ty }
}

fn emit_inline_struct_alloc(
    ctx: &mut CodegenCtx<'_>,
    b: &mut FunctionBuilder<'_>,
    shape_id: u16,
) -> ir::Value {
    let shape = &ctx.facts.struct_shapes[shape_id as usize];
    let aligned_sz = align_up_8(shape.byte_size as usize) as i64;
    let hp_gv = ctx.module.declare_data_in_func(ctx.rt.heap_ptr, b.func);
    let he_gv = ctx.module.declare_data_in_func(ctx.rt.heap_end, b.func);
    let hp_addr = emit(b).symbol_value(I64, hp_gv);
    let he_addr = emit(b).symbol_value(I64, he_gv);
    let hp = emit(b).load(I64, MemFlagsData::trusted(), hp_addr, 0);
    let he = emit(b).load(I64, MemFlagsData::trusted(), he_addr, 0);
    let avail = emit(b).isub(he, hp);
    let has_space = emit(b).icmp_imm_u(IntCC::UnsignedGreaterThanOrEqual, avail, aligned_sz);
    let (fast_blk, slow_blk, merge) = (b.create_block(), b.create_block(), b.create_block());
    b.append_block_param(merge, I64);
    emit(b).brif(has_space, fast_blk, &[], slow_blk, &[]);
    emit_inline_alloc_fast(ctx, b, shape, aligned_sz, hp_addr, hp, fast_blk, merge);
    b.switch_to_block(slow_blk);
    b.seal_block(slow_blk);
    let sid_v = emit(b).iconst(I16, shape_id as i64);
    let fref = ctx.module.declare_func_in_func(ctx.rt.struct_alloc, b.func);
    let inst = emit(b).call(fref, &[sid_v]);
    let sv = b.inst_results(inst)[0];
    emit(b).jump(merge, &[sv.into()]);
    b.switch_to_block(merge);
    b.seal_block(merge);
    b.block_params(merge)[0]
}

fn emit_inline_alloc_fast(
    ctx: &mut CodegenCtx<'_>,
    b: &mut FunctionBuilder<'_>,
    shape: &StructShapeInfo,
    aligned_sz: i64,
    hp_addr: ir::Value,
    hp: ir::Value,
    fast_blk: ir::Block,
    merge: ir::Block,
) {
    b.switch_to_block(fast_blk);
    b.seal_block(fast_blk);
    let next_hp = emit(b).iadd_imm_s(hp, aligned_sz);
    emit(b).store(MemFlagsData::trusted(), next_hp, hp_addr, 0);
    let arena_gv = ctx.module.declare_data_in_func(ctx.rt.arena_base, b.func);
    let arena_addr = emit(b).symbol_value(I64, arena_gv);
    let arena_base = emit(b).load(I64, MemFlagsData::trusted(), arena_addr, 0);
    let off = emit(b).isub(hp, arena_base);
    let word_idx = emit(b).ushr_imm_u(off, 3);
    let byte_off = emit(b).ushr_imm_u(word_idx, 3);
    let bit_idx = emit(b).band_imm_s(word_idx, 7);
    let bit_i8 = emit(b).ireduce(I8, bit_idx);
    let one_i8 = emit(b).iconst(I8, 1);
    let bit_mask = emit(b).ishl(one_i8, bit_i8);
    let ab_gv = ctx.module.declare_data_in_func(ctx.rt.alloc_bits, b.func);
    let ab_addr = emit(b).symbol_value(I64, ab_gv);
    let ab_base = emit(b).load(I64, MemFlagsData::trusted(), ab_addr, 0);
    let byte_ptr = emit(b).iadd(ab_base, byte_off);
    let old_b = emit(b).load(I8, MemFlagsData::trusted(), byte_ptr, 0);
    let new_b = emit(b).bor(old_b, bit_mask);
    emit(b).store(MemFlagsData::trusted(), new_b, byte_ptr, 0);
    let id_gv = ctx.module.declare_data_in_func(ctx.rt.next_obj_id, b.func);
    let id_addr = emit(b).symbol_value(I64, id_gv);
    let id = emit(b).load(I64, MemFlagsData::trusted(), id_addr, 0);
    let next_id = emit(b).iadd_imm_s(id, 1);
    emit(b).store(MemFlagsData::trusted(), next_id, id_addr, 0);
    let base_hdr = emit(b).iconst(I64, make_hdr(KIND_STRUCT, shape.shape_id, 0) as i64);
    let shifted_id = emit(b).ishl_imm_s(id, META_SHIFT as i64);
    let hdr = emit(b).bor(base_hdr, shifted_id);
    emit(b).store(MemFlagsData::trusted(), hdr, hp, STRUCT_HDR_OFF as i32);
    let nil_v = emit(b).iconst(I64, VAL_NIL as i64);
    let int_nil_v = emit(b).iconst(I64, INT_NIL_SENTINEL);
    let zero_v = emit(b).iconst(I64, 0);
    emit(b).store(MemFlagsData::trusted(), nil_v, hp, STRUCT_META_OFF as i32);
    for fi in &shape.fields {
        let init_v = match fi.kind {
            FIELD_VAL => nil_v,
            FIELD_I64_OPT => int_nil_v,
            _ => zero_v,
        };
        emit(b).store(MemFlagsData::trusted(), init_v, hp, fi.offset as i32);
    }
    let masked = emit(b).band_imm_s(hp, PAYLOAD_MASK as i64);
    let tag_base = emit(b).iconst(I64, TAG_OBJ_BASE as i64);
    let tagged = emit(b).bor(masked, tag_base);
    emit(b).jump(merge, &[tagged.into()]);
}

pub(super) fn emit_trap_index_nil(ctx: &mut CodegenCtx<'_>, b: &mut FunctionBuilder<'_>) {
    let fref = ctx.module.declare_func_in_func(ctx.rt.raise_index_nil, b.func);
    emit(b).call(fref, &[]);
    emit(b).trap(ir::TrapCode::user(1).unwrap());
}

pub(super) fn emit_struct_non_nil_guard(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    tv: ir::Value,
    maybe_nil: bool,
    table_lid: Option<LocalId>,
) {
    if !maybe_nil || table_lid.is_some_and(|l| fs.proven_non_nil.contains(&l)) {
        return;
    }
    let (ok_blk, trap_blk) = (b.create_block(), b.create_block());
    let tag = tag_of_ir(b, tv);
    let is_obj = emit(b).icmp_imm_s(IntCC::Equal, tag, TAG_OBJ as i64);
    emit(b).brif(is_obj, ok_blk, &[], trap_blk, &[]);
    b.switch_to_block(trap_blk);
    b.seal_block(trap_blk);
    emit_trap_index_nil(ctx, b);
    b.switch_to_block(ok_blk);
    b.seal_block(ok_blk);
    if let Some(lid) = table_lid {
        mark_proven_non_nil(ctx.prog, fs, fidx, lid);
    }
}

pub(super) fn emit_struct_field_get(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    tv: ir::Value,
    shape_id: u16,
    maybe_nil: bool,
    table_lid: Option<LocalId>,
    key: StrId,
) -> ExprVal {
    let Some(fi) = ctx.facts.find_struct_field(shape_id, key).cloned() else {
        let kv = ctx.str_val_expr(b, key);
        let fref = ctx.module.declare_func_in_func(ctx.rt.tbl_get, b.func);
        let inst = emit(b).call(fref, &[tv, kv]);
        return ExprVal {
            val: b.inst_results(inst)[0],
            repr: Repr::Val,
            ty: ctx.facts.field_types[key.0 as usize],
        };
    };
    let out_ty = match fi.kind {
        FIELD_I64 => ValType::Int,
        FIELD_I64_OPT => ValType::IntOrNil,
        FIELD_F64 => ValType::Float,
        FIELD_BOOL => ValType::Bool,
        _ if !fi.always_init && ctx.facts.meta_defined_keys[key.0 as usize] => {
            fi.val_ty.join(ctx.facts.field_types[key.0 as usize])
        }
        _ => fi.val_ty,
    };
    let want_repr = match fi.kind {
        FIELD_VAL => Repr::Val,
        FIELD_I64_OPT => Repr::IntOrNil,
        _ => repr_for_ty(out_ty),
    };
    emit_struct_non_nil_guard(ctx, fs, b, fidx, tv, maybe_nil, table_lid);
    let val = load_struct_slot(ctx, b, tv, &fi, key);
    ExprVal { val, repr: want_repr, ty: out_ty }
}

fn load_struct_slot(
    ctx: &mut CodegenCtx<'_>,
    b: &mut FunctionBuilder<'_>,
    tv: ir::Value,
    fi: &StructFieldInfo,
    key: StrId,
) -> ir::Value {
    let ptr = make_arr_base(b, tv);
    match fi.kind {
        FIELD_I64 | FIELD_I64_OPT => emit(b).load(I64, MemFlagsData::trusted(), ptr, fi.offset as i32),
        FIELD_F64 => emit(b).load(F64, MemFlagsData::trusted(), ptr, fi.offset as i32),
        FIELD_BOOL => emit(b).load(I8, MemFlagsData::trusted(), ptr, fi.offset as i32),
        _ => {
            let v = emit(b).load(I64, MemFlagsData::trusted(), ptr, fi.offset as i32);
            if fi.always_init || !ctx.facts.meta_defined_keys[key.0 as usize] {
                return v;
            }
            let (ok_blk, miss_blk, merge) = (b.create_block(), b.create_block(), b.create_block());
            b.append_block_param(merge, I64);
            let is_non_nil = emit(b).icmp_imm_s(IntCC::NotEqual, v, VAL_NIL as i64);
            emit(b).brif(is_non_nil, ok_blk, &[], miss_blk, &[]);
            b.switch_to_block(ok_blk);
            b.seal_block(ok_blk);
            emit(b).jump(merge, &[v.into()]);
            b.switch_to_block(miss_blk);
            b.seal_block(miss_blk);
            let kv = ctx.str_val_expr(b, key);
            let fref = ctx.module.declare_func_in_func(ctx.rt.tbl_get, b.func);
            let inst = emit(b).call(fref, &[tv, kv]);
            let mv = b.inst_results(inst)[0];
            emit(b).jump(merge, &[mv.into()]);
            b.switch_to_block(merge);
            b.seal_block(merge);
            b.block_params(merge)[0]
        }
    }
}

pub(super) fn emit_struct_field_store(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    tv: ir::Value,
    shape_id: u16,
    maybe_nil: bool,
    table_lid: Option<LocalId>,
    key: StrId,
    val_ev: ExprVal,
) {
    let Some(fi) = ctx.facts.find_struct_field(shape_id, key).cloned() else {
        let kv = ctx.str_val_expr(b, key);
        let vv = to_val(b, val_ev);
        let fref = ctx.module.declare_func_in_func(ctx.rt.tbl_set, b.func);
        emit(b).call(fref, &[tv, kv, vv]);
        return;
    };
    emit_struct_non_nil_guard(ctx, fs, b, fidx, tv, maybe_nil, table_lid);
    store_struct_slot(ctx, b, tv, &fi, val_ev);
}

fn emit_shape_mask_hit(b: &mut FunctionBuilder<'_>, tv: ir::Value, shape_mask: u64) -> ir::Value {
    let ptr = make_arr_base(b, tv);
    let hdr = emit(b).load(I64, MemFlagsData::trusted(), ptr, STRUCT_HDR_OFF as i32);
    let shifted = emit(b).ushr_imm_u(hdr, SUB_SHIFT as i64);
    let sid = emit(b).band_imm_s(shifted, SUB_MASK as i64);
    let in_u64 = emit(b).icmp_imm_u(IntCC::UnsignedLessThan, sid, 64);
    let mask_v = emit(b).iconst(I64, shape_mask as i64);
    let shifted_mask = emit(b).ushr(mask_v, sid);
    let has_bit = emit(b).band_imm_s(shifted_mask, 1);
    let bit_set = emit(b).icmp_imm_s(IntCC::NotEqual, has_bit, 0);
    emit(b).band(in_u64, bit_set)
}

pub(super) fn emit_shared_field_get(
    ctx: &mut CodegenCtx<'_>,
    b: &mut FunctionBuilder<'_>,
    tv: ir::Value,
    key: StrId,
    (shape_mask, offset, kind, out_ty): (u64, u16, u8, ValType),
) -> ExprVal {
    let (chk_blk, fast_blk, slow_blk, merge) = (b.create_block(), b.create_block(), b.create_block(), b.create_block());
    b.append_block_param(merge, I64);
    let tag = tag_of_ir(b, tv);
    let is_obj = emit(b).icmp_imm_s(IntCC::Equal, tag, TAG_OBJ as i64);
    emit(b).brif(is_obj, chk_blk, &[], slow_blk, &[]);
    b.switch_to_block(chk_blk);
    b.seal_block(chk_blk);
    let hit = emit_shape_mask_hit(b, tv, shape_mask);
    emit(b).brif(hit, fast_blk, &[], slow_blk, &[]);
    b.switch_to_block(fast_blk);
    b.seal_block(fast_blk);
    let ptr = make_arr_base(b, tv);
    let fv = match kind {
        FIELD_I64 => {
            let raw = emit(b).load(I64, MemFlagsData::trusted(), ptr, offset as i32);
            to_val(b, ExprVal { val: raw, repr: Repr::I64, ty: ValType::Int })
        }
        FIELD_I64_OPT => {
            let raw = emit(b).load(I64, MemFlagsData::trusted(), ptr, offset as i32);
            to_val(b, ExprVal { val: raw, repr: Repr::IntOrNil, ty: ValType::IntOrNil })
        }
        FIELD_F64 => emit(b).load(I64, MemFlagsData::trusted(), ptr, offset as i32),
        FIELD_BOOL => {
            let raw = emit(b).load(I8, MemFlagsData::trusted(), ptr, offset as i32);
            to_val(b, ExprVal { val: raw, repr: Repr::Bool, ty: ValType::Bool })
        }
        _ => emit(b).load(I64, MemFlagsData::trusted(), ptr, offset as i32),
    };
    emit(b).jump(merge, &[fv.into()]);
    b.switch_to_block(slow_blk);
    b.seal_block(slow_blk);
    let kv = ctx.str_val_expr(b, key);
    let fref = ctx.module.declare_func_in_func(ctx.rt.tbl_get, b.func);
    let inst = emit(b).call(fref, &[tv, kv]);
    let sv = b.inst_results(inst)[0];
    emit(b).jump(merge, &[sv.into()]);
    b.switch_to_block(merge);
    b.seal_block(merge);
    ExprVal {
        val: b.block_params(merge)[0],
        repr: Repr::Val,
        ty: out_ty.join(ctx.facts.field_types[key.0 as usize]),
    }
}

pub(super) fn emit_shared_field_store(
    ctx: &mut CodegenCtx<'_>,
    b: &mut FunctionBuilder<'_>,
    tv: ir::Value,
    key: StrId,
    val_ev: ExprVal,
    (shape_mask, offset, kind, _): (u64, u16, u8, ValType),
) -> bool {
    let type_ok = kind == FIELD_VAL
        || (kind == FIELD_I64 && val_ev.ty == ValType::Int)
        || (kind == FIELD_I64_OPT && matches!(val_ev.ty, ValType::Int | ValType::IntOrNil | ValType::Nil))
        || (kind == FIELD_F64 && matches!(val_ev.ty, ValType::Float | ValType::Int))
        || (kind == FIELD_BOOL && val_ev.ty == ValType::Bool);
    if !type_ok {
        return false;
    }
    let (chk_blk, fast_blk, slow_blk, done_blk) = (b.create_block(), b.create_block(), b.create_block(), b.create_block());
    let tag = tag_of_ir(b, tv);
    let is_obj = emit(b).icmp_imm_s(IntCC::Equal, tag, TAG_OBJ as i64);
    emit(b).brif(is_obj, chk_blk, &[], slow_blk, &[]);
    b.switch_to_block(chk_blk);
    b.seal_block(chk_blk);
    let hit = emit_shape_mask_hit(b, tv, shape_mask);
    emit(b).brif(hit, fast_blk, &[], slow_blk, &[]);
    b.switch_to_block(fast_blk);
    b.seal_block(fast_blk);
    let fi = StructFieldInfo { key, offset, kind, val_ty: val_ev.ty, always_init: kind != FIELD_I64_OPT };
    store_struct_slot(ctx, b, tv, &fi, val_ev);
    emit(b).jump(done_blk, &[]);
    b.switch_to_block(slow_blk);
    b.seal_block(slow_blk);
    let kv = ctx.str_val_expr(b, key);
    let vv = to_val(b, val_ev);
    let fref = ctx.module.declare_func_in_func(ctx.rt.tbl_set, b.func);
    emit(b).call(fref, &[tv, kv, vv]);
    emit(b).jump(done_blk, &[]);
    b.switch_to_block(done_blk);
    b.seal_block(done_blk);
    true
}

fn store_struct_slot(
    ctx: &mut CodegenCtx<'_>,
    b: &mut FunctionBuilder<'_>,
    tv: ir::Value,
    fi: &StructFieldInfo,
    val_ev: ExprVal,
) {
    let ptr = make_arr_base(b, tv);
    match fi.kind {
        FIELD_I64 => {
            let iv = convert_repr(b, val_ev, Repr::I64);
            emit(b).store(MemFlagsData::trusted(), iv, ptr, fi.offset as i32);
        }
        FIELD_I64_OPT => {
            let iv = convert_repr(b, val_ev, Repr::IntOrNil);
            emit(b).store(MemFlagsData::trusted(), iv, ptr, fi.offset as i32);
        }
        FIELD_F64 => {
            let fv = val_to_f64(ctx, b, val_ev);
            emit(b).store(MemFlagsData::trusted(), fv, ptr, fi.offset as i32);
        }
        FIELD_BOOL => {
            let bv = to_bool(b, val_ev);
            let w = emit(b).uextend(I64, bv);
            emit(b).store(MemFlagsData::trusted(), w, ptr, fi.offset as i32);
        }
        _ => {
            let v = to_val(b, val_ev);
            emit(b).store(MemFlagsData::trusted(), v, ptr, fi.offset as i32);
        }
    }
}
