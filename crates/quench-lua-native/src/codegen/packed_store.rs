//! Packed-array and generic table element write lowering.

use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::types::{F64, I64, I8};
use cranelift_codegen::ir::{self, InstBuilder, MemFlagsData};
use cranelift_frontend::{FunctionBuilder, Variable};
use cranelift_module::Module;

use crate::abi::{
    ARR_BYTE_BOOL, ARR_CAP_OFF, ARR_DATA_OFF, ARR_FLOAT64, ARR_INT64, ARR_LEN_OFF, ARR_SIZED_VAL,
    ARR_VAL, BYTE_FALSE, BYTE_NIL, BYTE_TRUE, INT_NIL_SENTINEL, PTR_ALIGN, TAG_ARR, TAG_INT,
    VAL_NIL,
};
use crate::hir::{IrExpr, LocalId};
use crate::types::ValType;

use super::func::{
    convert_repr, is_tag_arr_or_unboxed, load_local_val, load_root_slot, make_arr_base,
    push_temp_root, tag_of_ir, to_bool, to_val, ExprVal, FuncState, Repr,
};
use super::loops::{match_hoisted_idx_key, refresh_hoisted_arr_ptrs};
use super::{emit, CodegenCtx};

pub(super) fn emit_index_store(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    table: &IrExpr,
    key: &IrExpr,
    ev: ExprVal,
) {
    if let IrExpr::Local(al) = table
        && let Some((kl, off)) = match_hoisted_idx_key(key)
        && let Some(&(_, kind, data_var, _, _)) = fs
            .hoisted_arrs
            .iter()
            .find(|&&(a, _, _, v, o)| a == *al && v == kl && o == off)
        && is_safe_hoisted_store(kind, ev)
    {
        let kl_val = load_local_val(fs, b, kl);
        let base_i = convert_repr(b, kl_val, Repr::I64);
        let idx_i = if off != 0 { emit(b).iadd_imm_s(base_i, off) } else { base_i };
        let data_ptr = b.use_var(data_var);
        emit_hoisted_store(b, data_ptr, idx_i, kind, ev);
        return;
    }
    if let IrExpr::Local(al) = table
        && let Some(&(_, kind, data_var, cap_var)) = fs.hoisted_arr_ptrs.iter().find(|&&(a, ..)| a == *al)
        && is_safe_hoisted_store(kind, ev)
    {
        emit_hoisted_ptr_store(ctx, fs, b, fidx, *al, (kind, data_var, cap_var), key, ev);
        return;
    }
    let saved = fs.temp_cursor;
    let val_slot = (ev.repr == Repr::Val
        && (!super::budget::expr_cannot_alloc(table) || !super::budget::expr_cannot_alloc(key)))
    .then(|| push_temp_root(fs, b, ev.val))
    .flatten();
    let tbl_ev = super::expr::emit_expr(ctx, fs, b, fidx, table);
    let tbl_v = to_val(b, tbl_ev);
    let tbl_slot = (!super::budget::expr_cannot_alloc(key))
        .then(|| push_temp_root(fs, b, tbl_v))
        .flatten();
    let key_ev = super::expr::emit_expr(ctx, fs, b, fidx, key);
    let tbl_cur = load_root_slot_or(fs, b, tbl_slot, tbl_ev.val);
    let val_cur = ExprVal { val: load_root_slot_or(fs, b, val_slot, ev.val), ..ev };
    if let Some((kind, maybe_nil, track_len, _)) = is_tag_arr_or_unboxed(tbl_ev.ty)
        && matches!(key_ev.ty, ValType::Int | ValType::IntOrNil | ValType::Any)
    {
        emit_packed_arr_set(ctx, b, tbl_cur, (maybe_nil, track_len), kind, key_ev, val_cur);
    } else {
        let val_v = to_val(b, val_cur);
        emit_generic_tbl_set(ctx, b, tbl_cur, key_ev, val_v);
    }
    if !fs.hoisted_arr_ptrs.is_empty() {
        refresh_hoisted_arr_ptrs(fs, b);
    }
    fs.restore_temp_roots(b, saved);
}

