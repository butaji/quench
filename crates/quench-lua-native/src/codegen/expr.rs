//! Expression lowering for literals, variables, field/packed-array reads, table ctors, and closures.

use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::types::{I16, I64, I8};
use cranelift_codegen::ir::{self, InstBuilder, MemFlagsData};
use cranelift_frontend::FunctionBuilder;
use cranelift_module::Module;

use crate::abi::{
    ARR_BYTE_BOOL, ARR_CAP_OFF, ARR_DATA_OFF, ARR_FLOAT64, ARR_INT64, ARR_LEN_OFF, ARR_SIZED_VAL,
    ARR_VAL, CLOSURE_ENV_OFF, INT_NIL_SENTINEL, PAYLOAD_MASK, PTR_ALIGN, TAG_ARR, TAG_FN_BASE,
    TAG_INT, TAG_INT_BASE, VAL_NIL,
};
use crate::hir::*;
use crate::types::ValType;

use super::expr_ops::{emit_binary, emit_unary};
use super::func::{
    convert_repr, is_tag_arr_or_unboxed, load_global, load_local_val, load_root_slot, load_upval,
    make_arr_base, push_temp_root, tag_of_ir, to_val, ExprVal, FuncState, Repr, VarSlot,
};
use super::{emit, CodegenCtx};

pub(super) fn emit_expr(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    expr: &IrExpr,
) -> ExprVal {
    emit_expr_multi(ctx, fs, b, fidx, expr, false)
}

pub(super) fn emit_expr_multi(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    expr: &IrExpr,
    multi_ret: bool,
) -> ExprVal {
    match expr {
        IrExpr::Nil => ExprVal { val: emit(b).iconst(I64, VAL_NIL as i64), repr: Repr::Val, ty: ValType::Nil },
        IrExpr::Bool(v) => ExprVal { val: emit(b).iconst(I8, i64::from(*v)), repr: Repr::Bool, ty: ValType::Bool },
        IrExpr::Int(i) => ExprVal { val: emit(b).iconst(I64, *i), repr: Repr::I64, ty: ValType::Int },
        IrExpr::Float(f) => ExprVal { val: emit(b).f64const(*f), repr: Repr::F64, ty: ValType::Float },
        IrExpr::Str(sid) => ExprVal { val: ctx.str_val_expr(b, *sid), repr: Repr::Val, ty: ValType::Str },
        IrExpr::Local(lid) => load_local_val(fs, b, *lid),
        IrExpr::Upval(uid, is_box) => {
            let ty = crate::resolve_clean::resolve_upval_root(ctx.prog, fidx, *uid)
                .map_or(ValType::Any, |(rf, rl)| ctx.facts.local_types[rf][rl]);
            ExprVal { val: load_upval(fs, b, *uid, *is_box), repr: Repr::Val, ty }
        }
        IrExpr::Global(gid) => ExprVal {
            val: load_global(ctx, b, *gid),
            repr: Repr::Val,
            ty: ctx.facts.global_types[gid.0 as usize],
        },
        _ => emit_expr_compound(ctx, fs, b, fidx, expr, multi_ret),
    }
}

fn emit_expr_compound(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    expr: &IrExpr,
    multi_ret: bool,
) -> ExprVal {
    match expr {
        IrExpr::ArgTable => emit_arg_table(ctx, b),
        IrExpr::BuiltinFn(bf) => emit_builtin_fn_val(ctx, b, *bf),
        IrExpr::BuiltinLib(lib) => emit_builtin_lib(ctx, b, *lib),
        IrExpr::Unary { op, expr: inner } => emit_unary(ctx, fs, b, fidx, *op, inner),
        IrExpr::Binary { op, left, right } => emit_binary(ctx, fs, b, fidx, *op, left, right),
        IrExpr::Table { site, fields } => emit_table_ctor(ctx, fs, b, fidx, *site, fields),
        IrExpr::Closure(fid) => emit_closure(ctx, fs, b, *fid),
        IrExpr::Call(call) => super::call::emit_call(ctx, fs, b, fidx, call, multi_ret),
        IrExpr::Field { table, key } => emit_field_get(ctx, fs, b, fidx, table, *key),
        IrExpr::Index { table, key } => emit_index_get(ctx, fs, b, fidx, table, key),
        _ => ExprVal { val: emit(b).iconst(I64, VAL_NIL as i64), repr: Repr::Val, ty: ValType::Nil },
    }
}

