//! Specialized call-site fast paths: metatable caching, field-callee PIC, and inline builtins.

use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::types::I64;
use cranelift_codegen::ir::{self, InstBuilder, MemFlagsData};
use cranelift_frontend::FunctionBuilder;
use cranelift_module::Module;

use crate::abi::{PTR_ALIGN, STRUCT_META_OFF, TAG_FN, TAG_OBJ, TAG_TBL, TBL_META_OFF, VAL_NIL};
use crate::hir::*;
use crate::types::ValType;

use super::call::{
    emit_indirect_closure_call, emit_pic_direct_hit, eval_and_root_args, invoke_rooted_rt_call,
    method_direct_ret_repr,
};
use super::expr::{emit_expr, load_root_or};
use super::func::{
    clif_ty_for_repr, convert_repr, make_arr_base, push_temp_root, store_extra_ret_count,
    tag_of_ir, to_val, ExprVal, FuncState, Repr,
};
use super::{emit, CodegenCtx};

const SETMETATABLE_ARGC: usize = 2;

pub(super) fn try_emit_builtin_extra(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    call: &IrCall,
) -> Option<ExprVal> {
    let IrExpr::BuiltinFn(bf) = *call.callee else {
        return None;
    };
    if bf == BuiltinFn::Setmetatable && call.args.len() == SETMETATABLE_ARGC {
        return Some(emit_setmetatable(ctx, fs, b, fidx, &call.args));
    }
    let _ = eval_and_root_args;
    None
}

fn emit_setmetatable(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    args: &[IrExpr],
) -> ExprVal {
    if !ctx.facts.uses_getmetatable
        && let Some(target_expr) = match_static_index_target(&ctx.prog.strings, &args[1])
        && let Some(pic_slot) = ctx.alloc_pic_slot()
    {
        return emit_interned_meta(ctx, fs, b, fidx, &args[0], target_expr, pic_slot);
    }
    emit_setmetatable_direct(ctx, fs, b, fidx, &args[0], &args[1])
}

fn match_static_index_target<'a>(strings: &[Vec<u8>], arg1: &'a IrExpr) -> Option<&'a IrExpr> {
    let IrExpr::Table { fields, .. } = arg1 else {
        return None;
    };
    if fields.len() != 1 {
        return None;
    }
    let IrTableField::Named(k, target) = &fields[0] else {
        return None;
    };
    (strings[k.0 as usize] == b"__index").then_some(target)
}

fn emit_setmetatable_direct(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    tbl_expr: &IrExpr,
    meta_expr: &IrExpr,
) -> ExprVal {
    let saved = fs.temp_cursor;
    let t_ev = emit_expr(ctx, fs, b, fidx, tbl_expr);
    let out_ty = if matches!(t_ev.ty, ValType::Struct(..)) { t_ev.ty } else { ValType::Table };
    let t_raw = to_val(b, t_ev);
    let t_slot = push_temp_root(fs, b, t_raw);
    let m_ev = emit_expr(ctx, fs, b, fidx, meta_expr);
    let m_raw = to_val(b, m_ev);
    let tbl_cur = load_root_or(fs, b, t_slot, t_raw);
    let fref = ctx.module.declare_func_in_func(ctx.rt.setmetatable, b.func);
    let inst = emit(b).call(fref, &[tbl_cur, m_raw]);
    fs.restore_temp_roots(b, saved);
    ExprVal { val: b.inst_results(inst)[0], repr: Repr::Val, ty: out_ty }
}

fn emit_interned_meta(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    tbl_expr: &IrExpr,
    target_expr: &IrExpr,
    pic_slot: usize,
) -> ExprVal {
    let saved = fs.temp_cursor;
    let t_ev = emit_expr(ctx, fs, b, fidx, tbl_expr);
    let out_ty = if matches!(t_ev.ty, ValType::Struct(..)) { t_ev.ty } else { ValType::Table };
    let t_raw = to_val(b, t_ev);
    let t_slot = push_temp_root(fs, b, t_raw);
    let tgt_ev = emit_expr(ctx, fs, b, fidx, target_expr);
    let tgt_raw = to_val(b, tgt_ev);
    let tgt_slot = push_temp_root(fs, b, tgt_raw);
    let tgt_cur = load_root_or(fs, b, tgt_slot, tgt_raw);
    let meta = lookup_or_intern_meta(ctx, b, tgt_cur, pic_slot);
    let tbl_cur = load_root_or(fs, b, t_slot, t_raw);
    fs.restore_temp_roots(b, saved);
    let out = emit_attach_meta(ctx, b, tbl_expr, out_ty, tbl_cur, meta);
    ExprVal { val: out, repr: Repr::Val, ty: out_ty }
}