fn emit_hoisted_ptr_store(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    al: LocalId,
    (kind, data_var, cap_var): (u16, Variable, Variable),
    key: &IrExpr,
    ev: ExprVal,
) {
    let saved = fs.temp_cursor;
    let val_slot = (ev.repr == Repr::Val).then(|| push_temp_root(fs, b, ev.val)).flatten();
    let key_ev = super::expr::emit_expr(ctx, fs, b, fidx, key);
    let val_cur = ExprVal { val: load_root_slot_or(fs, b, val_slot, ev.val), ..ev };
    if key_ev.repr != Repr::I64 {
        let tbl_cur = load_local_val(fs, b, al).val;
        let tbl_ty = ctx.facts.local_types[fidx][al.0 as usize];
        if let Some((k, maybe_nil, track_len, _)) = is_tag_arr_or_unboxed(tbl_ty)
            && matches!(key_ev.ty, ValType::Int | ValType::IntOrNil | ValType::Any)
        {
            emit_packed_arr_set(ctx, b, tbl_cur, (maybe_nil, track_len), k, key_ev, val_cur);
        } else {
            let val_v = to_val(b, val_cur);
            emit_generic_tbl_set(ctx, b, tbl_cur, key_ev, val_v);
        }
        refresh_hoisted_arr_ptrs(fs, b);
        fs.restore_temp_roots(b, saved);
        return;
    }
    let cap = b.use_var(cap_var);
    let data_ptr = b.use_var(data_var);
    let idx_sub_1 = emit(b).iadd_imm_s(key_ev.val, -1);
    let in_bounds = emit(b).icmp(IntCC::UnsignedLessThan, idx_sub_1, cap);
    let (fast_blk, slow_blk, done_blk) = (b.create_block(), b.create_block(), b.create_block());
    emit(b).brif(in_bounds, fast_blk, &[], slow_blk, &[]);
    b.switch_to_block(fast_blk);
    b.seal_block(fast_blk);
    emit_hoisted_store(b, data_ptr, key_ev.val, kind, val_cur);
    emit(b).jump(done_blk, &[]);
    b.switch_to_block(slow_blk);
    b.seal_block(slow_blk);
    let tbl_cur = load_local_val(fs, b, al).val;
    call_packed_set_slow(ctx, b, tbl_cur, key_ev, val_cur);
    refresh_hoisted_arr_ptrs(fs, b);
    emit(b).jump(done_blk, &[]);
    b.switch_to_block(done_blk);
    b.seal_block(done_blk);
    fs.restore_temp_roots(b, saved);
}

fn is_safe_hoisted_store(kind: u16, ev: ExprVal) -> bool {
    match kind {
        ARR_BYTE_BOOL | ARR_VAL => true,
        ARR_INT64 => ev.repr == Repr::I64 || matches!(ev.ty, ValType::Nil | ValType::Int),
        ARR_FLOAT64 => {
            matches!(ev.repr, Repr::F64 | Repr::I64) || matches!(ev.ty, ValType::Nil | ValType::Float)
        }
        _ => false,
    }
}