fn emit_arg_table(ctx: &mut CodegenCtx<'_>, b: &mut FunctionBuilder<'_>) -> ExprVal {
    let gv = ctx.module.declare_data_in_func(ctx.rt.lua_arg_table, b.func);
    let addr = emit(b).symbol_value(I64, gv);
    let v = emit(b).load(I64, MemFlagsData::trusted(), addr, 0);
    ExprVal { val: v, repr: Repr::Val, ty: ValType::Table }
}

fn emit_builtin_fn_val(ctx: &mut CodegenCtx<'_>, b: &mut FunctionBuilder<'_>, bf: BuiltinFn) -> ExprVal {
    let data_id = ctx.rt.builtin_closures[bf as usize];
    let gv = ctx.module.declare_data_in_func(data_id, b.func);
    let addr = emit(b).symbol_value(I64, gv);
    let tag = emit(b).iconst(I64, TAG_FN_BASE as i64);
    ExprVal { val: emit(b).bor(addr, tag), repr: Repr::Val, ty: ValType::Builtin(bf) }
}

fn emit_builtin_lib(ctx: &mut CodegenCtx<'_>, b: &mut FunctionBuilder<'_>, lib: BuiltinLib) -> ExprVal {
    let slot = emit(b).iconst(I64, lib as usize as i64);
    let fref = ctx.module.declare_func_in_func(ctx.rt.stdlib_table, b.func);
    let inst = emit(b).call(fref, &[slot]);
    ExprVal { val: b.inst_results(inst)[0], repr: Repr::Val, ty: ValType::Table }
}

fn emit_field_get(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    table: &IrExpr,
    key: StrId,
) -> ExprVal {
    let table_lid = match table {
        IrExpr::Local(l) => Some(*l),
        _ => None,
    };
    let tbl_ev = emit_expr(ctx, fs, b, fidx, table);
    let tv = to_val(b, tbl_ev);
    if let ValType::Struct(sid, maybe_nil) = tbl_ev.ty {
        return super::structs::emit_struct_field_get(ctx, fs, b, fidx, tv, sid, maybe_nil, table_lid, key);
    }
    if let ValType::SizedArr(sk, maybe_nil, _) = tbl_ev.ty
        && key == sk
    {
        return emit_sized_field_get(ctx, fs, b, fidx, tv, maybe_nil, table_lid);
    }
    if let Some(shared) = ctx.facts.shared_struct_field[key.0 as usize] {
        return super::structs::emit_shared_field_get(ctx, b, tv, key, shared);
    }
    let kv = ctx.str_val_expr(b, key);
    let fref = ctx.module.declare_func_in_func(ctx.rt.tbl_get, b.func);
    let inst = emit(b).call(fref, &[tv, kv]);
    ExprVal {
        val: b.inst_results(inst)[0],
        repr: Repr::Val,
        ty: ctx.facts.field_types[key.0 as usize],
    }
}

fn emit_sized_field_get(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    tv: ir::Value,
    maybe_nil: bool,
    table_lid: Option<LocalId>,
) -> ExprVal {
    if maybe_nil && !table_lid.is_some_and(|l| fs.proven_non_nil.contains(&l)) {
        let (ok_blk, trap_blk) = (b.create_block(), b.create_block());
        let tag = tag_of_ir(b, tv);
        let is_arr = emit(b).icmp_imm_s(IntCC::Equal, tag, TAG_ARR as i64);
        emit(b).brif(is_arr, ok_blk, &[], trap_blk, &[]);
        b.switch_to_block(trap_blk);
        b.seal_block(trap_blk);
        super::structs::emit_trap_index_nil(ctx, b);
        b.switch_to_block(ok_blk);
        b.seal_block(ok_blk);
        if let Some(lid) = table_lid {
            super::func::mark_proven_non_nil(ctx.prog, fs, fidx, lid);
        }
    }
    let ptr = make_arr_base(b, tv);
    let n = emit(b).load(I64, MemFlagsData::trusted(), ptr, ARR_LEN_OFF as i32);
    ExprVal { val: n, repr: Repr::I64, ty: ValType::Int }
}

