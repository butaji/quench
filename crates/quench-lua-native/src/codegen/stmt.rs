//! Statement lowering in Cranelift IR: assignments, returns, and statement dispatch.

use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::types::I64;
use cranelift_codegen::ir::{self, InstBuilder, MemFlagsData};
use cranelift_frontend::FunctionBuilder;
use cranelift_module::Module;

use crate::abi::{ARR_LEN_OFF, PTR_ALIGN, TAG_ARR, VAL_NIL};
use crate::hir::*;
use crate::types::ValType;

use super::func::{
    convert_repr, direct_ret_repr, emit_return, make_arr_base, store_extra_ret_count, store_global,
    store_local_val, store_upval, tag_of_ir, to_val, ExprVal, FuncState, Repr,
};
use super::{emit, CodegenCtx};

pub(super) fn emit_block(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    block: &IrBlock,
) -> bool {
    for stmt in &block.stmts {
        if emit_stmt(ctx, fs, b, fidx, stmt) {
            return true;
        }
    }
    false
}

fn emit_stmt(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    stmt: &IrStmt,
) -> bool {
    match stmt {
        IrStmt::Do(inner) => emit_block(ctx, fs, b, fidx, inner),
        IrStmt::Local { locals, values } => {
            emit_local_assign(ctx, fs, b, fidx, locals, values);
            false
        }
        IrStmt::Assign { targets, values } => {
            emit_assign(ctx, fs, b, fidx, targets, values);
            false
        }
        IrStmt::Call(call) => {
            let _ = super::call::emit_call(ctx, fs, b, fidx, call, false);
            false
        }
        IrStmt::Return(vals) => emit_return_stmt(ctx, fs, b, fidx, vals),
        _ => emit_stmt_control(ctx, fs, b, fidx, stmt),
    }
}

fn emit_return_stmt(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    vals: &[IrExpr],
) -> bool {
    let ret_repr = direct_ret_repr(ctx.facts, fidx);
    let store_multi = fs.has_calls && (ctx.facts.func_called_multi_ret[fidx] || ctx.facts.func_escapes[fidx]);
    let rv = if let Some(first) = vals.first() {
        let is_last_multi = vals.len() == 1 && first.is_call();
        let ev = super::expr::emit_expr_multi(ctx, fs, b, fidx, first, is_last_multi);
        if vals.len() > 1 {
            let v = to_val(b, ev);
            let first_v = emit_multi_return(ctx, fs, b, fidx, vals, v);
            let f_ev = ExprVal { val: first_v, repr: Repr::Val, ty: ctx.facts.func_returns[fidx] };
            convert_repr(b, f_ev, ret_repr)
        } else {
            if !is_last_multi && store_multi {
                store_extra_ret_count(ctx, b, 1);
            }
            convert_repr(b, ev, ret_repr)
        }
    } else {
        if store_multi {
            store_extra_ret_count(ctx, b, 0);
        }
        let nil_ev = nil_expr_val(b);
        convert_repr(b, nil_ev, ret_repr)
    };
    emit_return(ctx, fs, b, rv);
    true
}

fn emit_multi_return(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    vals: &[IrExpr],
    first_v: ir::Value,
) -> ir::Value {
    let mut extras = Vec::with_capacity(vals.len().saturating_sub(1));
    for expr in vals.iter().skip(1) {
        let v_ev = super::expr::emit_expr(ctx, fs, b, fidx, expr);
        extras.push(to_val(b, v_ev));
    }
    let gv_rets = ctx.module.declare_data_in_func(ctx.rt.extra_rets, b.func);
    let rets_ptr = emit(b).symbol_value(I64, gv_rets);
    let mut count = 1;
    for val in extras {
        emit(b).store(MemFlagsData::trusted(), val, rets_ptr, (count * PTR_ALIGN) as i32);
        count += 1;
    }
    store_extra_ret_count(ctx, b, count);
    first_v
}

fn emit_stmt_control(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    stmt: &IrStmt,
) -> bool {
    match stmt {
        IrStmt::If { branches, else_block } => super::loops::emit_if(ctx, fs, b, fidx, branches, else_block.as_ref()),
        IrStmt::While { cond, body } => {
            super::loops::emit_while(ctx, fs, b, fidx, cond, body);
            false
        }
        IrStmt::Repeat { body, cond } => {
            super::loops::emit_repeat(ctx, fs, b, fidx, body, cond);
            false
        }
        IrStmt::ForNum { var, start, stop, step, body } => {
            super::loops::emit_for_num(ctx, fs, b, fidx, *var, start, stop, step.as_ref(), body);
            false
        }
        IrStmt::ForIn { vars, iters, body } => {
            super::loops::emit_for_in(ctx, fs, b, fidx, vars, iters, body);
            false
        }
        IrStmt::Break => {
            let target = *fs.loop_exits.last().expect("break inside loop");
            emit(b).jump(target, &[]);
            true
        }
        _ => false,
    }
}

fn emit_local_assign(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    locals: &[LocalId],
    values: &[IrExpr],
) {
    let vals = eval_rhs_list(ctx, fs, b, fidx, values, locals.len());
    for (idx, lid) in locals.iter().enumerate() {
        let ev = vals.get(idx).copied().unwrap_or_else(|| nil_expr_val(b));
        store_local_val(fs, b, *lid, ev);
    }
}