fn emit_hoisted_store(b: &mut FunctionBuilder<'_>, data: ir::Value, idx: ir::Value, kind: u16, val_ev: ExprVal) {
    match kind {
        ARR_BYTE_BOOL => {
            let elem_ptr = emit(b).iadd(data, idx);
            let bv = encode_byte_bool(b, val_ev);
            emit(b).store(MemFlagsData::trusted(), bv, elem_ptr, 0);
        }
        ARR_INT64 => {
            let off = emit(b).imul_imm_s(idx, PTR_ALIGN as i64);
            let elem_ptr = emit(b).iadd(data, off);
            let raw = if val_ev.ty == ValType::Nil {
                emit(b).iconst(I64, INT_NIL_SENTINEL)
            } else {
                convert_repr(b, val_ev, Repr::I64)
            };
            emit(b).store(MemFlagsData::trusted(), raw, elem_ptr, 0);
        }
        ARR_FLOAT64 => {
            let off = emit(b).imul_imm_s(idx, PTR_ALIGN as i64);
            let elem_ptr = emit(b).iadd(data, off);
            let bits = if val_ev.repr == Repr::I64 {
                let fv = emit(b).fcvt_from_sint(F64, val_ev.val);
                emit(b).bitcast(I64, MemFlagsData::new(), fv)
            } else {
                to_val(b, val_ev)
            };
            emit(b).store(MemFlagsData::trusted(), bits, elem_ptr, 0);
        }
        _ => {
            let off = emit(b).imul_imm_s(idx, PTR_ALIGN as i64);
            let elem_ptr = emit(b).iadd(data, off);
            let v = to_val(b, val_ev);
            emit(b).store(MemFlagsData::trusted(), v, elem_ptr, 0);
        }
    }
}

fn load_root_slot_or(
    fs: &FuncState,
    b: &mut FunctionBuilder<'_>,
    slot: Option<usize>,
    fallback: ir::Value,
) -> ir::Value {
    match slot {
        Some(idx) => load_root_slot(fs, b, idx),
        None => fallback,
    }
}

fn emit_generic_tbl_set(
    ctx: &mut CodegenCtx<'_>,
    b: &mut FunctionBuilder<'_>,
    tbl: ir::Value,
    key_ev: ExprVal,
    val: ir::Value,
) {
    if key_ev.repr == Repr::I64 {
        let fref = ctx.module.declare_func_in_func(ctx.rt.tbl_set_int, b.func);
        emit(b).call(fref, &[tbl, key_ev.val, val]);
    } else {
        let kv = to_val(b, key_ev);
        let fref = ctx.module.declare_func_in_func(ctx.rt.tbl_set, b.func);
        emit(b).call(fref, &[tbl, kv, val]);
    }
}

fn emit_packed_arr_set(
    ctx: &mut CodegenCtx<'_>,
    b: &mut FunctionBuilder<'_>,
    tbl: ir::Value,
    (maybe_nil, track_len): (bool, bool),
    kind: u16,
    key_ev: ExprVal,
    val_ev: ExprVal,
) {
    let fast_idx = b.create_block();
    let slow_blk = b.create_block();
    let done_blk = b.create_block();
    if maybe_nil {
        guard_arr_tag(b, tbl, slow_blk);
    }
    branch_on_int(b, key_ev, fast_idx, slow_blk);
    b.switch_to_block(fast_idx);
    b.seal_block(fast_idx);
    let idx_i = convert_repr(b, key_ev, Repr::I64);
    let arr_ptr = make_arr_base(b, tbl);
    let cap = emit(b).load(I64, MemFlagsData::trusted(), arr_ptr, ARR_CAP_OFF as i32);
    let idx_sub_1 = emit(b).iadd_imm_s(idx_i, -1);
    let in_bounds = emit(b).icmp(IntCC::UnsignedLessThan, idx_sub_1, cap);
    let store_blk = b.create_block();
    emit(b).brif(in_bounds, store_blk, &[], slow_blk, &[]);
    b.switch_to_block(store_blk);
    b.seal_block(store_blk);
    let data = emit(b).load(I64, MemFlagsData::trusted(), arr_ptr, ARR_DATA_OFF as i32);
    store_packed_elem(b, arr_ptr, data, idx_i, (kind, track_len), val_ev, slow_blk, done_blk);
    b.switch_to_block(slow_blk);
    b.seal_block(slow_blk);
    call_packed_set_slow(ctx, b, tbl, key_ev, val_ev);
    emit(b).jump(done_blk, &[]);
    b.switch_to_block(done_blk);
    b.seal_block(done_blk);
}