fn packed_arr_elem_ty(ctx: &CodegenCtx<'_>, kind: u16, elem_id: u16) -> ValType {
    match kind {
        k if k == ARR_VAL || k == ARR_SIZED_VAL => ctx.facts.arr_elem_ty(elem_id),
        k if k == ARR_INT64 => ValType::IntOrNil,
        _ => ValType::Any,
    }
}

fn emit_index_get(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    table: &IrExpr,
    key: &IrExpr,
) -> ExprVal {
    if let IrExpr::Local(al) = table
        && let Some((kl, off)) = super::loops::match_hoisted_idx_key(key)
        && let Some(&(_, kind, data_var, _, _)) = fs
            .hoisted_arrs
            .iter()
            .find(|&&(a, _, _, v, o)| a == *al && v == kl && o == off)
    {
        let kl_val = load_local_val(fs, b, kl);
        let base_i = convert_repr(b, kl_val, Repr::I64);
        let idx_i = if off != 0 { emit(b).iadd_imm_s(base_i, off) } else { base_i };
        let data_ptr = b.use_var(data_var);
        let res = load_packed_elem(b, data_ptr, idx_i, kind);
        let elem_id = match ctx.facts.local_types[fidx][al.0 as usize] {
            ValType::Arr(_, _, _, eid) | ValType::SizedArr(_, _, eid) => eid,
            _ => 0,
        };
        return ExprVal { val: res, repr: Repr::Val, ty: packed_arr_elem_ty(ctx, kind, elem_id) };
    }
    if let IrExpr::Local(al) = table
        && let Some(&(_, kind, data_var, cap_var)) = fs.hoisted_arr_ptrs.iter().find(|&&(a, ..)| a == *al)
    {
        return emit_hoisted_ptr_get(ctx, fs, b, fidx, *al, (kind, data_var, cap_var), key);
    }
    let table_lid = match table {
        IrExpr::Local(l) => Some(*l),
        _ => None,
    };
    let saved = fs.temp_cursor;
    let tbl_ev = emit_expr(ctx, fs, b, fidx, table);
    let tbl_v = to_val(b, tbl_ev);
    let tbl_slot = (!super::budget::expr_cannot_alloc(key))
        .then(|| push_temp_root(fs, b, tbl_v))
        .flatten();
    let key_ev = emit_expr(ctx, fs, b, fidx, key);
    let tbl_cur = load_root_or(fs, b, tbl_slot, tbl_v);
    fs.restore_temp_roots(b, saved);
    if let Some((kind, maybe_nil, _, elem_id)) = is_tag_arr_or_unboxed(tbl_ev.ty)
        && matches!(key_ev.ty, ValType::Int | ValType::Any)
    {
        return emit_packed_arr_get(ctx, fs, b, fidx, tbl_cur, maybe_nil, table_lid, (kind, elem_id), key_ev);
    }
    emit_generic_tbl_get(ctx, b, tbl_cur, key_ev)
}

fn emit_hoisted_ptr_get(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    al: LocalId,
    (kind, data_var, cap_var): (u16, cranelift_frontend::Variable, cranelift_frontend::Variable),
    key: &IrExpr,
) -> ExprVal {
    let key_ev = emit_expr(ctx, fs, b, fidx, key);
    let tbl_ty = ctx.facts.local_types[fidx][al.0 as usize];
    let elem_id = match tbl_ty {
        ValType::Arr(_, _, _, eid) | ValType::SizedArr(_, _, eid) => eid,
        _ => 0,
    };
    if key_ev.repr != Repr::I64 {
        let tbl_cur = load_local_val(fs, b, al).val;
        if let Some((k, maybe_nil, _, eid)) = is_tag_arr_or_unboxed(tbl_ty)
            && matches!(key_ev.ty, ValType::Int | ValType::Any)
        {
            return emit_packed_arr_get(ctx, fs, b, fidx, tbl_cur, maybe_nil, Some(al), (k, eid), key_ev);
        }
        return emit_generic_tbl_get(ctx, b, tbl_cur, key_ev);
    }
    let cap = b.use_var(cap_var);
    let data_ptr = b.use_var(data_var);
    let idx_sub_1 = emit(b).iadd_imm_s(key_ev.val, -1);
    let in_bounds = emit(b).icmp(IntCC::UnsignedLessThan, idx_sub_1, cap);
    let (fast_blk, slow_blk, merge) = (b.create_block(), b.create_block(), b.create_block());
    b.append_block_param(merge, I64);
    emit(b).brif(in_bounds, fast_blk, &[], slow_blk, &[]);
    b.switch_to_block(fast_blk);
    b.seal_block(fast_blk);
    let fv = load_packed_elem(b, data_ptr, key_ev.val, kind);
    emit(b).jump(merge, &[fv.into()]);
    b.switch_to_block(slow_blk);
    b.seal_block(slow_blk);
    let tbl_cur = load_local_val(fs, b, al).val;
    let sv = emit_generic_tbl_get(ctx, b, tbl_cur, key_ev).val;
    emit(b).jump(merge, &[sv.into()]);
    b.switch_to_block(merge);
    b.seal_block(merge);
    ExprVal { val: b.block_params(merge)[0], repr: Repr::Val, ty: packed_arr_elem_ty(ctx, kind, elem_id) }
}