fn emit_assign(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    targets: &[IrLValue],
    values: &[IrExpr],
) {
    let vals = eval_rhs_list(ctx, fs, b, fidx, values, targets.len());
    for (idx, lv) in targets.iter().enumerate() {
        let ev = vals.get(idx).copied().unwrap_or_else(|| nil_expr_val(b));
        emit_store_lvalue(ctx, fs, b, fidx, lv, ev);
    }
}

pub(super) fn eval_rhs_list(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    values: &[IrExpr],
    target_len: usize,
) -> Vec<ExprVal> {
    if values.len() == 1 && target_len > 1 && values[0].is_call() {
        let first = super::expr::emit_expr_multi(ctx, fs, b, fidx, &values[0], true);
        let mut out = vec![first];
        let gv_rets = ctx.module.declare_data_in_func(ctx.rt.extra_rets, b.func);
        let rets_ptr = emit(b).symbol_value(I64, gv_rets);
        let gv_cnt = ctx.module.declare_data_in_func(ctx.rt.extra_ret_count, b.func);
        let cnt_ptr = emit(b).symbol_value(I64, gv_cnt);
        let cnt = emit(b).load(I64, MemFlagsData::trusted(), cnt_ptr, 0);
        for idx in 1..target_len {
            let v = load_extra_ret(b, cnt, rets_ptr, idx);
            out.push(ExprVal { val: v, repr: Repr::Val, ty: ValType::Any });
        }
        return out;
    }
    let mut out = Vec::with_capacity(values.len());
    for expr in values {
        out.push(super::expr::emit_expr(ctx, fs, b, fidx, expr));
    }
    out
}

pub(super) fn load_extra_ret(
    b: &mut FunctionBuilder<'_>,
    cnt: ir::Value,
    rets_ptr: ir::Value,
    idx: usize,
) -> ir::Value {
    let has = emit(b).icmp_imm_u(IntCC::UnsignedGreaterThan, cnt, idx as i64);
    let loaded = emit(b).load(I64, MemFlagsData::trusted(), rets_ptr, (idx * PTR_ALIGN) as i32);
    let nil = emit(b).iconst(I64, VAL_NIL as i64);
    emit(b).select(has, loaded, nil)
}

fn emit_store_lvalue(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    lv: &IrLValue,
    ev: ExprVal,
) {
    match lv {
        IrLValue::Local(lid) => store_local_val(fs, b, *lid, ev),
        IrLValue::Upval(uid, is_box) => {
            let val = to_val(b, ev);
            store_upval(fs, b, *uid, *is_box, val);
        }
        IrLValue::Global(gid) => {
            let val = to_val(b, ev);
            store_global(ctx, b, *gid, val);
        }
        IrLValue::Field { table, key } => {
            let table_lid = match table {
                IrExpr::Local(l) => Some(*l),
                _ => None,
            };
            let tbl_ev = super::expr::emit_expr(ctx, fs, b, fidx, table);
            let tbl_cur = to_val(b, tbl_ev);
            if let ValType::Struct(sid, maybe_nil) = tbl_ev.ty {
                super::structs::emit_struct_field_store(ctx, fs, b, fidx, tbl_cur, sid, maybe_nil, table_lid, *key, ev);
                return;
            }
            if let ValType::SizedArr(sk, maybe_nil, _) = tbl_ev.ty
                && *key == sk
            {
                emit_sized_field_set(ctx, fs, b, fidx, tbl_cur, maybe_nil, table_lid, ev);
                return;
            }
            if let Some(shared) = ctx.facts.shared_struct_field[key.0 as usize]
                && super::structs::emit_shared_field_store(ctx, b, tbl_cur, *key, ev, shared)
            {
                return;
            }
            let k_v = ctx.str_val_expr(b, *key);
            let val_v = to_val(b, ev);
            let fref = ctx.module.declare_func_in_func(ctx.rt.tbl_set, b.func);
            emit(b).call(fref, &[tbl_cur, k_v, val_v]);
        }
        IrLValue::Index { table, key } => {
            super::packed_store::emit_index_store(ctx, fs, b, fidx, table, key, ev);
        }
    }
}

fn emit_sized_field_set(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    tbl: ir::Value,
    maybe_nil: bool,
    table_lid: Option<LocalId>,
    val_ev: ExprVal,
) {
    if maybe_nil && !table_lid.is_some_and(|l| fs.proven_non_nil.contains(&l)) {
        let (ok_blk, trap_blk) = (b.create_block(), b.create_block());
        let tag = tag_of_ir(b, tbl);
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
    let iv = convert_repr(b, val_ev, Repr::I64);
    let ptr = make_arr_base(b, tbl);
    emit(b).store(MemFlagsData::trusted(), iv, ptr, ARR_LEN_OFF as i32);
}

fn nil_expr_val(b: &mut FunctionBuilder<'_>) -> ExprVal {
    ExprVal { val: emit(b).iconst(I64, VAL_NIL as i64), repr: Repr::Val, ty: ValType::Nil }
}