fn lookup_or_intern_meta(
    ctx: &mut CodegenCtx<'_>,
    b: &mut FunctionBuilder<'_>,
    tgt_cur: ir::Value,
    pic_slot: usize,
) -> ir::Value {
    let gv = ctx.module.declare_data_in_func(ctx.globals_data, b.func);
    let gbase = emit(b).symbol_value(I64, gv);
    let cached = emit(b).load(I64, MemFlagsData::trusted(), gbase, (pic_slot * PTR_ALIGN) as i32);
    let valid = emit(b).icmp_imm_s(IntCC::NotEqual, tgt_cur, VAL_NIL as i64);
    let same = emit(b).icmp(IntCC::Equal, tgt_cur, cached);
    let hit = emit(b).band(valid, same);
    let (hit_blk, miss_blk, merge) = (b.create_block(), b.create_block(), b.create_block());
    b.append_block_param(merge, I64);
    emit(b).brif(hit, hit_blk, &[], miss_blk, &[]);
    b.switch_to_block(hit_blk);
    b.seal_block(hit_blk);
    let cached_meta = emit(b).load(I64, MemFlagsData::trusted(), gbase, ((pic_slot + 1) * PTR_ALIGN) as i32);
    emit(b).jump(merge, &[cached_meta.into()]);
    b.switch_to_block(miss_blk);
    b.seal_block(miss_blk);
    let slot_ptr = emit(b).iadd_imm_s(gbase, (pic_slot * PTR_ALIGN) as i64);
    let fref = ctx.module.declare_func_in_func(ctx.rt.intern_meta, b.func);
    let call_inst = emit(b).call(fref, &[tgt_cur, slot_ptr]);
    let interned = b.inst_results(call_inst)[0];
    emit(b).jump(merge, &[interned.into()]);
    b.switch_to_block(merge);
    b.seal_block(merge);
    b.block_params(merge)[0]
}

fn emit_attach_meta(
    ctx: &mut CodegenCtx<'_>,
    b: &mut FunctionBuilder<'_>,
    tbl_expr: &IrExpr,
    tbl_ty: ValType,
    tbl_cur: ir::Value,
    meta: ir::Value,
) -> ir::Value {
    let is_static_struct = matches!(tbl_ty, ValType::Struct(_, false))
        || matches!(tbl_expr, IrExpr::Table { site, .. } if ctx.facts.site_struct_shape[site.0 as usize].is_some());
    if is_static_struct {
        let ptr = make_arr_base(b, tbl_cur);
        emit(b).store(MemFlagsData::trusted(), meta, ptr, STRUCT_META_OFF as i32);
        return tbl_cur;
    }
    if let IrExpr::Table { site, .. } = tbl_expr
        && ctx.facts.site_arr_kind[site.0 as usize].is_none()
        && ctx.facts.site_sized_key[site.0 as usize].is_none()
    {
        let ptr = make_arr_base(b, tbl_cur);
        emit(b).store(MemFlagsData::trusted(), meta, ptr, TBL_META_OFF as i32);
        return tbl_cur;
    }
    let tag = tag_of_ir(b, tbl_cur);
    let is_tbl = emit(b).icmp_imm_s(IntCC::Equal, tag, TAG_TBL as i64);
    let is_obj = emit(b).icmp_imm_s(IntCC::Equal, tag, TAG_OBJ as i64);
    let ok = emit(b).bor(is_tbl, is_obj);
    let (fast_blk, slow_blk, merge) = (b.create_block(), b.create_block(), b.create_block());
    b.append_block_param(merge, I64);
    emit(b).brif(ok, fast_blk, &[], slow_blk, &[]);
    b.switch_to_block(fast_blk);
    b.seal_block(fast_blk);
    let ptr = make_arr_base(b, tbl_cur);
    let tbl_off = emit(b).iconst(I64, TBL_META_OFF as i64);
    let obj_off = emit(b).iconst(I64, STRUCT_META_OFF as i64);
    let off = emit(b).select(is_obj, obj_off, tbl_off);
    let addr = emit(b).iadd(ptr, off);
    emit(b).store(MemFlagsData::trusted(), meta, addr, 0);
    emit(b).jump(merge, &[tbl_cur.into()]);
    b.switch_to_block(slow_blk);
    b.seal_block(slow_blk);
    let fref = ctx.module.declare_func_in_func(ctx.rt.setmetatable, b.func);
    let inst = emit(b).call(fref, &[tbl_cur, meta]);
    let res = b.inst_results(inst)[0];
    emit(b).jump(merge, &[res.into()]);
    b.switch_to_block(merge);
    b.seal_block(merge);
    b.block_params(merge)[0]
}