fn emit_generic_tbl_get(
    ctx: &mut CodegenCtx<'_>,
    b: &mut FunctionBuilder<'_>,
    tbl: ir::Value,
    key_ev: ExprVal,
) -> ExprVal {
    let res = if key_ev.repr == Repr::I64 {
        let fref = ctx.module.declare_func_in_func(ctx.rt.tbl_get_int, b.func);
        let call_inst = emit(b).call(fref, &[tbl, key_ev.val]);
        b.inst_results(call_inst)[0]
    } else {
        let kv = to_val(b, key_ev);
        let fref = ctx.module.declare_func_in_func(ctx.rt.tbl_get, b.func);
        let call_inst = emit(b).call(fref, &[tbl, kv]);
        b.inst_results(call_inst)[0]
    };
    ExprVal { val: res, repr: Repr::Val, ty: ValType::Any }
}

fn emit_packed_arr_get(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    tbl: ir::Value,
    maybe_nil: bool,
    table_lid: Option<LocalId>,
    (kind, elem_id): (u16, u16),
    key_ev: ExprVal,
) -> ExprVal {
    let fast_idx = b.create_block();
    let slow_blk = b.create_block();
    let merge = b.create_block();
    b.append_block_param(merge, I64);
    if maybe_nil && !table_lid.is_some_and(|l| fs.proven_non_nil.contains(&l)) {
        let tag = tag_of_ir(b, tbl);
        let is_arr = emit(b).icmp_imm_s(IntCC::Equal, tag, TAG_ARR as i64);
        let chk_k = b.create_block();
        let trap_blk = b.create_block();
        emit(b).brif(is_arr, chk_k, &[], trap_blk, &[]);
        b.switch_to_block(trap_blk);
        b.seal_block(trap_blk);
        super::structs::emit_trap_index_nil(ctx, b);
        b.switch_to_block(chk_k);
        b.seal_block(chk_k);
        if let Some(lid) = table_lid {
            super::func::mark_proven_non_nil(ctx.prog, fs, fidx, lid);
        }
    }
    branch_on_int_key(b, key_ev, fast_idx, slow_blk);
    emit_packed_get_fast(b, tbl, kind, key_ev, fast_idx, slow_blk, merge);
    b.switch_to_block(slow_blk);
    b.seal_block(slow_blk);
    let sv = emit_generic_tbl_get(ctx, b, tbl, key_ev).val;
    emit(b).jump(merge, &[sv.into()]);
    b.switch_to_block(merge);
    b.seal_block(merge);
    ExprVal { val: b.block_params(merge)[0], repr: Repr::Val, ty: packed_arr_elem_ty(ctx, kind, elem_id) }
}

fn branch_on_int_key(b: &mut FunctionBuilder<'_>, ev: ExprVal, ok: ir::Block, slow: ir::Block) {
    if ev.repr == Repr::I64 {
        emit(b).jump(ok, &[]);
        return;
    }
    let tag = tag_of_ir(b, ev.val);
    let is_i = emit(b).icmp_imm_s(IntCC::Equal, tag, TAG_INT as i64);
    emit(b).brif(is_i, ok, &[], slow, &[]);
}