fn guard_arr_tag(b: &mut FunctionBuilder<'_>, tbl: ir::Value, slow_blk: ir::Block) {
    let tag = tag_of_ir(b, tbl);
    let is_arr = emit(b).icmp_imm_s(IntCC::Equal, tag, TAG_ARR as i64);
    let check_key = b.create_block();
    emit(b).brif(is_arr, check_key, &[], slow_blk, &[]);
    b.switch_to_block(check_key);
    b.seal_block(check_key);
}

fn branch_on_int(b: &mut FunctionBuilder<'_>, ev: ExprVal, ok_blk: ir::Block, slow_blk: ir::Block) {
    if ev.repr == Repr::I64 {
        emit(b).jump(ok_blk, &[]);
        return;
    }
    let tag = tag_of_ir(b, ev.val);
    let is_i = emit(b).icmp_imm_s(IntCC::Equal, tag, TAG_INT as i64);
    emit(b).brif(is_i, ok_blk, &[], slow_blk, &[]);
}

fn store_packed_elem(
    b: &mut FunctionBuilder<'_>,
    arr_ptr: ir::Value,
    data: ir::Value,
    idx: ir::Value,
    (kind, track_len): (u16, bool),
    val_ev: ExprVal,
    slow_blk: ir::Block,
    done_blk: ir::Block,
) {
    match kind {
        ARR_BYTE_BOOL => {
            let elem_ptr = emit(b).iadd(data, idx);
            let byte_v = encode_byte_bool(b, val_ev);
            emit(b).store(MemFlagsData::trusted(), byte_v, elem_ptr, 0);
            mark_len_dirty_and_done(b, arr_ptr, track_len, done_blk);
        }
        ARR_INT64 => store_packed_i64(b, arr_ptr, data, idx, track_len, val_ev, slow_blk, done_blk),
        ARR_FLOAT64 => store_packed_f64(b, arr_ptr, data, idx, track_len, val_ev, slow_blk, done_blk),
        ARR_VAL | ARR_SIZED_VAL => {
            let off = emit(b).imul_imm_s(idx, PTR_ALIGN as i64);
            let elem_ptr = emit(b).iadd(data, off);
            let v = to_val(b, val_ev);
            emit(b).store(MemFlagsData::trusted(), v, elem_ptr, 0);
            mark_len_dirty_and_done(b, arr_ptr, track_len && kind != ARR_SIZED_VAL, done_blk);
        }
        _ => {
            emit(b).jump(slow_blk, &[]);
        }
    }
}

fn store_packed_i64(
    b: &mut FunctionBuilder<'_>,
    arr_ptr: ir::Value,
    data: ir::Value,
    idx: ir::Value,
    track_len: bool,
    val_ev: ExprVal,
    slow_blk: ir::Block,
    done_blk: ir::Block,
) {
    let off = emit(b).imul_imm_s(idx, PTR_ALIGN as i64);
    let elem_ptr = emit(b).iadd(data, off);
    if val_ev.ty == ValType::Nil {
        let s = emit(b).iconst(I64, INT_NIL_SENTINEL);
        emit(b).store(MemFlagsData::trusted(), s, elem_ptr, 0);
        mark_len_dirty_and_done(b, arr_ptr, track_len, done_blk);
    } else if val_ev.repr == Repr::I64 {
        emit(b).store(MemFlagsData::trusted(), val_ev.val, elem_ptr, 0);
        mark_len_dirty_and_done(b, arr_ptr, track_len, done_blk);
    } else if val_ev.repr == Repr::F64 {
        emit(b).jump(slow_blk, &[]);
    } else {
        let ok_blk = b.create_block();
        branch_on_int(b, val_ev, ok_blk, slow_blk);
        b.switch_to_block(ok_blk);
        b.seal_block(ok_blk);
        let iv = convert_repr(b, val_ev, Repr::I64);
        emit(b).store(MemFlagsData::trusted(), iv, elem_ptr, 0);
        mark_len_dirty_and_done(b, arr_ptr, track_len, done_blk);
    }
}