pub(super) fn emit_field_pic(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    table: &IrExpr,
    key: StrId,
    args: &[IrExpr],
    pic_slot: usize,
    multi_ret: bool,
) -> ExprVal {
    let saved = fs.temp_cursor;
    let t_ev = emit_expr(ctx, fs, b, fidx, table);
    let t_raw = to_val(b, t_ev);
    let t_slot = push_temp_root(fs, b, t_raw);
    let arg_slots = eval_and_root_args(ctx, fs, b, fidx, args);
    let tbl_v = load_root_or(fs, b, t_slot, t_raw);
    let (ret_repr, res_ty) = method_direct_ret_repr(ctx, key);
    let (hit_blk, miss_blk, merge) = (b.create_block(), b.create_block(), b.create_block());
    b.append_block_param(merge, clif_ty_for_repr(ret_repr));
    branch_on_field_pic(ctx, b, tbl_v, pic_slot, hit_blk, miss_blk);
    b.switch_to_block(hit_blk);
    b.seal_block(hit_blk);
    let hit_res = emit_field_pic_hit(ctx, fs, b, key, pic_slot, &arg_slots, multi_ret);
    emit(b).jump(merge, &[hit_res.into()]);
    b.switch_to_block(miss_blk);
    b.seal_block(miss_blk);
    let miss_raw = emit_field_pic_miss(ctx, fs, b, key, pic_slot, (t_raw, t_slot), &arg_slots, multi_ret);
    let miss_conv = convert_repr(b, ExprVal { val: miss_raw, repr: Repr::Val, ty: res_ty }, ret_repr);
    emit(b).jump(merge, &[miss_conv.into()]);
    b.switch_to_block(merge);
    b.seal_block(merge);
    fs.restore_temp_roots(b, saved);
    ExprVal { val: b.block_params(merge)[0], repr: ret_repr, ty: res_ty }
}

pub(super) fn emit_field_pic_mono(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    table: &IrExpr,
    key: StrId,
    fid: FuncId,
    args: &[IrExpr],
    pic_slot: usize,
    multi_ret: bool,
) -> ExprVal {
    let saved = fs.temp_cursor;
    let t_ev = emit_expr(ctx, fs, b, fidx, table);
    let t_raw = to_val(b, t_ev);
    let t_slot = push_temp_root(fs, b, t_raw);
    let eval_args = super::call::eval_args_preserving_repr(ctx, fs, b, fidx, args);
    let tbl_v = load_root_or(fs, b, t_slot, t_raw);
    let fi = fid.0 as usize;
    let ret_repr = super::func::direct_ret_repr(ctx.facts, fi);
    let res_ty = ctx.facts.func_returns[fi];
    let (hit_blk, miss_blk, merge) = (b.create_block(), b.create_block(), b.create_block());
    b.append_block_param(merge, clif_ty_for_repr(ret_repr));
    branch_on_field_pic(ctx, b, tbl_v, pic_slot, hit_blk, miss_blk);
    b.switch_to_block(hit_blk);
    b.seal_block(hit_blk);
    if multi_ret {
        store_extra_ret_count(ctx, b, 1);
    }
    let hit_res = super::call::emit_pic_direct_hit_ev(ctx, fs, b, fid, pic_slot, &eval_args);
    emit(b).jump(merge, &[hit_res.into()]);
    b.switch_to_block(miss_blk);
    b.seal_block(miss_blk);
    let arg_slots = super::call::box_evs_to_slots(fs, b, &eval_args);
    let miss_raw = emit_field_pic_miss(ctx, fs, b, key, pic_slot, (t_raw, t_slot), &arg_slots, multi_ret);
    let miss_conv = convert_repr(b, ExprVal { val: miss_raw, repr: Repr::Val, ty: res_ty }, ret_repr);
    emit(b).jump(merge, &[miss_conv.into()]);
    b.switch_to_block(merge);
    b.seal_block(merge);
    fs.restore_temp_roots(b, saved);
    ExprVal { val: b.block_params(merge)[0], repr: ret_repr, ty: res_ty }
}