fn emit_packed_get_fast(
    b: &mut FunctionBuilder<'_>,
    tbl: ir::Value,
    kind: u16,
    key_ev: ExprVal,
    fast_idx: ir::Block,
    slow_blk: ir::Block,
    merge: ir::Block,
) {
    b.switch_to_block(fast_idx);
    b.seal_block(fast_idx);
    let idx_i = convert_repr(b, key_ev, Repr::I64);
    let arr_ptr = make_arr_base(b, tbl);
    let cap = emit(b).load(I64, MemFlagsData::trusted(), arr_ptr, ARR_CAP_OFF as i32);
    let idx_sub_1 = emit(b).iadd_imm_s(idx_i, -1);
    let in_bounds = emit(b).icmp(IntCC::UnsignedLessThan, idx_sub_1, cap);
    let load_blk = b.create_block();
    emit(b).brif(in_bounds, load_blk, &[], slow_blk, &[]);
    b.switch_to_block(load_blk);
    b.seal_block(load_blk);
    let data = emit(b).load(I64, MemFlagsData::trusted(), arr_ptr, ARR_DATA_OFF as i32);
    let res = load_packed_elem(b, data, idx_i, kind);
    emit(b).jump(merge, &[res.into()]);
}

pub(super) fn load_packed_elem(b: &mut FunctionBuilder<'_>, data: ir::Value, idx: ir::Value, kind: u16) -> ir::Value {
    match kind {
        ARR_BYTE_BOOL => {
            let elem_ptr = emit(b).iadd(data, idx);
            let bv = emit(b).load(I8, MemFlagsData::trusted(), elem_ptr, 0);
            let ext = emit(b).uextend(I64, bv);
            let nil = emit(b).iconst(I64, VAL_NIL as i64);
            emit(b).bor(nil, ext)
        }
        ARR_INT64 => {
            let off = emit(b).imul_imm_s(idx, PTR_ALIGN as i64);
            let elem_ptr = emit(b).iadd(data, off);
            let raw = emit(b).load(I64, MemFlagsData::trusted(), elem_ptr, 0);
            let is_nil = emit(b).icmp_imm_s(IntCC::Equal, raw, INT_NIL_SENTINEL);
            let masked = emit(b).band_imm_s(raw, PAYLOAD_MASK as i64);
            let tag = emit(b).iconst(I64, TAG_INT_BASE as i64);
            let boxed = emit(b).bor(masked, tag);
            let nil = emit(b).iconst(I64, VAL_NIL as i64);
            emit(b).select(is_nil, nil, boxed)
        }
        ARR_FLOAT64 | ARR_VAL | ARR_SIZED_VAL => {
            let off = emit(b).imul_imm_s(idx, PTR_ALIGN as i64);
            let elem_ptr = emit(b).iadd(data, off);
            emit(b).load(I64, MemFlagsData::trusted(), elem_ptr, 0)
        }
        _ => emit(b).iconst(I64, VAL_NIL as i64),
    }
}

fn emit_table_ctor(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    site: TableSiteId,
    fields: &[IrTableField],
) -> ExprVal {
    if let Some(shape_id) = ctx.facts.site_struct_shape[site.0 as usize] {
        return super::structs::emit_struct_ctor(ctx, fs, b, fidx, shape_id, fields);
    }
    if let Some(sk) = ctx.facts.site_sized_key[site.0 as usize] {
        return emit_sized_arr_ctor(ctx, fs, b, fidx, site, sk, fields);
    }
    let kind_opt = ctx.facts.site_arr_kind[site.0 as usize];
    let narr = fields.iter().filter(|f| matches!(f, IrTableField::Positional(_))).count();
    let nrec = fields.len() - narr;
    let init = alloc_table_or_arr(ctx, b, kind_opt, narr, nrec);
    let ty = kind_opt.map_or(ValType::Table, |k| {
        ValType::Arr(
            k,
            false,
            ctx.facts.site_uses_len[site.0 as usize],
            ctx.facts.site_arr_elem_id[site.0 as usize],
        )
    });
    if fields.is_empty() {
        return ExprVal { val: init, repr: Repr::Val, ty };
    }
    let saved = fs.temp_cursor;
    let tbl_slot = push_temp_root(fs, b, init);
    populate_table_fields(ctx, fs, b, fidx, tbl_slot, init, fields, None);
    let final_tbl = load_root_or(fs, b, tbl_slot, init);
    fs.restore_temp_roots(b, saved);
    ExprVal { val: final_tbl, repr: Repr::Val, ty }
}