fn store_packed_f64(
    b: &mut FunctionBuilder<'_>,
    arr_ptr: ir::Value,
    data: ir::Value,
    idx: ir::Value,
    track_len: bool,
    val_ev: ExprVal,
    slow_blk: ir::Block,
    done_blk: ir::Block,
) {
    let off = emit(b).imul_imm_s(idx, PTR_ALIGN as i64);
    let elem_ptr = emit(b).iadd(data, off);
    if val_ev.ty == ValType::Nil || val_ev.repr == Repr::F64 {
        let val_v = to_val(b, val_ev);
        emit(b).store(MemFlagsData::trusted(), val_v, elem_ptr, 0);
        mark_len_dirty_and_done(b, arr_ptr, track_len, done_blk);
    } else if val_ev.repr == Repr::I64 {
        let fv = emit(b).fcvt_from_sint(F64, val_ev.val);
        let bits = emit(b).bitcast(I64, MemFlagsData::new(), fv);
        emit(b).store(MemFlagsData::trusted(), bits, elem_ptr, 0);
        mark_len_dirty_and_done(b, arr_ptr, track_len, done_blk);
    } else {
        let is_ok = emit(b).icmp_imm_u(IntCC::UnsignedLessThanOrEqual, val_ev.val, VAL_NIL as i64);
        let ok_blk = b.create_block();
        emit(b).brif(is_ok, ok_blk, &[], slow_blk, &[]);
        b.switch_to_block(ok_blk);
        b.seal_block(ok_blk);
        emit(b).store(MemFlagsData::trusted(), val_ev.val, elem_ptr, 0);
        mark_len_dirty_and_done(b, arr_ptr, track_len, done_blk);
    }
}

#[inline]
fn mark_len_dirty_and_done(
    b: &mut FunctionBuilder<'_>,
    arr_ptr: ir::Value,
    track_len: bool,
    done_blk: ir::Block,
) {
    if track_len {
        let neg_one = emit(b).iconst(I64, -1);
        emit(b).store(MemFlagsData::trusted(), neg_one, arr_ptr, ARR_LEN_OFF as i32);
    }
    emit(b).jump(done_blk, &[]);
}

fn encode_byte_bool(b: &mut FunctionBuilder<'_>, val_ev: ExprVal) -> ir::Value {
    if val_ev.ty == ValType::Nil {
        return emit(b).iconst(I8, BYTE_NIL as i64);
    }
    let bool_i8 = to_bool(b, val_ev);
    let t_v = emit(b).iconst(I8, BYTE_TRUE as i64);
    let f_v = emit(b).iconst(I8, BYTE_FALSE as i64);
    let res = emit(b).select(bool_i8, t_v, f_v);
    if val_ev.repr == Repr::Val {
        let is_nil = emit(b).icmp_imm_s(IntCC::Equal, val_ev.val, VAL_NIL as i64);
        let nil_v = emit(b).iconst(I8, BYTE_NIL as i64);
        emit(b).select(is_nil, nil_v, res)
    } else {
        res
    }
}

fn call_packed_set_slow(
    ctx: &mut CodegenCtx<'_>,
    b: &mut FunctionBuilder<'_>,
    tbl: ir::Value,
    key_ev: ExprVal,
    val_ev: ExprVal,
) {
    let val_v = to_val(b, val_ev);
    if key_ev.repr == Repr::I64 {
        let fref = ctx.module.declare_func_in_func(ctx.rt.tbl_set_int, b.func);
        emit(b).call(fref, &[tbl, key_ev.val, val_v]);
    } else {
        let kv = to_val(b, key_ev);
        let fref = ctx.module.declare_func_in_func(ctx.rt.tbl_set, b.func);
        emit(b).call(fref, &[tbl, kv, val_v]);
    }
}