fn branch_on_field_pic(
    ctx: &mut CodegenCtx<'_>,
    b: &mut FunctionBuilder<'_>,
    tbl_v: ir::Value,
    pic_slot: usize,
    hit_blk: ir::Block,
    miss_blk: ir::Block,
) {
    let gv = ctx.module.declare_data_in_func(ctx.globals_data, b.func);
    let gbase = emit(b).symbol_value(I64, gv);
    let cached = emit(b).load(I64, MemFlagsData::trusted(), gbase, (pic_slot * PTR_ALIGN) as i32);
    let tag = tag_of_ir(b, tbl_v);
    let is_tbl = emit(b).icmp_imm_s(IntCC::Equal, tag, TAG_TBL as i64);
    let is_obj = emit(b).icmp_imm_s(IntCC::Equal, tag, TAG_OBJ as i64);
    let valid_t = emit(b).bor(is_tbl, is_obj);
    let same = emit(b).icmp(IntCC::Equal, tbl_v, cached);
    let hit = emit(b).band(valid_t, same);
    emit(b).brif(hit, hit_blk, &[], miss_blk, &[]);
}

fn emit_field_pic_hit(
    ctx: &mut CodegenCtx<'_>,
    fs: &FuncState,
    b: &mut FunctionBuilder<'_>,
    key: StrId,
    pic_slot: usize,
    arg_slots: &[(ir::Value, Option<usize>)],
    multi_ret: bool,
) -> ir::Value {
    if multi_ret {
        store_extra_ret_count(ctx, b, 1);
    }
    if let Some(fid) = ctx.facts.single_method_target[key.0 as usize] {
        return emit_pic_direct_hit(ctx, fs, b, fid, pic_slot, arg_slots);
    }
    let gv = ctx.module.declare_data_in_func(ctx.globals_data, b.func);
    let gbase = emit(b).symbol_value(I64, gv);
    let pic_fn = emit(b).load(I64, MemFlagsData::trusted(), gbase, ((pic_slot + 1) * PTR_ALIGN) as i32);
    emit_indirect_closure_call(ctx, fs, b, pic_fn, arg_slots)
}

fn emit_field_pic_miss(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    key: StrId,
    pic_slot: usize,
    tbl: (ir::Value, Option<usize>),
    arg_slots: &[(ir::Value, Option<usize>)],
    multi_ret: bool,
) -> ir::Value {
    let tbl_cur = load_root_or(fs, b, tbl.1, tbl.0);
    let key_v = ctx.str_val_expr(b, key);
    let get_ref = ctx.module.declare_func_in_func(ctx.rt.tbl_get, b.func);
    let inst = emit(b).call(get_ref, &[tbl_cur, key_v]);
    let fn_v = b.inst_results(inst)[0];
    let fn_slot = push_temp_root(fs, b, fn_v);
    let tbl_after = load_root_or(fs, b, tbl.1, tbl.0);
    let fn_after = load_root_or(fs, b, fn_slot, fn_v);
    let t_tag = tag_of_ir(b, tbl_after);
    let f_tag = tag_of_ir(b, fn_after);
    let is_tbl = emit(b).icmp_imm_s(IntCC::Equal, t_tag, TAG_TBL as i64);
    let is_obj = emit(b).icmp_imm_s(IntCC::Equal, t_tag, TAG_OBJ as i64);
    let valid_t = emit(b).bor(is_tbl, is_obj);
    let is_fn = emit(b).icmp_imm_s(IntCC::Equal, f_tag, TAG_FN as i64);
    let ok = emit(b).band(valid_t, is_fn);
    let (cache_blk, invoke_blk) = (b.create_block(), b.create_block());
    emit(b).brif(ok, cache_blk, &[], invoke_blk, &[]);
    b.switch_to_block(cache_blk);
    b.seal_block(cache_blk);
    let gv = ctx.module.declare_data_in_func(ctx.globals_data, b.func);
    let gbase = emit(b).symbol_value(I64, gv);
    emit(b).store(MemFlagsData::trusted(), tbl_after, gbase, (pic_slot * PTR_ALIGN) as i32);
    emit(b).store(MemFlagsData::trusted(), fn_after, gbase, ((pic_slot + 1) * PTR_ALIGN) as i32);
    emit(b).jump(invoke_blk, &[]);
    b.switch_to_block(invoke_blk);
    b.seal_block(invoke_blk);
    invoke_rooted_rt_call(ctx, fs, b, fn_after, fn_slot, arg_slots, multi_ret)
}