fn emit_sized_arr_ctor(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    site: TableSiteId,
    sk: StrId,
    fields: &[IrTableField],
) -> ExprVal {
    let narr = fields.iter().filter(|f| matches!(f, IrTableField::Positional(_))).count();
    let init_expr_opt = fields.iter().find_map(|f| match f {
        IrTableField::Named(k, e) if *k == sk => Some(e),
        _ => None,
    });
    let n_val = if let Some(init_e) = init_expr_opt {
        let ev = emit_expr(ctx, fs, b, fidx, init_e);
        convert_repr(b, ev, Repr::I64)
    } else {
        emit(b).iconst(I64, INT_NIL_SENTINEL)
    };
    let pre_cap = if narr > 0 {
        narr
    } else if let Some(IrExpr::Int(k)) = init_expr_opt
        && (1..=16).contains(k)
    {
        *k as usize
    } else {
        0
    };
    let cap_v = emit(b).iconst(I64, pre_cap as i64);
    let fref = ctx.module.declare_func_in_func(ctx.rt.sized_arr_new, b.func);
    let call_inst = emit(b).call(fref, &[cap_v, n_val]);
    let init = b.inst_results(call_inst)[0];
    let ty = ValType::SizedArr(sk, false, ctx.facts.site_arr_elem_id[site.0 as usize]);
    let has_other = fields.iter().any(|f| !matches!(f, IrTableField::Named(k, _) if *k == sk));
    if !has_other {
        return ExprVal { val: init, repr: Repr::Val, ty };
    }
    let saved = fs.temp_cursor;
    let tbl_slot = push_temp_root(fs, b, init);
    populate_table_fields(ctx, fs, b, fidx, tbl_slot, init, fields, Some(sk));
    let final_tbl = load_root_or(fs, b, tbl_slot, init);
    fs.restore_temp_roots(b, saved);
    ExprVal { val: final_tbl, repr: Repr::Val, ty }
}

fn alloc_table_or_arr(
    ctx: &mut CodegenCtx<'_>,
    b: &mut FunctionBuilder<'_>,
    kind_opt: Option<u16>,
    narr: usize,
    nrec: usize,
) -> ir::Value {
    if let Some(kind) = kind_opt {
        let kv = emit(b).iconst(I16, kind as i64);
        let cap = emit(b).iconst(I64, narr as i64);
        let fref = ctx.module.declare_func_in_func(ctx.rt.arr_new, b.func);
        let call_inst = emit(b).call(fref, &[kv, cap]);
        return b.inst_results(call_inst)[0];
    }
    let av = emit(b).iconst(I64, narr as i64);
    let hv = emit(b).iconst(I64, nrec as i64);
    let fref = ctx.module.declare_func_in_func(ctx.rt.tbl_new, b.func);
    let call_inst = emit(b).call(fref, &[av, hv]);
    b.inst_results(call_inst)[0]
}

fn populate_table_fields(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    tbl_slot: Option<usize>,
    raw_tbl: ir::Value,
    fields: &[IrTableField],
    skip_key: Option<StrId>,
) {
    let mut pos: i64 = 1;
    for f in fields {
        let saved_inner = fs.temp_cursor;
        match f {
            IrTableField::Positional(e) => {
                let v_ev = emit_expr(ctx, fs, b, fidx, e);
                let v = to_val(b, v_ev);
                let idx_v = emit(b).iconst(I64, pos);
                let t = load_root_or(fs, b, tbl_slot, raw_tbl);
                let fref = ctx.module.declare_func_in_func(ctx.rt.tbl_set_int, b.func);
                emit(b).call(fref, &[t, idx_v, v]);
                pos += 1;
            }
            IrTableField::Named(k, e) => {
                if skip_key == Some(*k) {
                    fs.restore_temp_roots(b, saved_inner);
                    continue;
                }
                let v_ev = emit_expr(ctx, fs, b, fidx, e);
                let v = to_val(b, v_ev);
                let kv = ctx.str_val_expr(b, *k);
                let t = load_root_or(fs, b, tbl_slot, raw_tbl);
                let fref = ctx.module.declare_func_in_func(ctx.rt.tbl_set, b.func);
                emit(b).call(fref, &[t, kv, v]);
            }
            IrTableField::Indexed(k, e) => {
                store_indexed_field(ctx, fs, b, fidx, tbl_slot, raw_tbl, k, e);
            }
        }
        fs.restore_temp_roots(b, saved_inner);
    }
}

fn store_indexed_field(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    tbl_slot: Option<usize>,
    raw_tbl: ir::Value,
    k: &IrExpr,
    e: &IrExpr,
) {
    let k_ev = emit_expr(ctx, fs, b, fidx, k);
    let kv = to_val(b, k_ev);
    let ks = push_temp_root(fs, b, kv);
    let v_ev = emit_expr(ctx, fs, b, fidx, e);
    let v = to_val(b, v_ev);
    let kc = load_root_or(fs, b, ks, kv);
    let t = load_root_or(fs, b, tbl_slot, raw_tbl);
    let fref = ctx.module.declare_func_in_func(ctx.rt.tbl_set, b.func);
    emit(b).call(fref, &[t, kc, v]);
}

fn emit_closure(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fid: FuncId,
) -> ExprVal {
    if !ctx.facts.func_needs_closure[fid.0 as usize] {
        return ExprVal { val: emit(b).iconst(I64, VAL_NIL as i64), repr: Repr::Val, ty: ValType::Fn(Some(fid)) };
    }
    let entry = &ctx.func_decls[fid.0 as usize];
    if let Some(static_id) = entry.static_closure {
        let gv = ctx.module.declare_data_in_func(static_id, b.func);
        let addr = emit(b).symbol_value(I64, gv);
        let tag = emit(b).iconst(I64, TAG_FN_BASE as i64);
        return ExprVal { val: emit(b).bor(addr, tag), repr: Repr::Val, ty: ValType::Fn(Some(fid)) };
    }
    let wrap_id = entry.wrap_id.expect("escaped closure requires wrapper");
    let wrap_ref = ctx.module.declare_func_in_func(wrap_id, b.func);
    let fn_addr = emit(b).func_addr(I64, wrap_ref);
    let upvals = ctx.prog.funcs[fid.0 as usize].upvals.clone();
    let arity_v = emit(b).iconst(I16, entry.num_params as i64);
    let env_len_v = emit(b).iconst(I64, upvals.len() as i64);
    let fref = ctx.module.declare_func_in_func(ctx.rt.closure_new, b.func);
    let cls_inst = emit(b).call(fref, &[fn_addr, arity_v, env_len_v]);
    let cls_raw = b.inst_results(cls_inst)[0];
    let saved = fs.temp_cursor;
    let cls_slot = push_temp_root(fs, b, cls_raw);
    let set_fref = ctx.module.declare_func_in_func(ctx.rt.closure_set_env, b.func);
    for (idx, cap) in upvals.iter().enumerate() {
        let cap_v = load_capture_for_child(fs, b, cap);
        let cls_cur = load_root_or(fs, b, cls_slot, cls_raw);
        let idx_v = emit(b).iconst(I64, idx as i64);
        emit(b).call(set_fref, &[cls_cur, idx_v, cap_v]);
    }
    let final_cls = load_root_or(fs, b, cls_slot, cls_raw);
    fs.restore_temp_roots(b, saved);
    ExprVal { val: final_cls, repr: Repr::Val, ty: ValType::Fn(Some(fid)) }
}

fn load_capture_for_child(fs: &FuncState, b: &mut FunctionBuilder<'_>, cap: &UpvalCapture) -> ir::Value {
    if cap.from_parent_upval {
        let env_ptr = super::func::load_env_ptr(fs, b);
        let off = (CLOSURE_ENV_OFF + cap.source_index as usize * PTR_ALIGN) as i32;
        return emit(b).load(I64, MemFlagsData::trusted(), env_ptr, off);
    }
    match fs.slots[cap.source_index as usize] {
        VarSlot::Boxed(slot) | VarSlot::Rooted(slot, _) => load_root_slot(fs, b, slot),
        VarSlot::Unboxed(var, ty) => {
            let repr = super::func::repr_for_ty(ty);
            let raw_v = b.use_var(var);
            to_val(b, ExprVal { val: raw_v, repr, ty })
        }
    }
}

pub(super) fn load_root_or(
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
